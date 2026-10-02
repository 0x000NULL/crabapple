//! Cartridge boards. A mapper owns PRG/CHR (ROM or RAM), PRG-RAM, any extra nametable RAM, and
//! decides nametable mirroring by resolving every PPU address itself.
//!
//! Contract:
//! - `cpu_read`/`cpu_write` see $4020-$FFFF. `cpu_read` returns `None` for addresses the board does
//!   not drive, so the bus keeps its open-bus value.
//! - `ppu_read`/`ppu_write` see $0000-$3EFF (palette accesses never reach the cartridge). They are
//!   called for every real PPU memory fetch, so boards that watch PPU A12 (MMC3) see each one.
//! - `ppu_addr` is called when the PPU puts an address on its bus without a fetch ($2006 writes).
//! - `cpu_clock` runs once per CPU cycle (cycle-counting IRQs, M2 filters, expansion audio).
//! - `ppu_reg_write` sees CPU writes to $2000-$3FFF; `audio` feeds the APU mixer each cycle.
//! - Mappers are built from the header's mapper and submapper numbers only (`build`).

mod bandai;
mod board;
mod discrete;
mod fme7;
mod mmc1;
mod mmc2;
mod mmc3;
mod mmc5;
mod more;
mod n163;
mod nrom;
mod simple;
mod vrc24;
mod vrc6;
mod vrc7;
mod vrc_irq;

pub use board::Board;

use crate::cart::{Cartridge, Mirroring};
use crate::CoreError;

pub trait Mapper: Send {
    fn cpu_read(&mut self, addr: u16) -> Option<u8>;
    /// Side-effect-free `cpu_read` for debuggers and the test harness.
    fn cpu_peek(&self, addr: u16) -> Option<u8>;
    fn cpu_write(&mut self, addr: u16, v: u8);
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8;
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8;
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]);
    fn ppu_addr(&mut self, _addr: u16) {}
    /// The CPU wrote a PPU register ($2000-$3FFF, reg = addr & 7); MMC5 snoops $2000/$2001.
    fn ppu_reg_write(&mut self, _reg: u16, _v: u8) {}
    /// Expansion audio level this cycle, in the APU mixer's units (0.0 when the board has none).
    fn audio(&self) -> f32 {
        0.0
    }
    fn cpu_clock(&mut self) {}
    fn irq(&self) -> bool {
        false
    }
    /// Battery data was just loaded into `board().prg_ram` (boards whose save lives elsewhere,
    /// such as an EEPROM, copy it in here).
    fn save_loaded(&mut self) {}
    fn board(&self) -> &Board;
    fn board_mut(&mut self) -> &mut Board;
    /// Board-specific registers for savestates (the `Board` is saved separately).
    fn save_regs(&self) -> Vec<u8> {
        Vec::new()
    }
    fn load_regs(&mut self, _data: &[u8]) {}
}

/// Build the mapper the header asks for.
pub fn build(cart: Cartridge) -> Result<Box<dyn Mapper>, CoreError> {
    let id = cart.header.mapper;
    let board = Board::new(cart);
    Ok(match id {
        0 => Box::new(nrom::Nrom::new(board)),
        1 | 155 => Box::new(mmc1::Mmc1::new(board)),
        2 => Box::new(simple::Simple::new(board, simple::Kind::UxRom)),
        3 => Box::new(simple::Simple::new(board, simple::Kind::CnRom)),
        4 | 118 | 119 | 206 => Box::new(mmc3::Mmc3::new(board, id)),
        5 => Box::new(mmc5::Mmc5::new(board)),
        7 => Box::new(simple::Simple::new(board, simple::Kind::AxRom)),
        9 => Box::new(mmc2::Mmc2::new(board, false)),
        10 => Box::new(mmc2::Mmc2::new(board, true)),
        11 => Box::new(simple::Simple::new(board, simple::Kind::ColorDreams)),
        19 => Box::new(n163::N163::new(board)),
        21 | 22 | 23 | 25 => Box::new(vrc24::Vrc24::new(board, id)),
        24 => Box::new(vrc6::Vrc6::new(board, false)),
        26 => Box::new(vrc6::Vrc6::new(board, true)),
        69 => Box::new(fme7::Fme7::new(board)),
        85 => Box::new(vrc7::Vrc7::new(board)),
        66 => Box::new(simple::Simple::new(board, simple::Kind::GxRom)),
        34 | 71 | 79 | 87 | 140 | 146 | 180 => Box::new(discrete::Discrete::new(board, id)),
        16 | 153 | 159 => Box::new(bandai::Bandai::new(board, id)),
        13 | 18 | 32 | 33 | 48 | 65 | 67 | 68 | 70 | 72 | 75 | 76 | 77 | 78 | 80 | 82 | 88 | 89 | 92 | 93 | 95 | 152 | 154 | 184 | 185 | 210 => {
            Box::new(more::More::new(board, id))
        }
        _ => return Err(CoreError::UnsupportedMapper(id)),
    })
}

/// Map a nametable address ($2000-$3EFF) to a CIRAM offset under fixed mirroring.
#[inline]
pub fn mirror(m: Mirroring, addr: u16) -> usize {
    let a = (addr & 0x0FFF) as usize;
    match m {
        Mirroring::Horizontal => (a & 0x3FF) | ((a >> 1) & 0x400),
        Mirroring::Vertical => a & 0x7FF,
        Mirroring::SingleLow => a & 0x3FF,
        Mirroring::SingleHigh => 0x400 | (a & 0x3FF),
        // Four-screen boards supply their own 2 KiB for $2800-$2FFF; see Board::nt_read.
        Mirroring::FourScreen => a & 0x7FF,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirroring() {
        assert_eq!(mirror(Mirroring::Horizontal, 0x2000), 0);
        assert_eq!(mirror(Mirroring::Horizontal, 0x2400), 0);
        assert_eq!(mirror(Mirroring::Horizontal, 0x2800), 0x400);
        assert_eq!(mirror(Mirroring::Horizontal, 0x2C05), 0x405);
        assert_eq!(mirror(Mirroring::Vertical, 0x2400), 0x400);
        assert_eq!(mirror(Mirroring::Vertical, 0x2800), 0);
        assert_eq!(mirror(Mirroring::Vertical, 0x3C01), 0x401);
        assert_eq!(mirror(Mirroring::SingleHigh, 0x2000), 0x400);
    }
}
