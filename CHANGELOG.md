# Changelog

## Unreleased

- M0: workspace (`nes-core`, `nes-test`, `nes-frontend`), an iNES / NES 2.0 loader with
  a CRC32-keyed header-fix hook, the headless harness, the test-ROM fetch script, and CI.
- M1: the 2A03 CPU, with every opcode including the unofficial ones, the exact bus cycles, and
  interrupt polling with NMI hijack. nestest matches its log line for line, including the PPU
  dot and cycle columns.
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
  `--no-audio` and `--fullspeed` are new. CI installs the ALSA and udev headers.
