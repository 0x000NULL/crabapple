# Changelog

## v1.0.0 — 2026-10-06

- 1.0: the hand-play pass in the window, on the release build. SMB, The Legend of Zelda
  and SMB3 play; rewind, the NTSC TV filter, run-ahead, Game Genie codes (`SXIOPO` in SMB),
  RESUME / START OVER and the library's Favourites and Recent tabs all checked by hand. The
  Zapper (Duck Hunt play-through) and the Four Score (unit test) are covered by automated tests
  but were not hand-checked for this release.
- No emulation changes since v0.12.1; save states and battery saves carry over.
- CI checks `nes-ffi` for `aarch64-linux-android`: the Fruit Basket Android app
  (fruit-basket-android `rust/fbandroid`, pinned at 30d368e) links it as well as iOS, so
  `fb_nes_*` changes and `NESS` state-version bumps now affect both apps.

## v0.12.1 — 2026-10-06

- The shared UI crates update to fruit-basket v0.5.0 (a rumble API on gamepads and optional
  library system tags; nothing Crabapple uses changes). The library re-reads each game once
  after updating.
- The test ROM fetch (CI and `scripts/fetch-tests.ps1`) pins AccuracyCoin to 673ef55, the
  commit `tests/accuracycoin.toml` was written against, so an upstream change can't silently move
  the bar.
- `nes-ffi`: the C ABI for the Fruit Basket iOS app (fruit-basket-ios `docs/CORE-ABI.md` v1,
  `fb_nes_*`), an rlib on nes-core alone. RGBA8888 frames through the region's palette, 48 kHz
  audio in a 200 ms ring, save states, battery RAM, Zapper and cheats; NULL- and panic-safe.
  Builds for `aarch64-apple-ios` and `aarch64-apple-ios-sim`.
- The generated 2C02 palette moved from nes-test to `nes_core::palette` so nes-ffi can use it
  without clap or zip; `nes_test::palette` re-exports it and every render is unchanged.
- The Fruit Basket iOS app pins nes-ffi at 5b413f0 (TestFlight build 20261004.2122). Any
  `fb_nes_*` or `FbStatus`/`FbInfo` change needs a CORE-ABI version bump agreed with
  fruit-basket-ios, and a `NESS` state-version bump breaks iOS save states (docs/ARCHITECTURE.md).
- Release packages for macOS, x64 and arm64, from the next tag on.
- release.yml takes `workflow_dispatch`: a manual run builds every package and uploads them as
  workflow artifacts; only a `v*` tag publishes a GitHub release.

## v0.12.0 — 2026-10-03

The Fruit Basket dependency refresh: fruit-basket v0.4.0, edition 2024, Rust 1.89.

- On fruit-basket v0.4.0, with minifb 0.29, tiny-skia 0.12, png 0.18, toml 1 and dirs 7 to
  match it (gilrs stays 0.11). Nothing the player does changes: settings files read and write
  the same, and save states from v0.11.0 load.
- `rust-version = "1.89"`, the minimum every Fruit Basket repo declares; resolver 3.
- The workspace is on Rust edition 2024 (local rustc 1.99).
- `zip` 2 → 8 for `.zip` ROMs (read only: the flate2 decoder, no compressor). A test launches
  a No-Intro style `.zip` and checks that its `.sav`, `.s<N>.state`, `.s<N>.png` and cover are
  all named by the zip's stem, ready for the launcher's `archives .zip`.
- `scripts/site-data.py` writes the Fruit Basket site files: the Windows nightly zip with its
  `.sha256` and `NIGHTLY`, and `compat.txt` from `tests/compat.toml` and the library sweep.
- release.yml: the macOS rows are written out, commented until the Mac has a crabapple runner.

## v0.11.0 — 2026-10-03

Start fresh and save pictures for the Fruit Basket launcher.

