"""Run a ROM with an input script and lay the frames at a few checkpoints side by side.

usage: python scripts/playcheck.py <rom> <script.toml> --frames 600,1200,1800 [--out traces/x.png]
                                   [--copy-to docs/screenshots/playthroughs/<stem>]

For writing play-through scripts (tests/inputs/) and reviewing frames before pinning them in
tests/compat.toml. Prints each checkpoint's fb_hash. --copy-to also keeps the single PNGs
(<stem>-<frame>.png) for docs/playthroughs.md.
"""
import argparse, os, re, shutil, subprocess

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
exe = os.path.join(root, "target", "release", "nes-test")

ap = argparse.ArgumentParser()
ap.add_argument("rom")
ap.add_argument("script")
ap.add_argument("--frames", required=True)
ap.add_argument("--out", default=os.path.join(root, "traces", "playcheck.png"))
ap.add_argument("--copy-to")
a = ap.parse_args()

from PIL import Image, ImageDraw

frames = [int(f) for f in a.frames.split(",")]
os.makedirs(os.path.join(root, "traces", "playcheck"), exist_ok=True)
sheet = Image.new("RGB", (len(frames) * 260, 254), (20, 20, 20))
d = ImageDraw.Draw(sheet)
for i, f in enumerate(frames):
    png = os.path.join(root, "traces", "playcheck", f"{f}.png")
    out = subprocess.run([exe, a.rom, "--frames", str(f), "--check", "none", "--input", a.script, "--png", png],
                         capture_output=True, text=True).stdout
    h = re.search(r"fb_hash=([0-9a-f]+)", out)
    print(f"frame {f}: fb_hash={h.group(1) if h else '?'}" + ("  JAMMED" if "JAMMED" in out else ""))
    sheet.paste(Image.open(png), (i * 260, 14))
    d.text((i * 260 + 2, 1), str(f), fill=(230, 230, 230))
    if a.copy_to:
        os.makedirs(os.path.dirname(a.copy_to) or ".", exist_ok=True)
        shutil.copy(png, f"{a.copy_to}-{f}.png")
sheet.save(a.out)
print(f"wrote {a.out}")
