<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/branding/logo/png/crabapple-lockup-night@2x.png">
  <img src="docs/branding/logo/png/crabapple-lockup@2x.png" alt="Crabapple">
</picture>

# Crabapple

Crabapple is an NES and Famicom emulator for Windows, macOS and Linux. It's part of Fruit Basket: 15 console
emulators and one launcher. No BIOS file needed.

<img src="docs/media/hero.gif" alt="Crabapple running Super Mario Bros. 3" width="480">

[![Download the Fruit Basket launcher](https://img.shields.io/badge/download-Fruit%20Basket%20launcher-c0392b)](https://projects.ethanaldrich.net/fruit-basket/launcher/) [![Latest release](https://img.shields.io/github/v/release/0x000NULL/crabapple?label=release)](https://github.com/0x000NULL/crabapple/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/crabapple/total?label=GitHub%20downloads)](https://github.com/0x000NULL/crabapple/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/crabapple)](LICENSE)

Or download Crabapple alone: https://projects.ethanaldrich.net/fruit-basket/crabapple/ · Compatibility list: https://projects.ethanaldrich.net/fruit-basket/crabapple/compat.txt.html

Crabapple is written from scratch in Rust. It's a cycle-accurate NES / Famicom emulator, Fruit Basket No. 7.
It models every bus cycle of the 2A03 CPU, and the 2C02 PPU is dot-accurate. It also has the APU and the mappers
that cover the library. It's built from the NESdev Wiki and the public test ROMs. It only plays cartridge images
(iNES and NES 2.0), and it doesn't need a BIOS.

Where it stands:
- The NESdev community's CPU, PPU, APU and MMC3 test suites all pass. nestest matches its log exactly. The
  blargg CPU, PPU, APU and DMA suites and mmc3_test_2 pass too.
- AccuracyCoin scores 136/144, and every remaining failure is documented.
- About 70 boards are supported. That includes MMC5, VRC6/7, Namco 163 and Sunsoft 5B with their expansion audio.
- Fourteen games are played by hand-written input scripts in the test suite. Each script plays to a point only
  input can reach. The games are Zelda, Metroid, Contra, Tetris, Duck Hunt, Punch-Out!!, SMB2, Ninja Gaiden,
  Excitebike and Final Fantasy, plus SMB 1-1, SMB3 1-1, Mega Man 2 and Battletoads. See `docs/playthroughs.md`
  for the screenshots.
- On the compatibility list, "in-game" (23 titles) means a reviewed gameplay frame is pinned in
  `tests/compat.toml`. That's the fourteen scripted games, plus nine more whose pinned frame shows gameplay.
- The library sweep is a weaker check. It runs each of 1,393 No-Intro sets headless, taps Start, and only checks
  that the picture moves (`docs/library-compat.md`). 1,293 do. Those titles boot, but they aren't confirmed
  playable. The ones that stay static in the sweep are menus or need an accessory. I reviewed every one of them.
- The player has save states, rewind (hold Backspace), run-ahead and Game Genie codes. It resumes where you left
  off, and the library has Recent and Favourites tabs. It also has an NTSC composite filter, the Zapper on the
  mouse, the Four Score, and PAL colours for PAL games.

Packages for Windows, Linux and macOS (x64 and arm64) are on the GitHub release page. The latest is v1.0.0, and
it's also in the Fruit Basket launcher's feed.
`QUICKSTART.md` covers running the player. `CONTRIBUTING.md` has building, testing and the rules.
`docs/COMPAT.md` lists every test ROM and title with its result. `docs/library-compat.md` has the library sweep.

## Building

```powershell
cargo build --release --workspace
scripts/fetch-tests.ps1                 # test ROMs into tools/tests (gitignored)
$env:NES_TESTS_DIR = "$PWD\tools\tests"
cargo test --workspace
```

Rust 1.89 or later. Linux builds need the ALSA and udev headers (`libasound2-dev libudev-dev`).

## Running

```powershell
cargo run --release -p nes-frontend                       # the library (./Games, or Settings › System)
cargo run --release -p nes-frontend -- game.nes           # straight into a game (.nes or .zip)
cargo run --release -p nes-frontend -- --library D:\Roms  # an extra library folder for this run
cargo run --release -p nes-frontend -- game.nes --scale 3 # a 768 x 720 window
cargo run --release -p nes-frontend -- game.nes --mute    # or --no-audio (wall-clock pacing)
cargo run --release -p nes-frontend -- game.nes --bench 1200   # headless speed: frames per second
cargo run --release -p nes-frontend -- --headless --frames 600 --dump-screen out.png game.nes
```

`--headless` runs without a window, through the same harness as `nes-test`. It exits 0 on a pass, 1 on a fail
and 2 on an error.

The player is the same Fruit Basket frontend that Strawberry uses (the shared
[fruit-basket](https://github.com/0x000NULL/fruit-basket) crates). It has a library of cartridges with title-screen
labels. The game sits on a dark letterbox at whole-number scales, and the pause menu is drawn in the picture. There
are eight save-state slots per game, settings laid out as a manual, and a developer bench.

Battery saves go to `<rom>.sav`. States go to `<rom>.s1.state` … `.s8.state`, and the resume point goes to
`<rom>.s9.state`. Each state has its picture as `<rom>.s<N>.png`. Game Genie codes go to `<rom>.cheats.toml`.
All of those are next to the ROM. Settings are in `<config dir>/crabapple/settings.toml`.

| Player 1 | Player 2 | NES |
|---|---|---|
| Z | G | A |
| X | F | B |
| Right Shift | 1 | SELECT |
| Enter | 2 | START |
| arrows | W A S D | D-pad |

Gamepads: South = A, East = B, Start, Select, the D-pad and the left stick. The first pad connected is
player 1, the second player 2. `gamepad_ports` in the settings file pins pads by UUID. Everything is rebindable
in Settings.

| Key | Does |
|---|---|
| Esc / P | pause menu (resume, save and load states, cheats, reset, settings, bench, quit) |
| Guide, or Select+Start held 1 s (pad) | pause menu from a controller |
| Tab (hold) | fast-forward |
| Backspace (hold) | rewind |
| F1 / F3 | save / load the current slot |
| F2 | the save states screen |
| F4 | reset |
| F5 | write the `.sav` now |
| N | advance one frame while paused |
| F11 | screenshot beside the ROM |
| F10 / F12 | dump the registers / the developer bench |

Settings › Saves · Accessories plugs in the Zapper (the mouse) and the Four Score (players 3-4 on pads 3-4).
Settings › Picture filter has an NTSC TV composite filter.

In the library, Z plays, X ejects, F3 resumes the newest save state and F2 opens the save states. F4 and
Shift+F4 (or a pad's shoulder buttons) turn the All, Recent and Favourites tabs. F5 (or a pad's Y) stars the
selected game.

- Run-ahead (Settings › Sound & timing: off, 1 or 2 frames) shows the game one or two frames ahead. So it
  responds to your buttons sooner. It costs about one extra frame of CPU per frame. SMB runs at ~280 fps headless
  with 1 frame. VRC7 music may click, because the FM chip's analogue state is not part of a save state.
- Resume (Settings › Saves: ask, always, off) keeps your place when you quit in the middle of a game. Next time
  the game starts from the library, it asks RESUME / START OVER over the picture where you stopped. Or it resumes
  straight away. `--slot N`, `--no-resume` and the library's Resume skip it.
- Cheats (pause menu › CHEATS): Game Genie codes, 6 or 8 letters, or raw `AAAA:VV` and `AAAA?CC:VV`. A raw code
  on RAM ($0000-$1FFF) or work RAM ($6000-$7FFF) holds that byte. `+` chains several codes into one cheat. A
  switches a code on or off, and SELECT twice deletes it. ADD CODE takes a code and a name from the keyboard.
- CHEAT LIST: a built-in list of about 38,000 cheats for 1,800 games, from libretro-database (CC BY-SA 4.0, see
  `CHEATS-LICENSE.txt`). A game is found by its PRG+CHR CRC32, so renamed ROMs still match. Otherwise it's found
  by its No-Intro file name. A switches a listed cheat on or off and copies it into the game's own codes. 1,030
  of the 1,376 games in a full No-Intro set have cheats. `python scripts/build-cheatdb.py` refreshes the list.

  The game's codes are kept beside the ROM, and you can edit them by hand:

  ```toml
  [[code]]
  code = "SXIOPO"
  name = "Infinite lives"
  on = true
  ```

For launchers and the couch:
- `--slot N` starts from save-state slot N (1-8).
- `--no-resume` starts from power-on without offering the resume point. The resume point is kept.
- `--fullscreen` opens a borderless window at the display size for that run.
- `--exit-on-quit` makes the pause menu's QUIT close the program.
- `--record-input FILE` writes the session's buttons as an input script that `nes-test --input` replays.

![The library](docs/screenshots/window-library.png)

## Layout

- `nes-core`: the emulator. It has no I/O and no dependencies by default.
- `nes-test`: the headless harness (`nes-test` CLI and the `cargo test` ROM driver).
- `nes-frontend`: the `crabapple` player, on the fruit-basket crates (v0.5.0).

The docs shared by every Fruit Basket emulator are in
[fruit-basket/docs](https://github.com/0x000NULL/fruit-basket/tree/main/docs). ECOSYSTEM covers how the fruits
and the launcher fit together. LAUNCHER-CONTRACT has the flags and files the launcher relies on. There's also
RELEASING, and DEPS has the dependency versions every fruit shares.

## Name and mark

A crabapple is small, hard and wild: the apple from before the orchard. Cut across, it shows
five seeds in a star. The mark is a 16 × 16 sprite in four colours, shown only at whole-number
scales. See `docs/branding/`.

## How it's built

Most of this code is written by an AI coding agent. I set the rules it works under and the
documents it can use. I write some of the code myself and review the rest. I test the builds by
hand and decide what ships. `docs/COMPAT.md` lists what was tested.

## Licence

MIT (see `LICENSE`). The built-in cheat list is libretro-database's, under CC BY-SA 4.0: see
`CHEATS-LICENSE.txt`. The Fruit Basket and Crabapple names, marks and icons are not covered by the MIT License.
See `NOTICE`.
