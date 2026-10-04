//! Crabapple's NES / Famicom core. No I/O: the frontend and the harness feed it a ROM image and
//! buttons, and take frames (palette indices) and audio out. See docs/ARCHITECTURE.md.

pub mod apu;
pub mod bus;
pub mod cart;
pub mod cheats;
pub mod cpu;
pub mod input;
pub mod mappers;
pub mod nes;
pub mod palette;
pub mod ppu;
pub mod state;
pub mod timing;

pub use cart::{Cartridge, Header, Mirroring, Region};
pub use cheats::{Cheat, CheatError};
pub use input::{Buttons, Zapper};
pub use nes::{Nes, Options, StopReason};
pub use ppu::{SCREEN_H, SCREEN_W};
pub use state::{StateError, STATE_VERSION};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    BadHeader(&'static str),
    Truncated(&'static str),
    UnsupportedMapper(u16),
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CoreError::BadHeader(m) => write!(f, "bad iNES header: {m}"),
            CoreError::Truncated(what) => write!(f, "image truncated in {what}"),
            CoreError::UnsupportedMapper(m) => write!(f, "mapper {m} is not supported yet"),
        }
    }
}

impl std::error::Error for CoreError {}
