# Contributing to Crabapple

Crabapple is a cycle-accurate NES / Famicom emulator, written from scratch in Rust. It's Fruit Basket No. 7.
Its siblings are Strawberry (GBA), Olive (Game Boy), Mulberry (SNES), Pomegranate and Grenadine (PS2).
`docs/ARCHITECTURE.md` is the design contract. `docs/COMPAT.md` lists every test ROM and title with its
result. For failures, it gives the cause.

## Ground rules

- The NESdev Wiki is the spec. Never copy code from Mesen, puNES,
  FCEUX or other emulators. Test ROM sources and public hardware docs are fine to use. I can't
  accept a contribution that's derived from another emulator's code.
- Cartridge images only (`.nes`, iNES and NES 2.0, or a `.zip` holding one). There's no BIOS, so
  FDS stays unimplemented.
- A milestone is done only when its gate passes headless via `cargo test`. Don't weaken, skip or
  special-case a test to pass it. Goldens in `tests/golden.toml` and `tests/compat.toml` are
  re-pinned only after reviewing the `--png`.
- No per-game hacks unless COMPAT.md documents and justifies them. Header fixes go in
  `nes-core/src/cart/header_fix.rs`, keyed by CRC32 and documented the same way.
- ROMs are never committed. `Games/` and `tools/` are gitignored. Paths come from env: `NES_ROM`,
  `NES_TESTS_DIR` (see `.env.example`).
- Read `docs/branding/README.txt` before any UI, README, icon, window title or about screen. Apply it
  exactly. The names and marks are not MIT-licensed (see `NOTICE`).
- The cheat list (`nes-frontend/assets/cheats-nes.txt.gz`) is libretro-database's, under CC BY-SA
  4.0 (`CHEATS-LICENSE.txt`). Rebuild it with `scripts/build-cheatdb.py` instead of editing it.
- Commits are signed. A change that causes a regression doesn't go in.

## Layout

