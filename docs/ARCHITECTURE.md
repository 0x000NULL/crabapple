# Crabapple architecture

## Ownership

`Nes { cpu: Cpu, bus: Bus }`. The bus owns everything else: 2 KiB RAM, `Ppu` (which owns CIRAM,
OAM, palette and the frame buffer), `Apu`, `Box<dyn Mapper>` and `Controllers`. The mapper is
the one trait object, because the board set is open-ended. Everything else is concrete.

`Cpu::step(&mut self, bus: &mut impl CpuBus)` runs one instruction, interrupt sequence or reset
sequence. `CpuBus` is `read`/`write` (one cycle each), `peek`, `nmi_line` and `irq_line`. The
CPU tests and SingleStepTests use a flat-RAM `CpuBus`. The machine uses `Bus`.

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

DMA stalls run inside `Bus::read`, because the 2A03 can only halt on a read cycle. They first
repeat the CPU's pending read as dummy reads, which is the source of the DMC/$4016 conflicts.

## Frame buffer

The frame buffer is 256 × 240 `u16`: a 6-bit palette index (grayscale already applied) plus the
three emphasis bits in bits 6-8. The core never produces RGB. The 512-entry colour table is
generated from the documented composite signal levels (`nes-test/src/palette.rs`), so an NTSC
filter can be added later without touching the core.

## Mappers

`mappers::build(cart)` picks the board from the header's mapper and submapper numbers. iNES 1.0
headers first go through `cart::header_fix` (CRC32 of PRG+CHR), which is empty until a real dump
needs an entry. Every board wraps a `Board`, which holds the storage, the bank helpers that wrap
like address lines, the mirroring and the battery dirty flag. Boards resolve every PPU address
themselves, including nametables, so four-screen, single-screen, MMC5 and CHR-RAM nametables
all fit the same interface. `ppu_read` runs for every real PPU fetch, which is what A12 watchers
(MMC3) need. `ppu_addr` reports address-bus changes that have no fetch ($2006).

## Saves

Battery PRG-RAM goes to `<rom>.sav` beside the ROM (`nes_test::save_path_for`). Savestates use
magic `NESS` plus a u32 `STATE_VERSION`, then bincode, and refuse a version mismatch, as in
Strawberry. `Nes::save_state` / `load_state` are the machine-level API; the CPU, PPU and board
derive serde behind the `savestate` feature, with ROM images skipped and re-adopted from the
live machine.

## Frontend

`nes-frontend` (bin `crabapple`) is Strawberry's frontend on the shared fruit-basket v0.1.0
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
  `basket_app::pads` gives each pad a port (`Ports::Assigned { count: 2 }`, `gamepad_ports`
  first, then connection order). `Video::gather_input` packs player 2's byte into the high byte
  of `UiInput::game_mask`; `Session::set_buttons` hands the two bytes to `Nes::set_buttons`.
- `glue::Machine<'a>(&'a mut Nes)` implements `SaveRam` (battery PRG-RAM to `<rom>.sav`) and
  `Snapshot`; `glue::NES_SLOTS` is the slot format: magic `NESL`, `STATE_VERSION`, a 256x240
  picture of texels, then `Nes::save_state()`, in `<rom stem>.s<N>.state` (eight slots).
- `glue::NesPlatform` is the library's console: `.nes` / `.zip`, `Cartridge::parse` plus
  `mappers::build` (an unsupported board is listed as unreadable), code = CRC32 as 8 hex digits,
  save `battery` / `none`, the title from the file name, slot art, and title captures run
  headless for 600 frames into `<cache dir>/crabapple/captures/`.
- Pacing: `Nes::bus.timing.fps(region)` (60.0988 Hz NTSC) with basket-app's audio-clocked
  period (+-2 % from the ring's fill) at the APU's 48 kHz.
- Branding: `brand.rs` holds the mark (`docs/branding/logo/crabapple-mark.svg` through
  `basket_ui::mark`, whole-number scales only), the icons, and the NES drawings in
  `docs/gui/drawings/` (the Library's television with the picture at 1x, the Settings
  controller, the grease-pencil ring stretched to a 256x240 frame).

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