- `--no-resume` starts the ROM from power-on without the resume point, whatever Settings ›
  Resume says. The `<rom>.s9.state` file is kept, so a later plain start can still resume;
  quitting this run replaces it as usual. The launcher's Start fresh uses it.
- Release packages come with a `<package>.sha256` beside each one.
- Save pictures for the Fruit Basket launcher: every save state also writes its picture as
  `<rom>.s<N>.png` beside `<rom>.s<N>.state` (deleting the state deletes it), and every title
  capture is copied to `<cache dir>/crabapple/covers/<rom stem>.png`. On fruit-basket v0.3.0.

## v0.10.0 — 2026-10-03

The player release: cheats with a built-in list, run-ahead, resume, library tabs and couch mode.

- Couch mode for the Fruit Basket launcher: `--slot N` starts the ROM from save-state slot N
  (1-8; an empty or unreadable slot boots normally), `--fullscreen` opens a borderless window at
  the display size for that run, `--exit-on-quit` makes the pause menu's QUIT exit with code 0,
  and a gamepad opens the pause menu with Guide or SELECT+START held for one second. The same
  set as Strawberry's.
- Run-ahead (Settings › Sound & timing: off, 1 or 2 frames). The real frame plays and is heard,
  then the next ones run silently with the same input and their picture is shown, and the real
  state is loaded back. Recording, rewind and saves only see real frames. Saving a state no
  longer deep-copies the frame buffer, the sample queue and the ROM images (the bytes are
  unchanged).
- Game Genie codes. 6- and 8-letter codes, plus raw `AAAA:VV` / `AAAA?CC:VV`, patch cartridge
  reads at $8000-$FFFF (CPU, dummy and DMC reads, as the hardware does); 8-letter codes patch
  only while their compare byte is there. They are kept per game in `<rom>.cheats.toml`. The
  pause menu has a CHEATS page: toggle, delete, and ADD CODE typed on the keyboard.
- Resume where you left off (Settings › Saves: ask, always, off). Quitting mid-game keeps the
  place in `<rom>.s9.state`, outside the eight slots. The next start from the library offers
  RESUME / START OVER over that picture, or resumes straight away. Closing the window mid-game
  now also counts the play time.
- A built-in cheat list: about 38,000 cheats for 1,800 games from libretro-database (CC BY-SA
  4.0, `CHEATS-LICENSE.txt`), compiled in (470 KB) and found by the game's PRG+CHR CRC32 or its
  No-Intro name. The pause menu's CHEATS page has a CHEAT LIST to browse it; A switches a cheat
  on or off. Raw codes now also hold RAM ($0000-$1FFF, mirrors included) and work RAM
  ($6000-$7FFF), and `+` chains codes into one cheat.
- Library tabs: All, Recent (newest first) and Favourites (starred). F4 / Shift+F4 or a pad's
  shoulder buttons turn them, F5 or a pad's Y stars a game, and the tab is remembered.

## v0.9.0 — 2026-10-03

The first release: Windows and Linux packages (macOS waits on a runner).

- M0: workspace (`nes-core`, `nes-test`, `nes-frontend`), an iNES / NES 2.0 loader with
  a CRC32-keyed header-fix hook, the headless harness, the test-ROM fetch script, and CI.
- M1: the 2A03 CPU, with every opcode including the unofficial ones, the exact bus cycles, and
  interrupt polling with NMI hijack. nestest matches its log line for line, including the PPU
  dot and cycle columns.
- M2: the 2C02 PPU, dot by dot: the loopy scroll registers, per-dot sprite evaluation including
  the overflow bug, hardware sprite units (counters and shifters), the VBL/NMI race, the odd-frame
  skip, open-bus decay and the delayed $2007 buffer refill.
- M4: the APU, with pulse, triangle, noise and DMC (including DMA cycle stealing and its $4016
  and $2007 conflicts), the frame counter IRQ, the exact non-linear mixer, and 48 kHz output with
  the console's filters.
