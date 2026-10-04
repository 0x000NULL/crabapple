"""Crabapple's files for the Fruit Basket site (projects.ethanaldrich.net/site/fruit-basket/crabapple/).

usage: python scripts/site-data.py [--out target/site/crabapple] [--no-build]

Writes, like Strawberry's and Pomegranate's:
- crabapple-win-x64-nightly.zip   the player built from HEAD with `--profile dist`, packaged as
                                  release.yml packages Windows (crabapple-<commit>-windows-x64/)
- crabapple-win-x64-nightly.zip.sha256   `sha256sum --text` format
- NIGHTLY                         build (commit), date (UTC), platform, asset
- compat.txt                      title<TAB>serial<TAB>status<TAB>notes for the launcher

It never touches the site repo or deploys: copy the files into site/fruit-basket/crabapple/ (or
hand the zip to the site's publish-build.sh), then build, sign and deploy there.

compat.txt. NES carts have no serial, so the launcher matches rows by title: a No-Intro file name
with its extension and (...) / [...] tags dropped, " - " read as ": ", and a trailing ", The" moved to
the front, the same as the launcher's display_title. Regional sets that share a title are one
row, at the best status any of them reached. Sources, strongest first:
- tests/compat.toml: pinned and reviewed frames. A play-through script, or a gameplay frame, is
  in-game; a title, stage select or player select frame is menus.
- tools/triage/triage.csv (local; `python scripts/triage.py Games`): the library sweep. static
  (reviewed on the contact sheet: menus waiting for input) is menus; moving is boots, because the
  picture moved for 30 s of tapped Start but no one looked; blank is boots (reviewed: transition
  frames, see docs/library-compat.md); unsupported is nothing; an error (a zip with no .nes
  inside) is not a game and gets no row.
The status words are the launcher's: playable, in-game, menus, boots, nothing. Nothing here is
playable: no game has been finished on Crabapple.
"""
import argparse, csv, datetime, hashlib, os, re, shutil, subprocess, sys, tomllib, zipfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RANK = {"nothing": 0, "boots": 1, "menus": 2, "in-game": 3, "playable": 4}
SWEEP_INPUTS = {"start-menus.toml", "famicom-jump-2-reset.toml"}
MENU_FRAME = re.compile(r"stage select|player select|register-name|\btitle\b", re.I)
PACKAGE_FILES = ["README.md", "LICENSE", "CHEATS-LICENSE.txt", "QUICKSTART.md", "CHANGELOG.md"]


def display_title(file_name):
    """The launcher's display_title (fruitBasketLauncer/src/library.rs)."""
    stem = os.path.splitext(file_name)[0]
    out, depth = [], 0
    for c in stem:
        if c in "([":
            depth += 1
        elif c in ")]":
            depth = max(depth - 1, 0)
        elif depth == 0:
            out.append(c)
    parts = []
    for p in "".join(out).split(" - "):
        p = " ".join(p.split())
        head, sep, art = p.rpartition(", ")
        parts.append(f"{art} {head}" if sep and art in ("The", "A", "An") else p)
    return ": ".join(parts)


def norm(title):
    return "".join(c.lower() for c in title if c.isascii() and c.isalnum())


def curated():
    """(file name, status, note, play-through) from tests/compat.toml, one per entry."""
    with open(os.path.join(root, "tests", "compat.toml"), "rb") as f:
        roms = tomllib.load(f)["rom"]
    for r in roms:
        if r.get("skip"):
            continue
        name = os.path.basename(r["path"])
        script = os.path.basename(r.get("input_file", ""))
        played = bool(script) and script not in SWEEP_INPUTS
        # "Play-through: Zelda: sword taken ..." / "M6 MMC3: World 1 map (detail)" -> the frame
        note = r.get("note", "").rsplit(": ", 1)[-1].split(" (")[0].split("; ")[0].strip()
        status = "in-game" if played or not MENU_FRAME.search(note) else "menus"
        yield name, status, note, played


