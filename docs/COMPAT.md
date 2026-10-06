# Compatibility

Every test ROM in `tests/golden.toml` and every title in `tests/compat.toml`, with its result.
Each failure states its cause. CI runs the test-ROM suite on every push. "Screen" means the ROM
reports only on screen: the frame was reviewed and its hash pinned.

**Summary (2026-10-06):**
- Every CPU, PPU, APU, reset and MMC3 test ROM passes. sprdma_and_dmc_dma only prints a clock table (no reference), so it isn't scored.
- AccuracyCoin 136/144 at the pinned 673ef55 (see AccuracyCoin below).
- PAL APU 10/10.
- The 19 milestone titles boot to gameplay, plus Devil Man, Bird Week and Famicom Jump II; 10 popular games and 2 more are played by scripts to checkpoints only input can reach (`docs/playthroughs.md`).
- Library sweep: 1,293 / 1,393 moving; the 70 static ones were reviewed (`docs/library-compat.md`).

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
| sprdma_and_dmc_dma, _512 | not scored | Prints its clock table (527/528 then 525/526) and "Passed" whatever the counts; the ROM has no expected table and none is in the repo. The overlap rules it measures (wiki "DMA": a DMC fetch costs OAM DMA 2 cycles, 1 on the second-to-last put, 3 past the end on the last) are implemented and AccuracyCoin "DMC DMA + OAM DMA" passes. |

## PAL / Dendy

| Test | Result | Notes |
|---|---|---|
| pal_apu_tests 01-11 | PASS | run as PAL (manifest `region = "pal"`); result code at $F8 |
| blargg_apu_2005.07.30 01-11 (NTSC) | PASS | screen ($01) |

