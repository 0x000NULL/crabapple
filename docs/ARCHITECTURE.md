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
Strawberry. Their machine-level API arrives in M9. The CPU, PPU and board already derive serde
behind the `savestate` feature, with ROM images skipped and re-adopted from the live machine.
