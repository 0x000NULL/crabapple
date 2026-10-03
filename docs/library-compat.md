# Library compatibility

A headless sweep of 1393 No-Intro NES sets (`scripts/triage.py`). Each ROM runs 1800 frames
with Start tapped every 120 frames (`tests/inputs/start-menus.toml`) and gets one of these
results. *moving*: the picture changed. *static*: identical frames at 75% and 100% of the run
(usually a menu waiting for input). *blank*: a single colour. *jammed*: a KIL opcode.
*unsupported*: the mapper isn't implemented. *error*: the image didn't load.

| Result | ROMs |
|---|---|
| moving | 1293 |
| static | 70 |
| blank | 12 |
| jammed | 1 |
| unsupported | 16 |
| error | 1 |
| timeout | 0 |

Sound in the last second of the run: 1042 of 1393.
250 of the moving ROMs moved only on the second pass (`--rerun static`, `tests/inputs/menus-any.toml`: menus that want A, B, Select or Down).

## Unsupported mappers

| Mapper | ROMs |
|---|---|
| 157 | 6 |
| 547 | 4 |
| 188 | 3 |
| 96 | 2 |
| 105 | 1 |

## Static

Reviewed on the contact sheet (2026-10-02): every one renders correctly. They are menus,
pause screens, name entry, attract loops, or titles waiting for an accessory (R.O.B. for
Gyromite and Stack-Up, the Family Trainer mat, the Barcode World reader).

## Jammed

Famicom Jump II freezes at first power-on because its WRAM starts zeroed, as the wiki
documents for hardware; a soft reset starts it (docs/COMPAT.md, mapper 153).

- Famicom Jump II - Saikyou no 7 Nin (Japan).zip (mapper 153) pc=8003

## Blank

Most of these are a black transition frame at exactly frame 1800, not a fault. Renders at
frames 300/900/1700 (reviewed 2026-10-02) show Castelian, Darkman, Dragon Power, Gumshoe,
Jongbou, Last Armageddon, Rush'n Attack and Tom & Jerry running; Elysion loops its credits
until Start opens its menu, and Perman runs its intro and title. The two Nantettatte!!
sub-cartridge sets need the sub-cartridge. See docs/COMPAT.md for the real failures.

- Castelian (USA).zip (mapper 2) 
- Darkman (USA).zip (mapper 1) 
- Dragon Power (USA).zip (mapper 66) 
- Elysion (Japan).zip (mapper 1) 
- Gumshoe (USA, Europe).zip (mapper 66) 
- Jongbou (Japan).zip (mapper 2) 
- Last Armageddon (Japan).zip (mapper 4) 
- Nantettatte!! Baseball + Nantettatte!! Baseball - Ko-Game Cassette - '91 Kaimaku Hen (Japan).zip (mapper 68) 
- Nantettatte!! Baseball + Nantettatte!! Baseball - Ko-Game Cassette - OB All Star Hen (Japan).zip (mapper 68) 
- Perman (Japan).zip (mapper 32) 
- Rush'n Attack (USA).zip (mapper 2) 
- Tom & Jerry - The Ultimate Game of Cat and Mouse! (USA).zip (mapper 4) 

## Error

- Nintendo Entertainment System.zip (mapper ) error: no .nes entry in Games\Nintendo Entertainment System.zip
