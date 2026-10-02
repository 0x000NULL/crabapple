//! The discrete-logic boards: UxROM (2), CNROM (3), AxROM (7), Color Dreams (11), GxROM (66).
//! Each is a single register written anywhere in $8000-$FFFF. Bus conflicts (the ROM driving the
//! data bus at the same time) are modelled where the board has them: the written value is ANDed
//! with the ROM byte at that address.

use super::{Board, Mapper};
use crate::cart::Mirroring;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    UxRom,
    CnRom,
    AxRom,
    ColorDreams,
    GxRom,
}

pub struct Simple {
    b: Board,
    kind: Kind,
    reg: u8,
    /// AND the written value with the ROM byte (NES 2.0 submapper 2 for 2/3/7; iNES: off).
    conflicts: bool,
}

impl Simple {
    pub fn new(mut b: Board, kind: Kind) -> Self {
        let sub = b.header.as_ref().map_or(0, |h| h.submapper);
        let conflicts = matches!(kind, Kind::UxRom | Kind::CnRom | Kind::AxRom) && sub == 2;
        if kind == Kind::AxRom {
            b.mirroring = Mirroring::SingleLow;
        }
        Simple { b, kind, reg: 0, conflicts }
    }

    fn prg(&self, addr: u16) -> u8 {
        match self.kind {
            Kind::UxRom => {
                if addr < 0xC000 {
                    self.b.prg_bank(0x4000, self.reg as usize, addr)
                } else {
                    self.b.prg_bank(0x4000, self.b.prg_last(0x4000), addr)
                }
            }
            Kind::CnRom => self.b.prg_bank(0x8000, 0, addr),
            Kind::AxRom => self.b.prg_bank(0x8000, (self.reg & 0x07) as usize, addr),
            Kind::ColorDreams => self.b.prg_bank(0x8000, (self.reg & 0x03) as usize, addr),
            Kind::GxRom => self.b.prg_bank(0x8000, ((self.reg >> 4) & 0x03) as usize, addr),
        }
    }

    fn chr_bank(&self) -> usize {
        match self.kind {
            Kind::CnRom => self.reg as usize,
            Kind::ColorDreams => (self.reg >> 4) as usize,
            Kind::GxRom => (self.reg & 0x03) as usize,
            _ => 0,
        }
    }
}

impl Mapper for Simple {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => self.b.wram_read(addr),
            0x8000..=0xFFFF => Some(self.prg(addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x6000..=0x7FFF => self.b.wram_write(addr, v),
            0x8000..=0xFFFF => {
                let v = if self.conflicts { v & self.prg(addr) } else { v };
                self.reg = v;
                if self.kind == Kind::AxRom {
                    self.b.mirroring = if v & 0x10 != 0 { Mirroring::SingleHigh } else { Mirroring::SingleLow };
                }
            }
            _ => {}
        }
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            self.b.chr_bank(0x2000, self.chr_bank(), addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let bank = self.chr_bank();
            self.b.chr_bank_write(0x2000, bank, addr, v)
        } else {
            self.b.nt_write(addr, v, ciram)
        }
    }
    fn board(&self) -> &Board {
        &self.b
    }
    fn board_mut(&mut self) -> &mut Board {
        &mut self.b
    }
    fn save_regs(&self) -> Vec<u8> {
        vec![self.reg]
    }
    fn load_regs(&mut self, d: &[u8]) {
        if let Some(&r) = d.first() {
            self.reg = r;
        }
    }
}