```
nes-core/      no deps by default (feature `savestate` = serde + bincode 1.x)
  cpu/         2A03: mod.rs (cycle primitives, interrupt polling, sequences), ops.rs (every
               opcode, exact dummy cycles), trace.rs (nestest.log-format lines), tests.rs
  ppu/         2C02, one dot per tick: loopy v/t/x/w, bg pipeline, per-dot sprite evaluation
               (overflow bug), VBL race, open-bus decay; fb = palette index | emphasis<<6
  apu/         mod.rs (frame counter, register file, exact non-linear mixer, 48 kHz + filters,
               /IRQ one cycle late), channels.rs (pulse, triangle, noise, DMC with DMA request)
  bus.rs       CPU address space, master clock (PPU caught up before and after each access),
               OAM + DMC DMA engine (get = odd cycles), pad /OE, OUT latch, Zapper sensing
  timing.rs    master-clock ratios and access phases per region
  cart/        iNES / NES 2.0 header, CRC32, header_fix (empty until needed)
  mappers/     Mapper trait (cpu/ppu access, ppu_addr, ppu_reg_write, cpu_clock, irq, audio,
               save_loaded) + Board. Boards: nrom, mmc1 (+155), simple (2/3/7/11/66), mmc3
               (+118/119/206), mmc2 (9/10), mmc5, vrc24, vrc6, vrc7, vrc_irq, n163, fme7,
               bandai (16/153/159 + EEPROM), discrete (34/71/79/87/140/146/180), more (the long
               tail: 13 18 32 33 48 65 67 68 70 72 75 76 77 78 80 82 88 89 92 93 95 152 154 184
               185 210)
  input.rs     standard pads (24-bit serial), Four Score, Zapper
  cheats.rs    Game Genie (6/8 letters, raw AAAA:VV / AAAA?CC:VV incl. RAM, `+` chains), applied
               in Bus::read_raw
  nes.rs       Nes: run_frame/step/reset/set_buttons/set_zapper/set_four_score/set_cheats
  palette.rs   the generated 2C02 palette (composite levels -> YIQ -> sRGB), per region
  state.rs     savestates (NESS v2, bincode, CRC-checked; saved through a borrowed StateRef)
nes-test/      lib: load_rom (.nes/.zip), fb_hash (xxh3-64), palette (re-export of nes-core's), checks
               (blargg $6000 protocol, auto-detected), nestest (log diff), golden manifest,
               input scripts (manifest: submapper, region); bin nes-test (--trace, --pcm,
               --dump-mem, --record); tests: roms.rs (golden + compat), singlestep.rs,
               accuracycoin.rs (vs tests/accuracycoin.toml), apu_mixer.rs (audio-checked),
               savestate.rs, cheats.rs, battery.rs (Zelda, needs Games/)
nes-ffi/       rlib, the C ABI of the iOS and Android apps (CORE-ABI v1, `fb_nes_*`), so ABI and
               NESS state-version changes affect both: nes-core only (savestate), RGBA frames,
               48 kHz ring (200 ms), states, SRAM, Zapper, cheats; tests/abi.rs = CORE-ABI tests
               1-6. Never add frontend deps (minifb, cpal, gilrs, dirs, zip, clap, basket-*);
               check `cargo build -p nes-ffi --target aarch64-apple-ios(-sim)`; ci.yml checks
               aarch64-linux-android on every push
nes-frontend/  bin `crabapple`, the player on fruit-basket v0.5.0 (basket-ui, basket-app,
               basket-build), ported from Strawberry's gba-frontend: app.rs (screens + Session),
               glue.rs (nes-core behind SaveRam/Snapshot/Platform; NES_SLOTS = "NESL"), pixels.rs
               (the texel colour table: 512 game colours, dimmed, grey, Pixel palette), brand.rs,
               window.rs (letterbox, overscan crop, 8:7, filters), input.rs (NES_BUTTONS, two
               keyboards), settings.rs, config.rs (CLI incl. --headless, --record-input,
               --slot N, --no-resume, --fullscreen, --exit-on-quit),
               debug_ui.rs, rewind.rs (delta-coded state ring), ntsc.rs (composite encode/decode
               filter), record.rs (--record-input -> input script), cheats.rs (<rom>.cheats.toml),
               cheatdb.rs (the built-in CHEAT LIST, assets/cheats-nes.txt.gz from libretro-database,
               CC BY-SA, see CHEATS-LICENSE.txt; rebuilt by scripts/build-cheatdb.py),
               recent.rs (the library's Recent tab), overlay/ (pause menu with RESET and CHEATS,
               the resume prompt, toasts, 5x5 font), screens/ (library with All/Recent/Favourites
               tabs, states, settings, bench), pinned.rs (render hashes) + render_tests.rs
               (review PNGs). Session also does run-ahead and resume (slot 9, glue::RESUME_SLOT)
docs/gui/drawings/  the NES line drawings (television, controller, pencil ring for 256x240)
docs/screenshots/   renders of every screen and two window captures (README)
tests/golden.toml   test ROMs (paths relative to NES_TESTS_DIR)
tests/compat.toml   commercial ROM goldens (paths relative to the repo; skipped when absent)
tests/accuracycoin.toml   AccuracyCoin known failures with causes
tests/inputs/       input scripts: press/release per frame, port, RESET, Zapper (aim = [x, y], TRIGGER).
                    Play-throughs (docs/playthroughs.md): zelda-sword, metroid-maru-mari,
                    contra-stage1, tetris-line-clear, duck-hunt-hit, punch-out-glass-joe, smb2-1-1,
                    ninja-gaiden-1-1, excitebike-track1, final-fantasy-party, smb-1-1, smb3-1-1,
                    mega-man-2-airman, battletoads-level1; plus start-menus, menus-any,
                    zelda-register, famicom-jump-2-reset, accuracycoin-all
docs/playthroughs.md      the play-through gallery (screenshots in docs/screenshots/playthroughs/)
scripts/fetch-tests.ps1   nes-test-roms, AccuracyCoin, and (-SingleStep) SingleStepTests 65x02
scripts/accuracycoin.py   decode the AccuracyCoin results (--sync rewrites the toml);
                          accuracycoin_one.py runs one test through the menu
scripts/playcheck.py      checkpoint frames of a ROM + input script side by side (writing play-throughs)
scripts/triage.py         library sweep -> tools/triage/triage.csv + docs/library-compat.md;
                          --rerun static = second pass with menus-any.toml + a contact sheet
scripts/site-data.py      Fruit Basket site files -> target/site/crabapple/: the Windows nightly
                          zip + .sha256 + NIGHTLY, and compat.txt (compat.toml + the sweep)
Games/                    your own cartridge library (gitignored)
```

## Commands

```powershell
scripts/fetch-tests.ps1 -SingleStep          # once; then:
$env:NES_TESTS_DIR = "$PWD\tools\tests"
cargo test --workspace                       # unit + golden.toml + compat.toml + SST (1000/op)
$env:NES_SST_FULL = "1"; cargo test --release -p nes-test --test singlestep   # all 10,000/op
cargo run -p nes-test -- tools/tests/nes-test-roms/other/nestest.nes --check nestest
cargo run -p nes-test -- <rom> --frames 1200                # blargg ROMs auto-detected via $6001
cargo run -p nes-test -- <rom> --frames 600 --png out.png --record
cargo run -p nes-test -- <rom> --frames 2 --trace trace.txt # nestest-format trace
cargo run -p nes-test -- <rom> --frames 330 --trace-from 290 --input s.toml --trace t.txt
cargo run --release -p nes-frontend -- --headless --frames 600 --dump-screen out.png <rom>
python scripts/accuracycoin.py [--sync]                    # AccuracyCoin table (release build first)
python scripts/triage.py Games --jobs 12                   # library sweep (~15 min)
python scripts/triage.py Games --jobs 12 --rerun static    # second pass for menus
python scripts/site-data.py [--compat-only]                # site nightly + compat.txt (no deploy)
cargo run --release -p nes-frontend -- --record-input run.toml <rom>   # record a play-through
cargo run --release -p nes-frontend -- <rom>               # the window; no ROM = the library
cargo run --release -p nes-frontend -- <rom> --bench 1200  # headless fps
cargo test -p nes-frontend --release -- --ignored render_  # review PNGs in target/ui-renders/
$env:CRABAPPLE_PIN_RECORD = "1"; cargo test -p nes-frontend pinned -- --nocapture  # new pins + PNGs
```

