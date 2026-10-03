"""Run one AccuracyCoin test through the menu and dump RAM / screen.

usage: python scripts/accuracycoin_one.py "<test name>" [dump range, default 0500..05FF]
Navigates: Right x page, Down x row, A. Writes traces/acc_one.png and the input script.
"""
import os, re, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
tests = os.environ.get("NES_TESTS_DIR", os.path.join(root, "tools", "tests"))
asm = open(os.path.join(tests, "AccuracyCoin", "AccuracyCoin.asm"), encoding="latin-1").read()
want = sys.argv[1].lower()
dump = sys.argv[2] if len(sys.argv) > 2 else "0500..05FF"
order = re.findall(r"^\s*\.word (Suite_\w+)", asm, re.M)
pos = None
for page, suite in enumerate(order):
    body = asm[asm.index(suite + ":"):]
    body = body[: body.index("\n\t.byte $FF")]
    names = re.findall(r'^\s*table\s+"([^"]+)"', body, re.M)
    for row, n in enumerate(names):
        if n.strip().lower() == want:
            pos = (page, row + 1)
if pos is None:
    sys.exit(f"no test named {sys.argv[1]!r}")
page, row = pos
steps, f = [], 60
def tap(b):
    global f
    steps.append(f'  {{ frame = {f}, press = "{b}" }},'); steps.append(f'  {{ frame = {f+3}, release = "{b}" }},'); f += 8
for _ in range(page): tap("RIGHT")
for _ in range(row): tap("DOWN")
tap("A")
os.makedirs(os.path.join(root, "traces"), exist_ok=True)
script = os.path.join(root, "traces", "acc_one.toml")
open(script, "w").write("steps = [\n" + "\n".join(steps) + "\n]\n")
exe = os.path.join(root, "target", "release", "nes-test")
out = subprocess.run([exe, os.path.join(tests, "AccuracyCoin", "AccuracyCoin.nes"), "--frames", str(f + 600), "--check", "none",
                      "--input", script, "--png", os.path.join(root, "traces", "acc_one.png"), "--dump-mem", dump],
                     capture_output=True, text=True).stdout
print(f"page {page} row {row}")
print("\n".join(l for l in out.splitlines() if l.startswith("mem ")))
