//! nestest.nes in automation mode: start at $C000 after the reset sequence, emit one trace line
//! per instruction and compare it with nestest.log (the Nintendulator log that ships with the
//! ROM) line by line on PC, instruction bytes, A X Y P SP, the PPU scanline/dot and CYC.
//! The disassembly column is not compared: its annotations are the logger's, not the CPU's.
//! At the end, $02 and $03 hold the official / unofficial failure codes (0 = all passed).

use anyhow::{Context, Result};
use nes_core::cpu::trace::trace_key;
use std::path::Path;

pub struct NestestResult {
    pub lines: usize,
    pub matched: usize,
    pub mismatch: Option<(usize, String, String)>,
    pub result_ok: bool,
    pub codes: (u8, u8),
}

impl NestestResult {
    pub fn summary(&self) -> String {
        match &self.mismatch {
            None => format!("{}/{} lines match; $02=${:02X} $03=${:02X}", self.matched, self.lines, self.codes.0, self.codes.1),
            Some((n, want, got)) => format!("line {} differs ({} matched)\n  want: {want}\n   got: {got}", n + 1, self.matched),
        }
    }
}

/// `log` defaults to `nestest.log` beside the ROM.
pub fn run(rom: &Path, log: Option<&Path>) -> Result<NestestResult> {
    let log_path = log.map(Path::to_path_buf).unwrap_or_else(|| rom.with_file_name("nestest.log"));
    let text = std::fs::read_to_string(&log_path).with_context(|| format!("reading {}", log_path.display()))?;
    let want: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut nes = crate::build_nes(rom, None)?;
    nes.cpu.pc = 0xC000;
    let mut matched = 0;
    let mut mismatch = None;
    for (i, w) in want.iter().enumerate() {
        let got = nes.trace_line();
        if trace_key(w) != trace_key(&got) {
            mismatch = Some((i, w.to_string(), got));
            break;
        }
        matched += 1;
        nes.step();
    }
    let codes = (nes.peek(0x02), nes.peek(0x03));
    Ok(NestestResult { lines: want.len(), matched, result_ok: mismatch.is_none() && codes == (0, 0), mismatch, codes })
}