Harness exit codes: 0 pass, 1 fail, 2 error. `NES_TESTS_REQUIRED=1` turns the
"NES_TESTS_DIR unset" skip into a failure (CI sets it). Linux builds need the ALSA and udev
headers (`libasound2-dev libudev-dev`).

## Shared UI crates

The frontend uses the fruit-basket repository's crates at v0.5.0 (`basket-ui`, `basket-app`,
`basket-build`; git tag). They were extracted from Strawberry. Don't edit them from here. Use `[patch]` to a
fruit-basket checkout for local development of the crates themselves. The app supplies:
- `Screen{256,240}`
- a colour table for `blit_indexed` (`pixels::lut`: 512 game colours plus the dimmed, grey and Pixel-palette
  texels the overlay and the states screen need)
- `NES_BUTTONS` (menus: A confirm, B back, SELECT/START pages)
- `glue::Machine` for `SaveRam`/`Snapshot`, and `glue::NesPlatform` for the library
- the brand, the region's fps, slot magic `NESL` and app dir `crabapple`

Keys (defaults, rebindable in Settings): player 1 Z=A X=B RShift=Select Enter=Start arrows;
player 2 G=A F=B 1=Select 2=Start WASD (`keymap_p2`); pads South=A East=B, first pad = player
1 (`gamepad_ports`). Esc/P pause menu (pads: Guide, or SELECT+START held 1 s;
`input::PadPause`), Tab fast-forward, F1/F3 save/load slot, F2 save states, F4 reset, F5 write
.sav, N frame step, Backspace (held) rewind, F10 register dump, F11 screenshot, F12 bench.
Settings › Accessories plugs the Zapper (mouse) into port 2 and the Four Score (players 3-4 = pads 3-4).
Library: F4 / Shift+F4 (pads: shoulders) turn the tabs, F5 (pads: Y) stars a game. In the pause menu's ADD
CODE fields, keys are text, not hotkeys. Pinned renders (`nes-frontend/src/pinned.rs`) are re-pinned only
after reviewing the PNGs.

The docs every Fruit Basket repo shares live in the fruit-basket repository's `docs/`
(https://github.com/0x000NULL/fruit-basket/tree/main/docs):
- ECOSYSTEM
- LAUNCHER-CONTRACT: the flags and files the launcher relies on
- RELEASING
- DEPS: the dependency versions every fruit matches (rust-version 1.89)

Read them before a re-pin, a release or a new launcher flag.

## CI

`.github/workflows/ci.yml` runs on GitHub-hosted runners on every push to main and every pull request. It:
- installs `libasound2-dev libudev-dev` (the frontend's cpal and gilrs)
- clones the test ROMs (cached between runs)
- checks nes-ffi for aarch64-linux-android
- runs `cargo test --workspace` with `NES_TESTS_REQUIRED=1`

`release.yml` builds packages for a `v*` tag on Windows, Linux and macOS (x64 and arm64). It publishes them,
each with a `.sha256`. A manual run uploads artifacts only.

AccuracyCoin is pinned to 673ef55 in `ci.yml` and `scripts/fetch-tests.ps1`. That's the commit
`tests/accuracycoin.toml` was written against. Upstream 9fc47e0 is the next accuracy item (docs/COMPAT.md).
It's from 2026-10-05 and has a stricter "Misaligned OAM Behavior", which fails with error 4, plus 2 new tests. The pin keeps CI and local runs testing the same thing. It is not a waiver. To
move it: fix the PPU, run `python scripts/accuracycoin.py --sync`, and bump both pins together.

## Releases

1. Bump the workspace version and add a dated `## vX.Y.Z` CHANGELOG section. Get `cargo test
   --workspace` green, commit and push, and wait for `ci.yml` to go green.
2. A signed `v*` tag runs `release.yml`.
3. At the tagged commit, `python scripts/site-data.py --out target/site/crabapple-vX.Y.Z` writes
   the Fruit Basket site files. New or changed launcher flags need `oldest` raised
   (LAUNCHER-CONTRACT).
4. Record the release in README and QUICKSTART.
