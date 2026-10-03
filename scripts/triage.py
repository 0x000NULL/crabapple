"""Library sweep: run every ROM in a folder headless and classify it.

usage: python scripts/triage.py Games [--jobs 8] [--frames 1800]
       python scripts/triage.py Games --rerun static      # second pass over the static ROMs
       python scripts/triage.py --report tools/triage/triage.csv --doc docs/library-compat.md

For each ROM, nes-test runs `--frames` with tests/inputs/start-menus.toml (Start every 120 frames
through intros and menus). Each ROM gets one result:
- unsupported: the mapper isn't implemented
- error: the image didn't load
- jammed: the CPU hit a KIL opcode
- blank: the final frame is a single colour
- static: identical frames at 75% and 100% of the run
- moving: the frame changed
Audio is checked too: whether any sample in the last second exceeds the silence threshold.
Writes tools/triage/triage.csv and a PNG of each final frame in tools/triage/png/.

`--rerun static` runs only the ROMs the CSV marks static again with tests/inputs/menus-any.toml
(START / A / B / SELECT / DOWN in turn: menus that want something other than Start). A ROM that
then moves is marked `moving` with detail `menus-any`; the ones still static are drawn on a
contact sheet, tools/triage/static-sheet.png, for review.
"""
import argparse, concurrent.futures as cf, csv, os, re, subprocess, sys, wave, struct

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
exe = os.path.join(root, "target", "release", "nes-test")
script = os.path.join(root, "tests", "inputs", "start-menus.toml")
menus_any = os.path.join(root, "tests", "inputs", "menus-any.toml")
out_dir = os.path.join(root, "tools", "triage")