def swept():
    """(file name, status, note) from the library sweep, if it has been run here."""
    path = os.path.join(root, "tools", "triage", "triage.csv")
    if not os.path.exists(path):
        print(f"note: {os.path.relpath(path, root)} is missing; compat.txt has the curated rows only", file=sys.stderr)
        return
    with open(path, newline="", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            name, s = r["rom"], r["status"]
            if s == "moving":
                yield name, "boots", "runs in the headless library sweep; not checked by hand"
            elif s == "static":
                yield name, "menus", "waits at a menu in the library sweep (reviewed)"
            elif s == "blank" and "Nantettatte" in name:
                yield name, "nothing", "needs its sub-cartridge"
            elif s == "blank":
                yield name, "boots", "runs in the library sweep (reviewed renders)"
            elif s == "jammed":
                yield name, "boots", "freezes at first power-on; press Reset once"
            elif s == "unsupported":
                yield name, "nothing", f"mapper {r['mapper']} is not implemented"
            # error: no .nes inside (not a game), so no row


def compat_rows():
    best = {}

    def put(name, status, note, wins):
        title = display_title(name)
        key = norm(title)
        if key not in best or wins(RANK[status], RANK[best[key][1]]):
            best[key] = (title, status, note)

    # Curated rows first; among them a play-through's last checkpoint (the furthest point
    # reached) replaces a start-menus frame. The sweep only replaces a lower status.
    for name, status, note, played in sorted(curated(), key=lambda r: r[3]):
        put(name, status, note, lambda new, old: new >= old)
    for name, status, note in swept():
        put(name, status, note, lambda new, old: new > old)
    return sorted(best.values(), key=lambda r: (-RANK[r[1]], r[0].lower()))


def git(*args):
    return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True, text=True).stdout.strip()


def build_zip(out, commit, build):
    if build:
        subprocess.run(["cargo", "build", "--profile", "dist", "-p", "nes-frontend"], cwd=root, check=True)
    exe = os.path.join(root, "target", "dist", "crabapple.exe")
    if not os.path.exists(exe):
        sys.exit(f"no {exe}: run without --no-build")
    pkg = f"crabapple-{commit}-windows-x64"
    asset = os.path.join(out, "crabapple-win-x64-nightly.zip")
    with zipfile.ZipFile(asset, "w", zipfile.ZIP_DEFLATED) as z:
        for f in PACKAGE_FILES:
            z.write(os.path.join(root, f), f"{pkg}/{f}")
        z.write(exe, f"{pkg}/crabapple.exe")
    digest = hashlib.sha256(open(asset, "rb").read()).hexdigest()
    name = os.path.basename(asset)
    with open(asset + ".sha256", "w", newline="\n") as f:
        f.write(f"{digest}  {name}\n")
    date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
    with open(os.path.join(out, "NIGHTLY"), "w", newline="\n") as f:
        f.write(f"build\t{commit}\ndate\t{date}\nplatform\twindows-x64\nasset\t{name}\n")
    return name, digest


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=os.path.join(root, "target", "site", "crabapple"))
    ap.add_argument("--no-build", action="store_true", help="package the existing target/dist/crabapple.exe")
    ap.add_argument("--compat-only", action="store_true", help="write compat.txt only")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    rows = compat_rows()
    with open(os.path.join(a.out, "compat.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("title\tserial\tstatus\tnotes\n")
        for title, status, note in rows:
            f.write(f"{title}\t\t{status}\t{note}\n")
    counts = {s: sum(r[1] == s for r in rows) for s in RANK}
    print(f"compat.txt: {len(rows)} titles " + ", ".join(f"{s} {n}" for s, n in counts.items() if n))
    if a.compat_only:
        return
    if git("status", "--porcelain", "--untracked-files=no"):
        print("warning: the working tree has changes; the nightly is not exactly HEAD", file=sys.stderr)
    commit = git("rev-parse", "--short=7", "HEAD")
    name, digest = build_zip(a.out, commit, not a.no_build)
    print(f"{name}: build {commit}, sha256 {digest}")
    print(f"written to {a.out}")


if __name__ == "__main__":
    main()
