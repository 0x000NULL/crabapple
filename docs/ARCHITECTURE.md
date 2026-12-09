# Crabapple architecture

## Ownership

`Nes { cpu: Cpu, bus: Bus }`. The bus owns everything else: 2 KiB RAM, `Ppu` (which owns CIRAM,
OAM, palette and the frame buffer), `Apu`, `Box<dyn Mapper>` and `Controllers`. The mapper is
the one trait object, because the board set is open-ended. Everything else is concrete.

`Cpu::step(&mut self, bus: &mut impl CpuBus)` runs one instruction, interrupt sequence or reset
sequence. `CpuBus` is `read`/`write` (one cycle each), `peek`, `nmi_line`, `irq_line` and
`take_dma` (whether a DMA stalled the CPU, which SH* needs). The CPU tests and SingleStepTests
use a flat-RAM `CpuBus`. The machine uses `Bus`. A page-crossing branch takes an interrupt that
either of its two polls saw.

## Time

There is no event scheduler. Time advances only inside `Bus::read`/`Bus::write`, one CPU cycle
per call:

1. The master clock advances to the access point: 5 of 12 master clocks for an NTSC read, 7 for
   a write (`timing.rs`). The PPU catches up to one master clock behind that point.
2. The access happens, so a PPU register access lands between two known dots.
3. The master clock advances to the end of the cycle. The PPU catches up, then the APU and the
   mapper tick once.
4. The CPU samples /NMI (edge) and /IRQ (level, masked by I) and keeps the previous cycle's
   sample. After an instruction, it interrupts if the second-to-last cycle's sample says so.

So mid-scanline effects, the VBL/NMI race and the cycle columns of nestest.log all come out of
this one mechanism. PAL (CPU /16, PPU /5) and Dendy (CPU /15, PPU /5) only change the ratios.

DMA stalls run inside `Bus::read`, because the 2A03 can only halt on a read cycle (`run_dma`).
The engine works as follows:
- The halt cycle and any idle cycles repeat the CPU's pending read. That is the source of the
  DMC/$4016 and DMC/$2007 conflicts.
- OAM DMA alternates get (odd CPU cycles) and put cycles.
- DMC DMA goes halt, dummy, (alignment), then reads on a get cycle. A request that arrives while
  OAM DMA is running takes its halt and dummy alongside OAM's work and then steals a get cycle,
  costing OAM 2 cycles, 1 at the second-to-last put, and 3 past the end at the last put.
- A DMC stop 1-2 cycles before a reload would schedule turns that reload into a single halt
  cycle (an aborted DMA, `dmc.dma_abort`), which disappears if that cycle is a write.
- DMA-unit reads go through `dma_read`. They drive only the external data bus, and the 2A03
  decodes its registers from the halted 6502 address's A15-A5 plus the DMA address's A4-A0: while
  the 6502 sits in $4000-$401F a DMA read activates the $4015/$4016/$4017 mirrors, and otherwise a
  DMA aimed at $4000-$401F sees open bus.

The bus keeps two data-bus latches: `open_bus` (external) and `internal_bus` (the 2A03's own,
updated by CPU reads and writes but not DMA reads; a $4015 read updates only it, and its bit 5
comes from it).

The DMC and noise timers are clocked on APU cycles, so DMC requests keep a fixed parity.

Bus-level details from the test ROMs:
- **Pads:** the pad is clocked by /OE, so back-to-back reads of $4016/$4017 shift once and return
  the first read's bit.
- **OUT pins:** they latch the $4016 register at the start of even cycles.
- **APU /IRQ:** it reaches the CPU one cycle after the flags change.
- **$4015 read:** it acknowledges the frame IRQ at the next put-to-get boundary.
- **$4015 DMC enable:** it lands 3 cycles after a put-cycle write and 4 after a get-cycle write, so the load DMA halts on the get of the 2nd APU cycle (wiki "DMA").

## Frame buffer

The frame buffer is 256 × 240 `u16`: a 6-bit palette index (grayscale already applied) plus the
three emphasis bits in bits 6-8. The core never produces RGB. The 512-entry colour table is
generated from the documented composite signal levels (`nes-core/src/palette.rs`). The
frontend's NTSC filter (`nes-frontend/src/ntsc.rs`) re-encodes the same levels at 8 samples per
dot. It uses the colour-subcarrier phase the PPU tracks from power-on (`Nes::video_phase`), then
decodes them to YIQ. On a flat field it reproduces the palette exactly.

