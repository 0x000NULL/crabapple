"""Build the bundled cheat database, nes-frontend/assets/cheats-nes.txt.gz, from libretro-database
(CC-BY-SA 4.0): its NES .cht files and its No-Intro DAT (for the PRG+CHR CRC32 of each game).

    python scripts/build-cheatdb.py            # clone or update tools/cheatdb/ldb, then build
    python scripts/build-cheatdb.py --offline  # build from the clone already there

Output (UTF-8 text, gzip with a zero timestamp so a rebuild from the same commit is identical):

    #crabapple-cheats 1
    #source https://github.com/libretro/libretro-database <commit> <date>
    @<.cht file stem>\\t<CRC32>,<CRC32>...
    <description>\\t<code>[+<code>...]

A `<game> (Game Genie)` file is merged into `<game>` (duplicate codes dropped). A game whose
name is not in the DAT takes the CRCs of the one DAT game with the same title (the name before
the first " ("), when exactly one has it; otherwise only its name can match.

Codes are kept only when every part is a Game Genie code (6 or 8 letters) or a raw AAAA:VV /
AAAA?CC:VV the core applies (RAM $0000-$1FFF, cartridge $6000-$FFFF); empty codes and register
addresses are dropped, and so is a game left with no codes. Descriptions keep printable ASCII.
"""
import argparse
import gzip
import io
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLONE = os.path.join(ROOT, 'tools', 'cheatdb', 'ldb')
CHT = os.path.join(CLONE, 'cht', 'Nintendo - Nintendo Entertainment System')
DAT = os.path.join(CLONE, 'metadat', 'no-intro', 'Nintendo - Nintendo Entertainment System.dat')
OUT = os.path.join(ROOT, 'nes-frontend', 'assets', 'cheats-nes.txt.gz')
URL = 'https://github.com/libretro/libretro-database.git'

GG = re.compile(r'^[APZLGITYEOXUKSVN]{6}([APZLGITYEOXUKSVN]{2})?$')
RAW = re.compile(r'^([0-9A-F]{4})(\?[0-9A-F]{2})?:([0-9A-F]{2})$')
# the characters libretro replaces with '_' in file names (as the frontend's matcher does)
UNSAFE = '&*/:`<>?\\|"'


def git(*args):
    subprocess.run(['git', '-C', CLONE, *args], check=True)


def fetch():
    if not os.path.isdir(os.path.join(CLONE, '.git')):
        os.makedirs(os.path.dirname(CLONE), exist_ok=True)
        subprocess.run(['git', 'clone', '-q', '--depth', '1', '--filter=blob:none', '--sparse', URL, CLONE], check=True)
    git('sparse-checkout', 'set', 'cht/Nintendo - Nintendo Entertainment System', 'metadat/no-intro')
    git('pull', '-q', '--depth', '1')


def safe(name):
    return ''.join('_' if c in UNSAFE else c for c in name)


def title(name):
    return name.split(' (')[0].strip().lower()


def part_ok(p):
    if GG.match(p):
        return True
    m = RAW.match(p)
    if not m:
        return False
    a = int(m.group(1), 16)
    return a < 0x2000 or a >= 0x6000


def clean(desc):
    s = ''.join(c if ' ' <= c <= '~' else ' ' for c in desc)
    return re.sub(r'\s+', ' ', s).strip()


def crcs_by_name():
    """No-Intro name (made file-safe) -> CRC32s of the headerless image (the `.unh` rom)."""
    out = {}
    name = None
    for line in open(DAT, encoding='utf-8', errors='replace'):
        m = re.match(r'\s*name "(.*)"\s*$', line)
        if m:
            name = m.group(1)
            continue
        m = re.search(r'rom \( name "[^"]*\.unh" size \d+ crc ([0-9A-Fa-f]{8})', line)
        if m and name:
            out.setdefault(safe(name), []).append(m.group(1).upper())
    return out


def read_cht(path):
    fields = {}
    for line in open(path, encoding='utf-8', errors='replace'):
        m = re.match(r'\s*cheat(\d+)_(desc|code)\s*=\s*"(.*)"\s*$', line)
        if m:
            fields.setdefault(int(m.group(1)), {})[m.group(2)] = m.group(3)
    out = []
    for i in sorted(fields):
        code = fields[i].get('code', '').upper().replace(' ', '')
        parts = [p for p in code.split('+') if p]
        if not parts or not all(part_ok(p) for p in parts):
            continue
        desc = clean(fields[i].get('desc', '')) or '+'.join(parts)
        out.append((desc, '+'.join(parts)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--offline', action='store_true')
    args = ap.parse_args()
    if not args.offline:
        fetch()
    rev = subprocess.run(['git', '-C', CLONE, 'log', '-1', '--format=%H %cs'], capture_output=True, text=True, check=True).stdout.strip()
    crcs = crcs_by_name()
    buf = io.StringIO()
    buf.write('#crabapple-cheats 1\n')
    buf.write(f'#source https://github.com/libretro/libretro-database {rev}\n')
    by_title = {}
    for name, c in crcs.items():
        by_title.setdefault(title(name), []).append(c)
    merged = {}
    for f in sorted(os.listdir(CHT)):
        if not f.endswith('.cht'):
            continue
        stem = f[:-4]
        if stem.endswith(' (Game Genie)'):
            stem = stem[: -len(' (Game Genie)')]
        rows = merged.setdefault(stem, [])
        seen = {code for _, code in rows}
        for desc, code in read_cht(os.path.join(CHT, f)):
            if code not in seen:
                seen.add(code)
                rows.append((desc, code))
    games = cheats = with_crc = 0
    for stem in sorted(merged):
        rows = merged[stem]
        if not rows:
            continue
        games += 1
        cheats += len(rows)
        c = crcs.get(stem)
        if c is None:
            same = by_title.get(title(stem), [])
            c = same[0] if len(same) == 1 else []
        with_crc += bool(c)
        buf.write(f'@{stem}\t{",".join(c)}\n')
        for desc, code in rows:
            buf.write(f'{desc}\t{code}\n')
    data = buf.getvalue().encode('utf-8')
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, 'wb') as fh:
        with gzip.GzipFile(filename='', mode='wb', fileobj=fh, mtime=0, compresslevel=9) as gz:
            gz.write(data)
    print(f'{games} games ({with_crc} with a CRC), {cheats} cheats, {len(data)} bytes -> {os.path.getsize(OUT)} bytes gzip')
    print(f'source {rev}')


if __name__ == '__main__':
    sys.exit(main())
