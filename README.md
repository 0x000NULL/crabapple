<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/branding/logo/png/crabapple-lockup-night@2x.png">
  <img src="docs/branding/logo/png/crabapple-lockup@2x.png" alt="Crabapple">
</picture>

# Crabapple

Crabapple is a from-scratch, cycle-accurate NES / Famicom emulator in Rust, Fruit Basket No. 7.
It is a 2A03 CPU with every bus cycle modelled, a dot-accurate 2C02 PPU, the APU, and the
mappers that cover the library. It is built clean-room from the NESdev Wiki and the public test
ROMs, and it plays cartridge images only (iNES and NES 2.0). No BIOS is needed.

Where it stands:
- The CPU, PPU, APU and MMC3 test suites from the NESdev community all pass: nestest matches its
  log exactly, plus the blargg CPU, PPU, APU and DMA suites and mmc3_test_2.
- AccuracyCoin scores 136/144, and every remaining failure is documented.
- About 70 boards are supported, including MMC5, VRC6/7, Namco 163 and Sunsoft 5B with their
  expansion audio.
- Of a 1,393-set No-Intro library, 1,293 titles run to a moving picture headless (the other
  static ones are menus or need an accessory, and every one was reviewed). SMB, Zelda,
  Mega Man 1-6, Castlevania I-III, Metroid, Kirby, SMB3, Punch-Out!! and Battletoads all play.
- Ten popular games (Zelda, Metroid, Contra, Tetris, Duck Hunt, Punch-Out!!, SMB2, Ninja Gaiden,
  Excitebike, Final Fantasy) are played by input scripts in the test suite: see
  `docs/playthroughs.md` for the screenshots.
- The player has save states, rewind (hold Backspace), an NTSC composite filter, the Zapper on
  the mouse, the Four Score, and PAL colours for PAL games.

Packages for Windows and Linux are on the GitHub release page (v0.9.0 is the first).
`QUICKSTART.md` covers running the player. `PROGRESS.md` gives the current state,
`docs/COMPAT.md` lists every test ROM and title with its result, and `docs/library-compat.md`
has the library sweep.

## Building

```powershell
cargo build --release --workspace
scripts/fetch-tests.ps1                 # test ROMs into tools/tests (gitignored)
$env:NES_TESTS_DIR = "$PWD\tools\tests"
cargo test --workspace
```

Linux builds need the ALSA and udev headers (`libasound2-dev libudev-dev`).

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

`--headless` runs without a window through the same harness as `nes-test` and exits 0 on a
pass, 1 on a fail and 2 on an error.

The player is the Fruit Basket frontend Strawberry uses (the shared
[fruit-basket](https://github.com/0x000NULL/fruit-basket) crates): a library of cartridges with
title-screen labels, the game on a dark letterbox at whole-number scales, a pause menu drawn in
the picture, eight save-state slots per game, settings laid out as a manual, and a developer
bench. Battery saves go to `<rom>.sav` and states to `<rom>.s1.state` … `.s8.state`, beside the
ROM. Settings live in `<config dir>/crabapple/settings.toml`.

| Player 1 | Player 2 | NES |
|---|---|---|
| Z | G | A |
| X | F | B |
| Right Shift | 1 | SELECT |
| Enter | 2 | START |
| arrows | W A S D | D-pad |

Gamepads: South = A, East = B, Start, Select, the D-pad and the left stick. The first pad
connected is player 1, the second player 2 (`gamepad_ports` in the settings file pins pads by
UUID). Everything is rebindable in Settings.

| Key | Does |
|---|---|
| Esc / P | pause menu (resume, save and load states, reset, settings, bench, quit) |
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

Settings › Saves · Accessories plugs in the Zapper (the mouse) and the Four Score (players 3-4
on pads 3-4); Settings › Picture filter has an NTSC TV composite filter.

For launchers and the couch: `--slot N` starts from save-state slot N (1-8), `--fullscreen`
opens a borderless window at the display size for that run, and `--exit-on-quit` makes the
pause menu's QUIT close the program. `--record-input FILE` writes the session's buttons as an
input script that `nes-test --input` replays.

![The library](docs/screenshots/window-library.png)

## Layout

- `nes-core`: the emulator. It has no I/O and no dependencies by default.
- `nes-test`: the headless harness (`nes-test` CLI and the `cargo test` ROM driver).
- `nes-frontend`: the `crabapple` player, on the fruit-basket crates.

## Name and mark

A crabapple is small, hard and wild: the apple from before the orchard. Cut across, it shows
five seeds in a star. The mark is a 16 × 16 sprite in four colours, shown only at whole-number
scales. See `docs/branding/`.

## Licence

MIT. See `LICENSE`.
