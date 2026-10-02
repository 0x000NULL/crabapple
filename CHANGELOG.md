# Changelog

## Unreleased

- M0: workspace (`nes-core`, `nes-test`, `nes-frontend`), an iNES / NES 2.0 loader with
  a CRC32-keyed header-fix hook, the headless harness, the test-ROM fetch script, and CI.
- M1: the 2A03 CPU, with every opcode including the unofficial ones, the exact bus cycles, and
  interrupt polling with NMI hijack. nestest matches its log line for line, including the PPU
  dot and cycle columns.
