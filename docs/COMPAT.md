# Compatibility

Every test ROM in `tests/golden.toml` and every title in `tests/compat.toml`, with its result.
Each failure states its cause. CI runs the test-ROM suite on every push.

## CPU

| Test | Result | Notes |
|---|---|---|
| nestest (automation, $C000) | PASS | 8991/8991 lines: PC, bytes, A X Y P SP, PPU dot, CYC |
| SingleStepTests 65x02 nes6502 | PASS | 243 opcodes × 10,000 cases with every bus cycle compared (local only: 1.2 GB) |
| instr_test-v5 01-16 singles | PASS | |
| instr_test-v5 all_instrs | — | needs MMC1 (M5) |
| instr_timing 1-instr_timing, 2-branch_timing | FAIL | needs the APU length counter to time instructions (M4) |

### Deliberate divergences

- **LXA ($AB) magic constant = $FF.** LXA is unstable on hardware: the constant depends on the
  chip and its temperature. blargg instr_test-v5 03-immediate requires $FF. The SingleStepTests
  vectors assume $EE, so the SST driver skips $AB. ANE ($8B) uses $EE, which the vectors pin and
  blargg does not test.
- **KIL opcodes** freeze the CPU. The bus keeps cycling (`$FFFF` reads), so the PPU keeps
  running. SST skips them because it models a stopped clock.

## Header fixes

None yet.