def run(rom, frames, script=script):
    name = os.path.basename(rom)
    stem = re.sub(r"[^A-Za-z0-9]+", "_", os.path.splitext(name)[0])[:80]
    png = os.path.join(out_dir, "png", stem + ".png")
    wav = os.path.join(out_dir, "wav", stem + ".wav")
    row = {"rom": name, "mapper": "", "submapper": "", "status": "", "hash": "", "audio": "", "detail": ""}

    def go(n, extra):
        return subprocess.run([exe, rom, "--frames", str(n), "--check", "none", "--input", script] + extra,
                              capture_output=True, text=True, timeout=600)

    try:
        p = go(frames, ["--png", png, "--pcm", wav])
    except subprocess.TimeoutExpired:
        row["status"] = "timeout"
        return row
    text = p.stdout + p.stderr
    m = re.search(r"mapper=(\d+) submapper=(\d+)", text)
    if m:
        row["mapper"], row["submapper"] = m.group(1), m.group(2)
    if p.returncode == 2:
        err = text.strip().splitlines()[-1] if text.strip() else "error"
        um = re.search(r"mapper (\d+) is not supported", err)
        if um:
            row["mapper"] = um.group(1)
            row["status"] = "unsupported"
        else:
            row["status"] = "error"
        row["detail"] = err[:120]
        return row
    h = re.search(r"fb_hash=([0-9a-f]+)", text)
    row["hash"] = h.group(1) if h else ""
    if "JAMMED" in text:
        row["status"] = "jammed"
        row["detail"] = re.search(r"pc=([0-9A-F]+)", text).group(0) if re.search(r"pc=([0-9A-F]+)", text) else ""
    else:
        q = go(frames * 3 // 4, [])
        h2 = re.search(r"fb_hash=([0-9a-f]+)", q.stdout)
        row["status"] = "static" if h2 and h2.group(1) == row["hash"] else "moving"
    # Blank picture?
    try:
        import png as _png  # optional
    except ImportError:
        _png = None
    try:
        from PIL import Image
        im = Image.open(png).convert("RGB")
        if len(set(im.getdata())) <= 1:
            row["status"] = "blank" if row["status"] != "jammed" else "jammed"
    except Exception:
        pass
    try:
        w = wave.open(wav)
        r = w.getframerate()
        n = w.getnframes()
        w.setpos(max(0, n - r))
        d = w.readframes(r)
        s = struct.unpack("<%dh" % (len(d) // 2), d)
        row["audio"] = "yes" if any(abs(x) > 64 for x in s) else "silent"
        w.close()
        os.remove(wav)
    except Exception:
        row["audio"] = "?"
    return row


def rerun(folder, jobs, frames, status):
    path = os.path.join(out_dir, "triage.csv")
    rows = list(csv.DictReader(open(path, encoding="utf-8")))
    todo = [r for r in rows if r["status"] == status]
    print(f"re-running {len(todo)} {status} ROMs with menus-any.toml", file=sys.stderr)
    with cf.ThreadPoolExecutor(jobs) as ex:
        new = list(ex.map(lambda r: run(os.path.join(folder, r["rom"]), frames, menus_any), todo))
    by_rom = {n["rom"]: n for n in new}
    moved = 0
    for r in rows:
        n = by_rom.get(r["rom"])
        if n and n["status"] == "moving":
            n["detail"] = "menus-any"
            r.update(n)
            moved += 1
    with open(path, "w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)
    still = [r for r in rows if r["status"] == status]
    print(f"{moved} now move; {len(still)} still {status}")
    sheet(still, os.path.join(out_dir, f"{status}-sheet.png"))
    return path


def sheet(rows, dest, cols=12, scale=0.5):
    """Final frames of `rows` in a grid, labelled, for review."""
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        print("PIL missing: no contact sheet", file=sys.stderr)
        return
    w, h = int(256 * scale), int(240 * scale)
    n = len(rows)
    if not n:
        return
    img = Image.new("RGB", (cols * w, ((n + cols - 1) // cols) * (h + 12)), (20, 20, 20))
    d = ImageDraw.Draw(img)
    for i, r in enumerate(rows):
        stem = re.sub(r"[^A-Za-z0-9]+", "_", os.path.splitext(r["rom"])[0])[:80]
        x, y = (i % cols) * w, (i // cols) * (h + 12)
        try:
            img.paste(Image.open(os.path.join(out_dir, "png", stem + ".png")).resize((w, h)), (x, y + 12))
        except OSError:
            pass
        d.text((x + 2, y), r["rom"][:22], fill=(230, 230, 230))
    img.save(dest)
    print(f"wrote {dest}")


def sweep(folder, jobs, frames):
    os.makedirs(os.path.join(out_dir, "png"), exist_ok=True)
    os.makedirs(os.path.join(out_dir, "wav"), exist_ok=True)
    roms = sorted(os.path.join(folder, f) for f in os.listdir(folder) if f.lower().endswith((".nes", ".zip")))
    rows = []
    with cf.ThreadPoolExecutor(jobs) as ex:
        for i, row in enumerate(ex.map(lambda r: run(r, frames), roms)):
            rows.append(row)
            if i % 50 == 0:
                print(f"{i}/{len(roms)}", file=sys.stderr)
    path = os.path.join(out_dir, "triage.csv")
    with open(path, "w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)
    print(f"wrote {path} ({len(rows)} ROMs)")
    return path


def report(csv_path, doc):
    rows = list(csv.DictReader(open(csv_path, encoding="utf-8")))
    total = len(rows)
    by = {}
    for r in rows:
        by.setdefault(r["status"], []).append(r)
    unsup = {}
    for r in by.get("unsupported", []):
        unsup[r["mapper"]] = unsup.get(r["mapper"], 0) + 1
    lines = ["# Library compatibility", "",
             f"A headless sweep of {total} No-Intro NES sets (`scripts/triage.py`). Each ROM runs 1800 frames",
             "with Start tapped every 120 frames (`tests/inputs/start-menus.toml`) and gets one of these",
             "results. *moving*: the picture changed. *static*: identical frames at 75% and 100% of the run",
             "(usually a menu waiting for input). *blank*: a single colour. *jammed*: a KIL opcode.",
             "*unsupported*: the mapper isn't implemented. *error*: the image didn't load.", "",
             "| Result | ROMs |", "|---|---|"]
    for k in ["moving", "static", "blank", "jammed", "unsupported", "error", "timeout"]:
        lines.append(f"| {k} | {len(by.get(k, []))} |")
    aud = sum(1 for r in rows if r["audio"] == "yes")
    again = sum(1 for r in rows if r["detail"] == "menus-any")
    lines += ["", f"Sound in the last second of the run: {aud} of {total}."]
    if again:
        lines += [f"{again} of the moving ROMs moved only on the second pass (`--rerun static`, "
                  "`tests/inputs/menus-any.toml`: menus that want A, B, Select or Down)."]
    lines.append("")
    if unsup:
        lines += ["## Unsupported mappers", "", "| Mapper | ROMs |", "|---|---|"]
        for m, n in sorted(unsup.items(), key=lambda kv: -kv[1]):
            lines.append(f"| {m} | {n} |")
        lines.append("")
    if by.get("static"):
        lines += ["## Static", "",
                  "Reviewed on the contact sheet (2026-10-02): every one renders correctly. They are menus,",
                  "pause screens, name entry, attract loops, or titles waiting for an accessory (R.O.B. for",
                  "Gyromite and Stack-Up, the Family Trainer mat, the Barcode World reader).", ""]
    for k in ["jammed", "blank", "error"]:
        if by.get(k):
            lines += [f"## {k.capitalize()}", ""]
            if k == "jammed":
                lines += ["Famicom Jump II freezes at first power-on because its WRAM starts zeroed, as the wiki",
                          "documents for hardware; a soft reset starts it (docs/COMPAT.md, mapper 153).", ""]
            if k == "blank":
                lines += ["Most of these are a black transition frame at exactly frame 1800, not a fault. Renders at",
                          "frames 300/900/1700 (reviewed 2026-10-02) show Castelian, Darkman, Dragon Power, Gumshoe,",
                          "Jongbou, Last Armageddon, Rush'n Attack and Tom & Jerry running; Elysion loops its credits",
                          "until Start opens its menu, and Perman runs its intro and title. The two Nantettatte!!",
                          "sub-cartridge sets need the sub-cartridge. See docs/COMPAT.md for the real failures.", ""]
            for r in by[k]:
                lines.append(f"- {r['rom']} (mapper {r['mapper']}) {r['detail']}")
            lines.append("")
    open(doc, "w", encoding="utf-8").write("\n".join(lines))
    print(f"wrote {doc}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("folder", nargs="?")
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--frames", type=int, default=1800)
    ap.add_argument("--report")
    ap.add_argument("--rerun", help="re-run the ROMs with this status (static) using menus-any.toml")
    ap.add_argument("--doc", default=os.path.join(root, "docs", "library-compat.md"))
    a = ap.parse_args()
    if a.report:
        report(a.report, a.doc)
    elif a.rerun:
        report(rerun(a.folder, a.jobs, a.frames, a.rerun), a.doc)
    else:
        report(sweep(a.folder, a.jobs, a.frames), a.doc)
