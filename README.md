<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/branding/logo/png/crabapple-lockup-night@2x.png">
  <img src="docs/branding/logo/png/crabapple-lockup@2x.png" alt="Crabapple">
</picture>

# Crabapple

Crabapple is a from-scratch, cycle-accurate NES / Famicom emulator in Rust, Fruit Basket No. 7.
It is a 2A03 CPU with every bus cycle modelled, a dot-accurate 2C02 PPU, the APU, and the
mappers that cover the library. It is built clean-room from the NESdev Wiki and the public test
ROMs, and it plays cartridge images only (iNES and NES 2.0). No BIOS is needed.

It is under construction, milestone by milestone. `PROGRESS.md` gives the current state, and
`docs/COMPAT.md` lists every test ROM and title with its result.

## Building

```powershell
cargo build --release --workspace
scripts/fetch-tests.ps1                 # test ROMs into tools/tests (gitignored)
$env:NES_TESTS_DIR = "$PWD\tools\tests"
cargo test --workspace
```

Run a ROM headless and dump the last frame:

```powershell
cargo run --release -p nes-frontend -- --headless --frames 600 --dump-screen out.png game.nes
```

## Layout

- `nes-core`: the emulator. It has no I/O and no dependencies by default.
- `nes-test`: the headless harness (`nes-test` CLI and the `cargo test` ROM driver).
- `nes-frontend`: the `crabapple` player.

## Name and mark

A crabapple is small, hard and wild: the apple from before the orchard. Cut across, it shows
five seeds in a star. The mark is a 16 × 16 sprite in four colours, shown only at whole-number
scales. See `docs/branding/`.

## Licence

MIT. See `LICENSE`.
