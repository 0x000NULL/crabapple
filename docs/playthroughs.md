# Play-throughs

Ten well-known games, each played by a hand-written input script (`tests/inputs/`) to a point
that only input can reach. Each checkpoint frame is pinned in `tests/compat.toml`, so
`cargo test --workspace` replays the scripts and checks the frames whenever `Games/` is present.
Every checkpoint was reviewed before its hash was pinned. A control run of each game with no
input reaches a different final frame, so the progress comes from the script, not an attract demo.

Replay one: `cargo run --release -p nes-test -- "Games/<rom>" --input tests/inputs/<script>.toml --frames N --png out.png`.
Write or adjust one: `python scripts/playcheck.py <rom> <script> --frames a,b,c` lays the
checkpoints side by side. Duck Hunt uses the Zapper steps (`aim = [x, y]`, `TRIGGER`).

Earlier deep scripts, pinned the same way: SMB 1-1 (`smb-1-1.toml`), SMB3 1-1 (`smb3-1-1.toml`),
Mega Man 2 Air Man (`mega-man-2-airman.toml`) and Battletoads level 1 (`battletoads-level1.toml`).

## Zelda

`Legend of Zelda, The (USA) (Rev 1).zip`, script `tests/inputs/zelda-sword.toml`.

| frame 3020 | frame 3800 | frame 4010 |
|---|---|---|
| ![zelda 3020](screenshots/playthroughs/zelda-3020.png) | ![zelda 3800](screenshots/playthroughs/zelda-3800.png) | ![zelda 4010](screenshots/playthroughs/zelda-4010.png) |
| sword taken in the first cave, shown in the A box | walked east onto the next overworld screen (Octoroks, minimap moved) | sword swing on the new screen |

## Metroid

`Metroid (USA).zip`, script `tests/inputs/metroid-maru-mari.toml`.

| frame 1400 | frame 1700 | frame 2150 |
|---|---|---|
| ![metroid 1400](screenshots/playthroughs/metroid-1400.png) | ![metroid 1700](screenshots/playthroughs/metroid-1700.png) | ![metroid 2150](screenshots/playthroughs/metroid-2150.png) |
| over the block structure, the Maru Mari on its pedestal ahead | Maru Mari collected (pedestal empty, item pause) | rolling right in morph ball |

## Contra

`Contra (USA).zip`, script `tests/inputs/contra-stage1.toml`.

| frame 1250 | frame 1500 | frame 1700 |
|---|---|---|
| ![contra 1250](screenshots/playthroughs/contra-1250.png) | ![contra 1500](screenshots/playthroughs/contra-1500.png) | ![contra 1700](screenshots/playthroughs/contra-1700.png) |
| stage 1, running and shooting, an enemy destroyed | jumping onto the first bridge | the bridge explodes behind Bill, swimming |

## Tetris

`Tetris (USA).zip`, script `tests/inputs/tetris-line-clear.toml`.

| frame 1075 | frame 1440 | frame 1520 |
|---|---|---|
| ![tetris 1075](screenshots/playthroughs/tetris-1075.png) | ![tetris 1440](screenshots/playthroughs/tetris-1440.png) | ![tetris 1520](screenshots/playthroughs/tetris-1520.png) |
| pieces rotated and placed, score 35 | the I piece dropping flat into the 4-wide gap | bottom row cleared, LINES 001, score 117 |

## Duck Hunt

`Duck Hunt (World).zip`, script `tests/inputs/duck-hunt-hit.toml`.

| frame 830 | frame 900 | frame 1050 |
|---|---|---|
| ![duck-hunt 830](screenshots/playthroughs/duck-hunt-830.png) | ![duck-hunt 900](screenshots/playthroughs/duck-hunt-900.png) | ![duck-hunt 1050](screenshots/playthroughs/duck-hunt-1050.png) |
| round 1, the duck in flight | Zapper hit, score 500, first HIT marker | the dog holds up the duck |

## Punch-Out!!

`Mike Tyson's Punch-Out!! (Japan, USA) (En) (Rev 1).zip`, script `tests/inputs/punch-out-glass-joe.toml`.

| frame 2800 | frame 3150 | frame 3330 |
|---|---|---|
| ![punch-out 2800](screenshots/playthroughs/punch-out-2800.png) | ![punch-out 3150](screenshots/playthroughs/punch-out-3150.png) | ![punch-out 3330](screenshots/playthroughs/punch-out-3330.png) |
| punches landing on Glass Joe, points 110, his meter draining | Glass Joe knocked down | the referee counts as Joe gets up, points 1120 |

## SMB2

`Super Mario Bros. 2 (USA) (Rev 1).zip`, script `tests/inputs/smb2-1-1.toml`.

| frame 1870 | frame 1981 | frame 2480 |
|---|---|---|
| ![smb2 1870](screenshots/playthroughs/smb2-1870.png) | ![smb2 1981](screenshots/playthroughs/smb2-1981.png) | ![smb2 2480](screenshots/playthroughs/smb2-2480.png) |
| 1-1 outdoors, a turnip pulled up from the grass | the thrown turnip knocks over a Shy Guy | running and jumping through 1-1 to the POW block |

## Ninja Gaiden

`Ninja Gaiden (USA).zip`, script `tests/inputs/ninja-gaiden-1-1.toml`.

| frame 1000 | frame 1200 | frame 1450 |
|---|---|---|
| ![ninja-gaiden 1000](screenshots/playthroughs/ninja-gaiden-1000.png) | ![ninja-gaiden 1200](screenshots/playthroughs/ninja-gaiden-1200.png) | ![ninja-gaiden 1450](screenshots/playthroughs/ninja-gaiden-1450.png) |
| Ryu slashes an enemy, score 100 | further into 1-1, score 300 | score 400, the stage scrolling on |

## Excitebike

`Excitebike (Japan, USA) (En).zip`, script `tests/inputs/excitebike-track1.toml`.

| frame 1200 | frame 1800 | frame 2300 |
|---|---|---|
| ![excitebike 1200](screenshots/playthroughs/excitebike-1200.png) | ![excitebike 1800](screenshots/playthroughs/excitebike-1800.png) | ![excitebike 2300](screenshots/playthroughs/excitebike-2300.png) |
| racing on the throttle, timer 0:05:32 | airborne over the ramps, timer 0:14:92 | further down track 1 |

## Final Fantasy

`Final Fantasy (USA).zip`, script `tests/inputs/final-fantasy-party.toml`.

| frame 1900 | frame 2100 | frame 2250 |
|---|---|---|
| ![final-fantasy 1900](screenshots/playthroughs/final-fantasy-1900.png) | ![final-fantasy 2100](screenshots/playthroughs/final-fantasy-2100.png) | ![final-fantasy 2250](screenshots/playthroughs/final-fantasy-2250.png) |
| party of four named CRAB, APPL, SEED, NESS | on the world map outside Corneria | walked south, the map scrolled to the bridge |
