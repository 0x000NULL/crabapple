# Compatibility

Every test ROM in `tests/golden.toml` and every title in `tests/compat.toml`, with its result.
Each failure states its cause. CI runs the test-ROM suite on every push. "Screen" means the ROM
reports only on screen: the frame was reviewed and its hash pinned.

## CPU

| Test | Result | Notes |
|---|---|---|
| nestest (automation, $C000) | PASS | 8991/8991 lines: PC, bytes, A X Y P SP, PPU dot, CYC |
| SingleStepTests 65x02 nes6502 | PASS | 243 opcodes × 10,000 cases, every bus cycle compared (local only: 1.2 GB) |
| instr_test-v5: 16 singles, all_instrs, official_only | PASS | |
| instr_timing: 1-instr_timing, 2-branch_timing, combined | PASS | |
| instr_misc: 4 singles, combined | PASS | |
| cpu_dummy_writes (oam, ppumem) | PASS | |
| cpu_exec_space (apu, ppuio) | PASS | |
| cpu_interrupts_v2 1-5 | PASS | |
| cpu_reset: registers, ram_after_reset | PASS | |

## PPU

| Test | Result | Notes |
|---|---|---|
| ppu_vbl_nmi 01-10, combined | PASS | |
| sprite_hit_tests_2005.10.05 01-11 | PASS | result code at $F8 |
| sprite_overflow_tests 1-5 | PASS | result code at $F8 |
| ppu_read_buffer | PASS | |
| ppu_open_bus | PASS | |
| oam_read, oam_stress | PASS | |
| blargg_ppu_tests_2005.09.15b: palette_ram, sprite_ram, vbl_clear_time, vram_access | PASS | screen ($01) |
| blargg_ppu_tests_2005.09.15b: power_up_palette | skipped | blargg's readme: the values are "probably unique to my NES" |

## APU and DMA

| Test | Result | Notes |
|---|---|---|
| apu_test 1-8, combined | PASS | |
| apu_reset: 4015_cleared, 4017_timing, 4017_written, irq_flag_cleared, len_ctrs_enabled, works_immediately | PASS | |
| apu_mixer: dmc, square, triangle | PASS | Audio-checked by `nes-test/tests/apu_mixer.rs`. The residue between the beeps is 1.8% / 3.2% / 2.3% of beep level (gate 5%). |
| apu_mixer: noise | PASS ($6000) | designed to fade in and out audibly; not level-checked |
| dmc_dma_during_read4: dma_2007_write, dma_4016_read, read_write_2007 | PASS | screen ("Passed") |
| dmc_dma_during_read4: dma_2007_read | PASS | screen: CRC 5E3DF9C4, one of the two documented results |
| dmc_dma_during_read4: double_2007_read | PASS | screen: CRC 85CFD627, one of the four documented results |
| sprdma_and_dmc_dma, _512 | FAIL | Reports 528 / 526 clocks. The ROM ships without its expected table, so the overlap rules of DMC DMA during OAM DMA need the nesdev DMA page re-checked (M7). |

## Mappers

| Test | Result | Notes |
|---|---|---|
| mmc3_test_2 1-5 | PASS | MMC3 rev B/C (the default) |
| mmc3_test_2 6-MMC3_alt | PASS | run as NES 2.0 submapper 4 (MMC3A); rev A fails 5-MMC3 by design |
| mmc3_test 1-5 | PASS | |
| mmc3_test 6-MMC6 | skipped | MMC6 (submapper 1) not implemented |
| mmc3_irq_tests 1-4, 6 (rev B) | PASS | result code at $F8 |
| mmc3_irq_tests 5 (rev A) | PASS | submapper 4 |

## Hardware behaviours pinned by these tests

- **/IRQ from the APU reaches the CPU one cycle after the flag changes.** The frame and DMC
  flags change late in the cycle (cpu_interrupts_v2 3 and 5).
- **The odd-frame dot skip samples rendering one dot early**, at dot 338 of the pre-render
  line (ppu_vbl_nmi 10).
- **DMA get cycles are odd CPU cycles** in our numbering, and the DMC and noise timers are
  clocked on APU cycles, so DMC DMA requests always land on the same parity
  (cpu_interrupts_v2 4, sprdma sync).
- **Back-to-back reads of $4016/$4017 clock the pad once.** The pad is clocked by /OE, which
  stays low across consecutive cycles (dma_4016_read).
- **MMC3's A12 filter needs A12 low for 4+ CPU cycles.** With BG at $1000, the 9-dot dip from
  dot 337 to the next line's dot 5 must not clock the counter (mmc3_test_2 4-scanline_timing).
  Sprite pattern fetches drive their address on the first dot of each pair (261/263 in each
  slot).
- **The $2007 read-buffer refill lands 4 dots after the read**, from the address on the bus at
  that time, so a second read in the next CPU cycle returns the stale buffer (double_2007_read).

## Deliberate divergences

- **LXA ($AB) magic constant = $FF.** LXA is unstable on hardware: the constant depends on the
  chip and its temperature. blargg instr_test-v5 03-immediate requires $FF. The SingleStepTests
  vectors assume $EE, so the SST driver skips $AB. ANE ($8B) uses $EE, which the vectors pin and
  blargg does not test.
- **KIL opcodes** freeze the CPU. The bus keeps cycling (`$FFFF` reads), so the PPU keeps
  running. SST skips them because it models a stopped clock.

## Header fixes

None yet.

## Titles

No commercial ROMs are present yet (`Games/` is empty). The M2/M5/M6 title checks (SMB,
Donkey Kong, Balloon Fight, Zelda, Mega Man 2-6, Castlevania, Metroid, Battletoads, SMB3,
Kirby) are pinned in `tests/compat.toml` once the ROMs arrive.