The PAL and Dendy PPUs swap the red/green emphasis bits (`palette::table_for`); the player
switches to that table when a PAL or Dendy game loads. The NTSC filter encodes and decodes the
NTSC signal for every region (a PAL decoder isn't modelled).

## Input devices

The Four Score (24-bit stream with signature) and the Zapper (light from the beam position and
pixel brightness) are covered by core unit tests. In the player both are under Settings ›
Accessories: the Zapper follows the mouse (left button fires, right button fires away from the
screen) and the Four Score takes players 3 and 4 from the third and fourth gamepads. Players 3
and 4 have no keyboard bindings.

## Mappers

| Test | Result | Notes |
|---|---|---|
| mmc3_test_2 1-5 | PASS | MMC3 rev B/C (the default) |
| mmc3_test_2 6-MMC3_alt | PASS | run as NES 2.0 submapper 4 (MMC3A); rev A fails 5-MMC3 by design |
| mmc3_test 1-5 | PASS | |
| mmc3_test 6-MMC6 | skipped | MMC6 (submapper 1) not implemented |
| mmc3_irq_tests 1-4, 6 (rev B) | PASS | result code at $F8 |
| mmc3_irq_tests 5 (rev A) | PASS | submapper 4 |

## Boards (M8)

| Mapper | Board | Coverage | Notes |
|---|---|---|---|
| 0, 1, 2, 3, 7, 11, 66 | NROM, MMC1, UxROM, CNROM, AxROM, Color Dreams, GxROM | test ROMs | bus conflicts on 2/3/7 only with NES 2.0 submapper 2 |
| 4 | MMC3 (rev B/C; rev A = submapper 4) | mmc3_test_2, mmc3_irq_tests | MMC6 not implemented |
| 118, 119, 206 | TxSROM, TQROM, Namcot 108 (MMC3 core) | MMC3 suites (shared core) | |
| 34, 71, 79, 87, 140, 146, 180 | BNROM/NINA-001, Camerica, NINA-03/06, Jaleco, UNROM-180 | unit tests | |
| 5 | MMC5 | unit tests + mmc5exram / mmc5test_v2 screens | vertical split and PCM read mode not implemented |
| 9, 10 | MMC2, MMC4 | unit tests | |
| 19 | Namco 163 | unit tests | 8-channel wavetable audio, mixed as the average of active channels |
| 21, 22, 23, 25 | VRC2, VRC4 | unit tests | iNES 1.0 ORs both address-line candidates |
| 24, 26 | VRC6a/b | unit tests | pulses + saw |
| 16, 153, 159 | Bandai FCG / LZ93D50 (24C02 / SRAM / 24C01) | EEPROM unit tests; all 19 library games boot | Famicom Jump II (153) freezes on a black screen at first power-on because its WRAM starts zeroed; a soft reset then starts it. The wiki documents exactly this on hardware, so it isn't patched: press Reset once (pinned with `tests/inputs/famicom-jump-2-reset.toml`) |
| 13, 18, 32, 33, 48, 65, 67, 68, 70, 72, 75, 76, 77, 78, 80, 82, 88, 89, 92, 93, 95, 152, 154, 184, 185, 210 | the long tail (`mappers/more.rs`: Jaleco, Taito, Irem, Sunsoft 1-4, VRC1, Namco 108/175/340 variants, CPROM, discrete) | library sweep | 100+ library titles boot. 185 honours NES 2.0 submappers 4-7 (the chip-select value that enables CHR) and uses the wiki's 'first two reads disabled' fallback for submapper 0; Bird Week, B-Wings and Sansuu 1-3 play. 154 takes its one-screen bit from every $8000-$FFFF write (Devil Man plays). Fixed boards with 16 KiB PRG mirror it at $C000 (Bird Week read the wrong half before). Nantettatte!! Baseball sub-cartridge sets (68) need the sub-cartridge |
| 69 | FME-7 / 5B | unit tests | 5B PSG with log volume |
| 85 | VRC7 | unit tests | **FM audio is an approximate model** (float sines, dB envelopes), not bit-exact; the patch table is the wiki's hardware dump |

No commercial ROMs are present, so none of these boards has been checked against a game yet.

## AccuracyCoin

**136 / 144** (the five DRAW entries print power-on state and aren't counted). Guarded by
`nes-test/tests/accuracycoin.rs` against `tests/accuracycoin.toml`. `scripts/accuracycoin.py` prints
the table, and `scripts/accuracycoin_one.py "<name>"` runs one test through the menu.

Pinned to AccuracyCoin 673ef55 (CI and `scripts/fetch-tests.ps1`). Upstream 9fc47e0 (2026-10-05)
is not yet passed: its stricter "Misaligned OAM Behavior" fails with error code 4, and its 2 new tests
are unscored. That is the next accuracy item, deferred until after the Android project (PROGRESS.md,
next steps).

| Test | Error | Cause |
|---|---|---|
| OAM Corruption | 2 | not modelled: disabling rendering mid-scanline corrupts OAM |
| $2004 Stress Test | 2 | OAM buffer modelled per dot for clear/eval/fetch, but not the overflow-state reads of OAM2 or the exact read/write sub-dot phases |
| $2007 Stress Test | 2 | not modelled: what a $2007 read during rendering loads into the read buffer (the address bus is shared with the fetch in flight) |
| BG Serial In | 2 | not modelled: the BG shift registers' serial input while their reload is suppressed |
| ALE + Read | 2 | not modelled: $2007 read ALE timing corrupting an in-flight pattern fetch |
| Hybrid Addresses | 2 | not modelled: $2006 write mixing into an in-flight nametable fetch address |
| Frozen OAM2 Increment | 2 | not modelled: the OAM2 address register and its overflow flag during sprite fetch (we index OAM2 by slot) |
| Misaligned OAM2 Address | 4 | test 4: no OAM2 address register (OAM2 is indexed by slot), so disabling rendering during sprite fetch does not misalign it |

## Hardware behaviours pinned by these tests

- **/IRQ from the APU reaches the CPU one cycle after the flag changes.** The frame and DMC
  flags change late in the cycle (cpu_interrupts_v2 3 and 5).
- **$2001 rendering toggles reach the PPU 3 dots after the write** (the wiki's "approximately
  3-4 dots"). The odd-frame skip decides from rendering as seen at dot 340. 3 is the only delay
  that keeps ppu_vbl_nmi 10 passing, and it makes AccuracyCoin Stale Sprite Shift Regs pass.
- **$2002 latches VBL at M2 rise but the sprite flags at M2 fall**, ~1.9 dots later, so a read
  just before pre-render dot 1 sees VBL set and the sprite flags clear (AccuracyCoin $2002 flag
  timing).
- **A DMC request that arrives during OAM DMA takes a halt cycle, then a dummy cycle**, before
  its get. So it costs OAM 2 cycles, 1 at the second-to-last put, and 3 past the end at the last
  put (wiki "DMA"; AccuracyCoin DMC DMA + OAM DMA).
- **A $4015 DMC enable lands 3 cycles after a write on a put cycle, 4 after one on a get**, so the
  load DMA halts on the get cycle of the 2nd APU cycle after the write (wiki "DMA"; AccuracyCoin
  DMA + $2002 Read).
- **A DMC stop 1-2 cycles before a reload would schedule halts the CPU for one cycle** and the DMA
  aborts (none if that cycle is a write). Stops are explicit ($4015 D4 = 0, which lands after the
  write cycle's DMC tick, so a reload scheduled on that tick still runs) or implicit (a 1-byte
  sample ending). Wiki "DMA"; AccuracyCoin Explicit and Implicit DMA Abort.
- **The 2A03 has an internal data bus apart from the external one.** CPU reads and writes update
  both; the DMA units' reads update only the external bus; a $4015 read updates only the
  internal bus and its bit 5 comes from it (AccuracyCoin Internal Data Bus).
- **The 2A03 decodes its registers from the 6502's A15-A5 and the 2A03 bus's A4-A0.** While the
  6502 sits in $4000-$401F, a DMA read at A also activates $4000 | (A & $1F): $4015 hands the DMA
  its status (clearing the frame IRQ) without driving the external bus, and $4016/$4017 clock
  the pad and drive bits 0-4 over the memory byte. Otherwise a DMA aimed at $4000-$401F sees open
  bus (wiki "DMA"; AccuracyCoin DMC DMA Bus Conflicts, APU Register Activation, Controller
  Clocking).
- **DMA get cycles are odd CPU cycles** in our numbering, and the DMC and noise timers are
  clocked on APU cycles, so DMC DMA requests always land on the same parity
  (cpu_interrupts_v2 4, sprdma sync).
- **Back-to-back reads of $4016/$4017 clock the pad once.** The pad is clocked by /OE, which
  stays low across consecutive cycles (dma_4016_read).
- **MMC3's A12 filter needs A12 low for 4+ CPU cycles.** With BG at $1000, the 9-dot dip from
  dot 337 to the next line's dot 5 must not clock the counter (mmc3_test_2 4-scanline_timing).
  Sprite pattern fetches drive their address on the first dot of each pair (261/263 in each
  slot).
- **Back-to-back pad reads return the first read's bit**; the OUT pins latch $4016 on even
  cycles only (AccuracyCoin Controller Clocking 5, Controller Strobing 3-4).
- **$4015 acknowledges the frame IRQ at the next put->get boundary**; with IRQs inhibited the
  $4015 flag still rises for two cycles but /IRQ stays high (AccuracyCoin APU Frame Counter
  IRQ 6-L). The DMC enable's 3/4-cycle landing is above (DMC L-M).
- **A page-crossing branch takes an interrupt seen by either of its polls** (Interrupt Flag
  Latency E).
- **Sprite units are counters plus shifters with counting/drawing modes**; the pre-render line
  fetches stale secondary OAM against line 5, so sprites can appear on scanline 0.
- **The $2007 read-buffer refill lands 4 dots after the read**, from the address on the bus at
  that time, so a second read in the next CPU cycle returns the stale buffer (double_2007_read).

## Deliberate divergences

- **LXA ($AB) magic constant = $FF.** LXA is unstable on hardware: the constant depends on the
  chip and its temperature. blargg instr_test-v5 03-immediate requires $FF. The SingleStepTests
  vectors assume $EE, so the SST driver skips $AB. ANE ($8B) uses $EE, which the vectors pin and
  blargg does not test.
- **VRC7 FM synthesis is approximate.** The wiki gives the patch table (used as dumped) but not
  the chip's internals, so the operators are float sines (half-rectified where the patch says),
  the envelopes are dB ramps with estimated rates (attack approximated, rate 63 ~ 48 dB in ~1 ms),
  the AM/vibrato LFOs are 3.7 Hz / 4.8 dB and 6.4 Hz / ±0.4%, and key scaling and feedback use
  heuristic formulas, with no log-sin/exp tables. It only matters for Lagrange Point and Tiny
  Toon Adventures 2; a 30 s capture of Lagrange Point (`nes-test ... --pcm`) is the listening
  check. The FM operators' analogue state (phase, envelope level) is not part of a save state:
  a load rebuilds the chip from its registers, so a sounding note restarts at its next key-on.
  With run-ahead on, that happens every frame, so VRC7 music can click; the Run-ahead setting
  says so.
- **KIL opcodes** freeze the CPU. The bus keeps cycling (`$FFFF` reads), so the PPU keeps
  running. SST skips them because it models a stopped clock.

## Header fixes

None yet.

## Titles

The 19 milestone titles are pinned in `tests/compat.toml`: each boots into gameplay or its menus,
with the frame reviewed before pinning. `Games/` is local (1,393 No-Intro sets) and gitignored,
so CI skips these.

| Title | Board | Checked | State |
|---|---|---|---|
| Super Mario Bros. | NROM | 1-1 running and jumping; windowed 60.05 fps, 0 audio underruns; 1-1 audio clean (peak -13 dBFS, no clipping or DC) | OK |
| Donkey Kong, Balloon Fight | NROM | gameplay | OK |
| The Legend of Zelda | MMC1 + battery | registers a name; battery RAM survives a power cycle (`tests/battery.rs`) | OK |
| Mega Man 2 | MMC1 | stage select | OK |
| Castlevania | UxROM (bus conflicts) | stage 1 gameplay | OK |
| Metroid | MMC1 | Brinstar gameplay | OK |
| Battletoads | AxROM | Level 1 gameplay with HUD (the timing canary) | OK |
| Super Mario Bros. 3 | MMC3 | World 1 map with status bar | OK |
| Kirby's Adventure | MMC3 | Vegetable Valley with HUD split | OK |
| Mega Man 3-6 | MMC3 | stage selects | OK |
| Mike Tyson's Punch-Out!! | MMC2 | in the ring | OK |
| Castlevania III | MMC5 | block 1-01 gameplay with status bar | OK |
| Castlevania II, Mega Man, SMB2 | MMC1 / UxROM / MMC3 | status screen / gameplay / player select | OK |

Scripted play-throughs (`docs/playthroughs.md`, with screenshots): Zelda (sword, overworld),
Metroid (Maru Mari), Contra (first bridge), Tetris (a line cleared), Duck Hunt (a Zapper hit),
Punch-Out!! (Glass Joe knocked down), SMB2 (turnip thrown at a Shy Guy), Ninja Gaiden (1-1,
score 400), Excitebike (racing over ramps) and Final Fantasy (party named, world map), 30
checkpoints in all. Also pinned: SMB3 World 1-1 mid-level (`tests/inputs/smb3-1-1.toml`) and Mega
Man 2's Air Man stage (`tests/inputs/mega-man-2-airman.toml`). Battletoads past level 1 needs a
real run: play it with `crabapple --record-input tests/inputs/battletoads-level2.toml <rom>`
and pin the replay.
