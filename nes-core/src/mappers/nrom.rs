//! Mapper 0, NROM: 16 or 32 KiB PRG (16 KiB mirrored), 8 KiB CHR, fixed mirroring. PRG-RAM at
//! $6000 when the header declares it (Family BASIC); test ROMs use it for their status bytes.

use super::{Board, Mapper};

pub struct Nrom {
    b: Board,
}

impl Nrom {
    pub fn new(b: Board) -> Self {
        Nrom { b }
    }
}

impl Mapper for Nrom {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => self.b.wram_read(addr),
            0x8000..=0xFFFF => Some(self.b.prg_bank(0x8000, 0, addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        if let 0x6000..=0x7FFF = addr {
            self.b.wram_write(addr, v)
        }
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            self.b.chr_bank(0x2000, 0, addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            self.b.chr_bank_write(0x2000, 0, addr, v)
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
}
