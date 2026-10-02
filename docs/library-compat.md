# Library compatibility

A headless sweep of 1393 No-Intro NES sets (`scripts/triage.py`). Each ROM runs 1800 frames
with Start tapped every 120 frames (`tests/inputs/start-menus.toml`) and gets one of these
results. *moving*: the picture changed. *static*: identical frames at 75% and 100% of the run
(usually a menu waiting for input). *blank*: a single colour. *jammed*: a KIL opcode.
*unsupported*: the mapper isn't implemented. *error*: the image didn't load.

| Result | ROMs |
|---|---|
| moving | 969 |
| static | 288 |
| blank | 10 |
| jammed | 0 |
| unsupported | 125 |
| error | 1 |
| timeout | 0 |

Sound in the last second of the run: 923 of 1393.

## Unsupported mappers

| Mapper | ROMs |
|---|---|
| 16 | 14 |
| 210 | 12 |
| 18 | 9 |
| 33 | 8 |
| 157 | 6 |
| 80 | 6 |
| 68 | 5 |
| 32 | 5 |
| 185 | 5 |
| 75 | 5 |
| 152 | 4 |
| 159 | 4 |
| 547 | 4 |
| 82 | 4 |
| 184 | 3 |
| 65 | 3 |
| 70 | 3 |
| 188 | 3 |
| 48 | 2 |
| 93 | 2 |
| 67 | 2 |
| 78 | 2 |
| 155 | 2 |
| 96 | 2 |
| 154 | 1 |
| 76 | 1 |
| 95 | 1 |
| 153 | 1 |
| 72 | 1 |
| 88 | 1 |
| 77 | 1 |
| 105 | 1 |
| 89 | 1 |
| 13 | 1 |

## Blank

- Castelian (USA).zip (mapper 2) 
- Darkman (USA).zip (mapper 1) 
- Dragon Power (USA).zip (mapper 66) 
- Elysion (Japan).zip (mapper 1) 
- Ganbare Goemon 2 (Japan).zip (mapper 23) 
- Gumshoe (USA, Europe).zip (mapper 66) 
- Jongbou (Japan).zip (mapper 2) 
- Last Armageddon (Japan).zip (mapper 4) 
- Rush'n Attack (USA).zip (mapper 2) 
- Tom & Jerry - The Ultimate Game of Cat and Mouse! (USA).zip (mapper 4) 

## Error

- Nintendo Entertainment System.zip (mapper ) error: no .nes entry in Games\Nintendo Entertainment System.zip
