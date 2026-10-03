"""Decode AccuracyCoin results from a nes-test --dump-mem 0400..04FF run.

usage: python scripts/accuracycoin.py [frames] [--sync]
Runs AccuracyCoin (Start = run every test), then prints PASS/FAIL per test with error codes,
using the test names and result addresses from AccuracyCoin.asm.
"""
import os, re, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
tests = os.environ.get("NES_TESTS_DIR", os.path.join(root, "tools", "tests"))
asm_path = os.path.join(tests, "AccuracyCoin", "AccuracyCoin.asm")
rom = os.path.join(tests, "AccuracyCoin", "AccuracyCoin.nes")
frames = next((a for a in sys.argv[1:] if a.isdigit()), "4000")
exe = os.path.join(root, "target", "release", "nes-test")
out = subprocess.run([exe, rom, "--frames", frames, "--check", "none", "--input",
                      os.path.join(root, "tests", "inputs", "accuracycoin-all.toml"),
                      "--dump-mem", "0400..04FF"], capture_output=True, text=True).stdout
mem = {}
for line in out.splitlines():
    if line.startswith("mem "):
        a, rest = line[4:].split(":")
        for i, b in enumerate(rest.split()):
            mem[int(a, 16) + i] = int(b, 16)
asm = open(asm_path, encoding="latin-1").read()
addr = {m[1]: int(m[2], 16) for m in re.finditer(r"^(result_\w+)\s*=\s*\$([0-9A-Fa-f]+)", asm, re.M)}
passed, failed = 0, []
# ^\s*table: skip the entries AccuracyCoin comments out (";table ...", e.g. RMW $2007 Extra Write)
for m in re.finditer(r'^\s*table\s+"([^"]+)",\s*\$FF,\s*(result_\w+)', asm, re.M):
    name, res = m[1], m[2]
    v = mem.get(addr.get(res, -1))
    if v is None or res == "result_Unimplemented":
        continue
    if v & 3 == 1:
        passed += 1
    else:
        failed.append((name.strip(), v >> 2 if v & 3 == 2 else None, v))
for name, code, v in failed:
    print(f"FAIL {name:<36} " + (f"code {code}" if code is not None else f"not run (byte {v:02X})"))
print(f"passed {passed} / {passed + len(failed)}")

if "--sync" in sys.argv:
    # Rewrite tests/accuracycoin.toml: keep the causes of tests still failing, drop fixed ones,
    # add new failures with a TODO cause.
    path = os.path.join(root, "tests", "accuracycoin.toml")
    text = open(path, encoding="utf-8").read()
    head = text[: text.index("[[fail]]")]
    causes = {m[1]: m[2] for m in re.finditer(r'\[\[fail\]\]\nname = "([^"]*)"\ncode = \d+\ncause = "([^"]*)"', text)}
    body = []
    for name, code, v in failed:
        cause = causes.get(name, "TODO: new failure, cause not yet investigated")
        body.append(f'[[fail]]\nname = "{name}"\ncode = {code if code is not None else 0}\ncause = "{cause}"\n')
    open(path, "w", encoding="utf-8").write(head + "\n".join(body))
    print(f"synced {len(failed)} failures into tests/accuracycoin.toml")