## PPU

One dot per `tick`:
- **Background:** a fetch pipeline with the loopy v/t/x/w registers.
- **Sprite evaluation:** per dot, including the overflow bug. The OAM buffer that $2004 returns
  is tracked by dot.
- **Sprite units:** eight units, each an X down-counter plus pattern shifters with
  counting/drawing modes. Counters run on every visible dot, but the shifters only move while
  rendering is on, and dot 339 resets all units to counting.
- **Pre-render line:** it fetches stale secondary OAM against line 5, so sprites can appear on
  scanline 0.
- **Timing quirks:**
  - $2001's rendering bits reach the PPU 3 dots after the write (`RENDER_DELAY`; the wiki says
    "approximately 3-4 dots"), and everything internal uses the delayed copy. The odd-frame skip
    decides from rendering as seen at dot 340.
  - $2002 latches VBL at M2 rise but the sprite flags at M2 fall, so a read just before
    pre-render dot 1 sees the sprite flags already clear.
  - The $2007 buffer refill lands 4 dots after the read, from the address on the bus at that
    time.
  - Open-bus bits decay after ~600 ms.

## APU

- **Channels:** pulse x2, triangle, noise and DMC, each with the envelope, length counter and
  sweep units it needs. Length-counter writes are buffered until after the cycle's half-frame
  clock.
- **Mixer:** the exact non-linear formulas, plus the cartridge's `audio()` expansion level. It is
  box-filtered from the CPU rate to 48 kHz, then run through the console's 90 Hz / 440 Hz
  high-pass and 14 kHz low-pass filters.
- **Frame counter IRQ:** with IRQs inhibited, the $4015 flag still rises for two cycles, but /IRQ
  stays high.

## Input

`Controllers` shifts 24 bits per port. A standard pad returns 1s after its eighth bit. The Four
Score adds pads 3/4 and the signature. A Zapper on port 2 replaces the pad bits with light and
trigger. Light means the aim pixel is bright and the beam passed it within the last 20 lines.

## Mappers

`mappers::build(cart)` picks the board from the header's mapper and submapper numbers. iNES 1.0
headers first go through `cart::header_fix` (CRC32 of PRG+CHR), which is empty until a real dump
needs an entry. Every board wraps a `Board`, which holds the storage, the bank helpers that wrap
like address lines, the mirroring and the battery dirty flag. Boards resolve every PPU address
themselves, including nametables, so four-screen, single-screen, MMC5 and CHR-RAM nametables
all fit the same interface. The other hooks:
- `ppu_read` runs for every real PPU fetch, which is what A12 watchers (MMC3) and MMC5's
  scanline detector need.
- `ppu_addr` reports address-bus changes that have no fetch ($2006).
- `ppu_reg_write` reports CPU writes to $2000-$3FFF (MMC5 snoops the sprite size).
- `cpu_clock` ticks cycle counters and expansion audio.
- `audio` feeds the mixer.
- `save_loaded` lets EEPROM boards (Bandai) take a loaded `.sav`.

NES 2.0 submappers select variants: MMC3 rev A (4), VRC2/VRC4 address lines, and bus conflicts
on discrete boards (2). An iNES 1.0 header gets the most compatible guess.