- M5/M6: MMC1, UxROM, CNROM, AxROM, and MMC3 with its A12 scanline counter (revisions A and B).
  The 19 milestone titles are pinned in `tests/compat.toml`, and a Zelda battery-save round trip
  is tested.
- M7: an AccuracyCoin regression guard (now 136/144, every failure documented), and a large set
  of bus-level fixes: pad /OE, the OUT latch, deferred $4015 acknowledge, the branch double
  poll, SH* after DMA, $2001 rendering toggles reaching the PPU 3 dots late, $2002 sprite flags
  sampled at M2 fall, the load-DMA schedule (3/4 cycles by parity), DMC DMA during OAM DMA
  (halt then dummy), DMC aborts, the 2A03's internal data bus, and register decode during DMA
  (6502 A15-A5 + DMA A4-A0).
- Game fixes: Devil Man (154 one-screen latch), Bird Week (16 KiB PRG mirrored on fixed boards;
  185 submappers 4-7), and Famicom Jump II confirmed hardware-accurate (it needs a reset after
  a zeroed-WRAM power-on). The library sweep has a second pass for menus (`--rerun static`):
  1,293 of 1,393 sets now reach a moving picture, and the remaining 70 static ones were
  reviewed.
- Play-throughs: ten popular games played by input scripts to 30 reviewed checkpoints (Zelda,
  Metroid, Contra, Tetris, Duck Hunt with the Zapper, Punch-Out!!, SMB2, Ninja Gaiden, Excitebike,
  Final Fantasy), pinned in `tests/compat.toml` with a gallery in `docs/playthroughs.md`. Input
  scripts gain Zapper steps; `scripts/playcheck.py` lays checkpoints side by side.
- Tooling: `crabapple --record-input`, `nes-test --trace-from`, deeper play-throughs pinned
  (SMB3 1-1 mid-level, Mega Man 2 Air Man), QUICKSTART.md, and a tag-triggered release
  workflow (Windows, Linux, macOS x64/arm64).
- M8: MMC2/4, MMC5 (with ExRAM and expansion audio), VRC2/4/6/7, Namco 163, FME-7/5B, the Bandai
  FCG with 24C01/24C02 EEPROM saves, and about 30 more boards (Jaleco, Taito, Irem, Sunsoft,
  Namco variants, discrete). Of the 1,393-set library, 1,042 reached a moving picture
  at that point (1,293 after the game fixes and the second sweep pass below).
- M9: PAL and Dendy timing (pal_apu_tests 10/10), savestates (`NESS` v1), the Zapper, the Four
  Score, and region palettes. In the player: the PAL/Dendy colour table for PAL games, the
  Zapper on the mouse and the Four Score (players 3-4 on gamepads 3-4) under Settings ›
  Accessories, rewind (hold Backspace; up to 30 s, delta-coded states), and an NTSC composite
  filter (8 samples per dot with the subcarrier phase tracked from power-on, decoded to YIQ).
- M3: the desktop player, Strawberry's frontend on the shared fruit-basket v0.1.0 crates. A
  library of cartridges with title-screen labels (CRC32 codes, battery saves marked), the game
  at whole-number scales on a dark letterbox, a pause menu drawn in the picture (resume, save
  and load states, reset, settings, bench, quit), eight save-state slots per game (`NESL`
  files beside the ROM), battery saves to `<rom>.sav`, settings as a manual (two keyboards,
  shared gamepad layout, picture size, scanlines / frame blend, overscan crop, 8:7 pixel shape,
  fast-forward limit, volume, audio device, pacing, autosave), and a developer bench (palette
  RAM, PPU registers, channel meters with mutes, CPU). Two controller ports from keyboard and
  gamepads. Audio-clocked pacing at the region's frame rate. Crabapple's mark, icons and
  colours. `--headless` is unchanged; `--bench N`, `--scale`, `--library`, `--mute`,
  `--no-audio` and `--fullspeed` are new. CI installs the ALSA and udev headers. SMB runs at
  60.05 fps windowed with 0 audio underruns.
