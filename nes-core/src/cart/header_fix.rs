//! Header fixes for bad iNES 1.0 dumps, keyed by CRC32 of PRG+CHR.
//!
//! This is deliberately not a game database. An entry exists only when a specific dump's header is
//! demonstrably wrong (wrong mapper, mirroring, or missing battery bit) and the fix is documented in
//! docs/COMPAT.md with its evidence. NES 2.0 headers are never patched.

use super::{Header, Mirroring};

pub struct Fix {
    pub crc32: u32,
    pub mapper: Option<u16>,
    pub submapper: Option<u8>,
    pub mirroring: Option<Mirroring>,
    pub battery: Option<bool>,
    pub why: &'static str,
}

/// Empty until a real dump needs one (see docs/COMPAT.md "Header fixes").
pub static FIXES: &[Fix] = &[];

pub fn apply(crc32: u32, h: &mut Header) -> Option<&'static Fix> {
    let fix = FIXES.iter().find(|f| f.crc32 == crc32)?;
    if let Some(m) = fix.mapper {
        h.mapper = m;
    }
    if let Some(s) = fix.submapper {
        h.submapper = s;
    }
    if let Some(m) = fix.mirroring {
        h.mirroring = m;
    }
    if let Some(b) = fix.battery {
        if b && !h.battery {
            h.prg_nvram = h.prg_ram.max(8192);
            h.prg_ram = 0;
        }
        h.battery = b;
    }
    Some(fix)
}