Game Genie codes (`cheats.rs`, decoded as the wiki's "Game Genie" page lays out the letters)
sit where the hardware does, between the console and the cartridge: `Bus::read_raw` passes
every $6000-$FFFF byte the mapper returns, and every RAM byte, through `Cheat::apply`. A raw
RAM or work-RAM code therefore holds its byte: every read sees the value, while writes still
land in memory underneath, as FCEU's cheat engine does. `Cheat::parse_list` splits
`+`-chained codes. CPU reads, dummy reads and DMC
sample fetches are all patched. An 8-letter code patches only while the cartridge drives its
compare byte, so a bank switch that moves other code under the address leaves it alone. `peek`
shows the cartridge's own byte. `Nes::set_cheats` replaces the list. Codes are not part of a
save state, so they survive loads and resets.

## Saves

Battery PRG-RAM goes to `<rom>.sav` beside the ROM (`nes_test::save_path_for`). Savestates use
magic `NESS` plus a u32 `STATE_VERSION`, then bincode, and refuse a version mismatch, as in
Strawberry. `Nes::save_state` / `load_state` are the machine-level API; the CPU, PPU and board
derive serde behind the `savestate` feature, with ROM images skipped and re-adopted from the
live machine. Saving serialises through a borrowed `StateRef`, the same bytes as the owned
`State` (a unit test holds them equal), so a save copies nothing it does not write. Run-ahead
saves and loads one state per frame.

## Mobile C ABI (iOS and Android)

`nes-ffi` is an rlib exporting `fb_nes_*`, the contract in fruit-basket-ios
`docs/CORE-ABI.md` (v1). Two apps link it by git rev, next to the other fruits' `*-ffi` crates:
the iOS app's one staticlib, `fruit-basket-ios/rust/fbcore`, and its Android twin,
`fruit-basket-android/rust/fbandroid` (JNI to Kotlin). Both pin 7891421 (v1.0.0) as of 2026-10-06. It
depends on nes-core (`savestate`) alone, so it builds for `aarch64-apple-ios`,
`aarch64-apple-ios-sim` and `aarch64-linux-android`; `ci.yml` runs `cargo check -p nes-ffi
--target aarch64-linux-android` on every push (an rlib check, no NDK). Each `run_frame` converts the
frame buffer to RGBA8888 through `nes_core::palette::table_for(region)`, and audio goes into a
48 kHz ring capped at 200 ms.

Stability rule:
- Changing any `fb_nes_*` signature or its semantics needs a CORE-ABI version bump agreed with
  both app repos (iOS and Android). So does changing the Rust spelling of `FbStatus` or `FbInfo`, because fbcore
  const-asserts them against gba-ffi's.
- Bumping the `NESS` state version (`STATE_VERSION`) makes save states unloadable in both apps.
  They then fall back to the `.sav`, so treat it as a user-visible break there too.

## Frontend

`nes-frontend` (bin `crabapple`) is Strawberry's frontend on the shared fruit-basket v0.4.0
crates: `basket-ui` (tokens, canvas, text, widgets, drawings, mark, fmt, input) and
`basket-app` (audio, pacing, saves, slots, prefs, library, pads, icon); `build.rs` embeds
`docs/branding/icons/crabapple.ico` through `basket-build`. `main.rs` imports them under
Strawberry's module names (`crate::ui`, `crate::slots`, ...), so the two apps read alike. The
seams between the generic half and the NES half:

- `config::SCREEN` (256x240) and `pixels::lut()`, the colour table `Canvas::blit_indexed` and
  the window's fast path index by `texel & 0x7FFF`: 0..512 the game palette
  (`nes_test::palette::table()`, index | emphasis << 6), 512..1024 the same dimmed behind the
  pause menu (`I - I*9/16`), 1024..1536 in grey (a slot that cannot load), 1536..1542 the six
  Pixel-palette colours. The overlay therefore draws texels into a copy of the frame and never
  needs RGB; the core's frame buffer is never touched.
- `input::NES_BUTTONS`, a `ButtonSet` in `Buttons` bit order with `MenuRoles` A confirm, B back,
  SELECT / START previous / next page (START also starts). Player 1 and player 2 each have a
  `KeyMap` (`[keymap]`, `[keymap_p2]`); every gamepad shares one `PadMap` (`[gamepad]`) and
  `basket_app::pads` gives each pad a port (`Ports::Assigned { count: 2 }`, 4 with the Four
  Score; `gamepad_ports` first, then connection order). `Video::gather_input` packs player 2's
  byte into the high byte of `UiInput::game_mask` and players 3-4 into `Video::extra_mask`;
  `Session::set_buttons` hands them to `Nes::set_buttons` and re-applies the Four Score every
  frame (a state load would replace it). The Zapper is the mouse: `window_to_nes` inverts the
  letterbox and `Session::set_zapper` plugs it into port 2. `input::PadPause` is the
  controller route to the pause menu (Guide, or SELECT+START held 1 s).
- `glue::Machine<'a>(&'a mut Nes)` implements `SaveRam` (battery PRG-RAM to `<rom>.sav`) and
  `Snapshot`; `glue::NES_SLOTS` is the slot format: magic `NESL`, `STATE_VERSION`, a 256x240
  picture of texels, then `Nes::save_state()`, in `<rom stem>.s<N>.state` (eight slots).
  `Snapshot::picture_rgb` also gives the frame through `pixels::frame_rgb`, so every save writes
  `<rom stem>.s<N>.png` beside the state for the Fruit Basket launcher (deleted with it).
- `glue::NesPlatform` is the library's console: `.nes` / `.zip`, `Cartridge::parse` plus
  `mappers::build` (an unsupported board is listed as unreadable), code = CRC32 as 8 hex digits,
  save `battery` / `none`, the title from the file name, slot art, and title captures run
  headless for 600 frames into `<cache dir>/crabapple/captures/`; basket-app copies each one to
  `<cache dir>/crabapple/covers/<rom stem>.png`, the launcher's `art` path.
- Pacing: `Nes::bus.timing.fps(region)` (60.0988 Hz NTSC) with basket-app's audio-clocked
  period (+-2 % from the ring's fill) at the APU's 48 kHz.
- Branding: `brand.rs` holds the mark (`docs/branding/logo/crabapple-mark.svg` through
  `basket_ui::mark`, whole-number scales only), the icons, and the NES drawings in
  `docs/gui/drawings/` (the Library's television with the picture at 1x, the Settings
  controller, the grease-pencil ring stretched to a 256x240 frame).

Session features beside the screens: `rewind.rs` keeps the last seconds as save states, the
newest whole and the rest XOR-delta coded against their successor (2 frames apart; holding
the rewind key loads one per frame and runs a frame to redraw); `ntsc.rs` is the composite
filter `Video::present_game` uses before scaling when the frame holds game texels only;
`record.rs` writes `--record-input` scripts; `pixels::set_region` picks the PAL colour table.
Run-ahead (`Session::run_ahead_frames`): after the real frame has been run, heard and fed to
rewind and the battery save, the session saves a state, runs 1-2 frames with the same input
while throwing their sound away, and loads the state back. `load_state` keeps the live frame
buffer, so the picture shown is the speculative one. The pads, the Four Score and the Zapper
are part of a state, so `reapply_input` puts the live input back after every load (rewind
uses it too). Run-ahead skips fast-forward and a jammed CPU.
Resume: `App::finish_session` (QUIT, or the window closing) writes the place to slot 9
(`glue::RESUME_SLOT`, `<rom>.s9.state`) with the slot format, so it has a picture and a version
check. `SlotSet` only scans 1-8, so it never shows as a slot. `start_game(rom, offer_resume)`
offers it on a plain start from the library: `Session::offer_resume` resumes straight away or
sets `resume_prompt`, the saved picture that `frame_to_present` draws `overlay/resume.rs` over.
`cheatdb.rs` compiles in `assets/cheats-nes.txt.gz` (built by `scripts/build-cheatdb.py` from
libretro-database, CC BY-SA 4.0), unpacks it on the first lookup and finds a game by the CRC32
of its PRG+CHR (No-Intro's headerless CRC), else by its file name. The pause menu's CHEAT LIST
browses it; switching a cheat on copies it into the game's own list.
`cheats.rs` (frontend) keeps `<rom>.cheats.toml`; the pause menu's CHEATS page edits it, and
its ADD CODE fields take keys as text, ignoring the menu's A/B and the hotkeys.
`recent.rs` keeps `<cache>/crabapple/recent.toml` for the library's Recent tab. Favourites and
the last tab are settings.
Command-line couch flags: `--slot N` (`Session::load_start_slot`), `--no-resume`
(`Cli::offers_resume` is false, so `App::start_game` skips `Session::offer_resume`; the `.s9`
file is left as it is), `--fullscreen`
(`Video::new_fullscreen`, display size from `GetSystemMetrics` on Windows; the window size is
not saved) and `--exit-on-quit` (pause-menu QUIT sets `App::quit`).

Screens are Strawberry's: Library (01), Game with the pause overlay (02; RESET added), Save
states (03), Settings (04; a player toggle on the Controls page, overscan and pixel-shape
items), Bench (D; the game at 2x, palette RAM, PPU registers, five channel meters with mute
ticks on `Apu::mute`, CPU registers and the current instruction in nestest form). The overlay
is laid out in 256x240 and keeps 16 lines clear at the top and the bottom, so a cropped
overscan (8 lines each way) never hides it. The 8:7 pixel aspect stretches each line by
repeating whole columns; rows stay whole-number scaled. `--headless` keeps the harness path
(`nes_test::checks::run_and_check`).

`src/pinned.rs` pins xxh3 hashes of every screen, the overlay, the blits and the slot bytes,
plus the exact `settings.toml`, from synthetic inputs and a frozen clock.
