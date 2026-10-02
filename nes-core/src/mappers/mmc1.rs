//! Mapper 1, MMC1 (SxROM), nesdev wiki "MMC1".
//!
//! A 5-bit serial port: each write to $8000-$FFFF shifts in bit 0, and the fifth write commits the
//! value to the register selected by A13-A14 (control, CHR0, CHR1, PRG). A write with bit 7 set
//! resets the shift register and forces PRG mode 3. Writes on consecutive CPU cycles (the dummy
//! write of a read-modify-write) are ignored after the first, as the chip only sees the first.
//!
//! 512 KiB boards (SUROM/SXROM) use CHR bit 4 as the 256 KiB PRG outer bank. SXROM-style
//! 32 KiB PRG-RAM uses CHR bits 2-3 as the RAM bank.

use super::{Board, Mapper};
use crate::cart::Mirroring;

pub struct Mmc1 {
    b: Board,
    shift: u8,
    count: u8,
    control: u8,
    chr0: u8,
    chr1: u8,
    prg: u8,
    cycle: u64,
    last_write: u64,
    mmc1a: bool,
}

impl Mmc1 {
    pub fn new(b: Board) -> Self {
        let mmc1a = b.header.as_ref().map_or(false, |h| h.mapper == 155);
        let mut m = Mmc1 { b, shift: 0, count: 0, control: 0x0C, chr0: 0, chr1: 0, prg: 0, cycle: 0, last_write: u64::MAX - 1, mmc1a };
        m.apply_mirroring();
        m
    }

    fn apply_mirroring(&mut self) {
        if self.b.mirroring == Mirroring::FourScreen {
            return;
        }
        self.b.mirroring = match self.control & 3 {
            0 => Mirroring::SingleLow,
            1 => Mirroring::SingleHigh,
            2 => Mirroring::Vertical,
            _ => Mirroring::Horizontal,
        };
    }

    fn outer(&self) -> usize {
        if self.b.prg.len() > 0x40000 {
            ((self.chr0 >> 4) & 1) as usize * 16
        } else {
            0
        }
    }

    fn prg_addr(&self, addr: u16) -> u8 {
        let bank = (self.prg & 0x0F) as usize;
        let outer = self.outer();
        let b16 = match (self.control >> 2) & 3 {
            0 | 1 => (bank & !1) | ((addr as usize >> 14) & 1),
            2 => {
                if addr < 0xC000 {
                    0
                } else {
                    bank
                }
            }
            _ => {
                if addr < 0xC000 {
                    bank
                } else {
                    15
                }
            }
        };
        self.b.prg_bank(0x4000, outer + b16, addr)
    }

    fn chr_bank4(&self, addr: u16) -> usize {
        if self.control & 0x10 == 0 {
            (self.chr0 & 0x1E) as usize | ((addr as usize >> 12) & 1)
        } else if addr < 0x1000 {
            self.chr0 as usize
        } else {
            self.chr1 as usize
        }
    }

    fn wram_enabled(&self) -> bool {
        // MMC1A (mapper 155) has no PRG-RAM disable bit.
        self.mmc1a || self.prg & 0x10 == 0
    }

    fn wram_index(&self, addr: u16) -> usize {
        let base = (addr as usize - 0x6000) & 0x1FFF;
        if self.b.prg_ram.len() > 0x2000 {
            ((self.chr0 as usize >> 2) & 3) * 0x2000 % self.b.prg_ram.len() + base
        } else {
            base
        }
    }
}

impl Mapper for Mmc1 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF if self.wram_enabled() && !self.b.prg_ram.is_empty() => {
                Some(self.b.prg_ram[self.wram_index(addr) % self.b.prg_ram.len()])
            }
            0x8000..=0xFFFF => Some(self.prg_addr(addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x6000..=0x7FFF => {
                if self.wram_enabled() && !self.b.prg_ram.is_empty() {
                    let i = self.wram_index(addr) % self.b.prg_ram.len();
                    if self.b.prg_ram[i] != v {
                        self.b.prg_ram[i] = v;
                        if self.b.battery {
                            self.b.dirty = true;
                        }
                    }
                }
            }
            0x8000..=0xFFFF => {
                let consecutive = self.cycle == self.last_write.wrapping_add(1);
                self.last_write = self.cycle;
                if consecutive {
                    return;
                }
                if v & 0x80 != 0 {
                    self.shift = 0;
                    self.count = 0;
                    self.control |= 0x0C;
                    return;
                }
                self.shift |= (v & 1) << self.count;
                self.count += 1;
                if self.count == 5 {
                    let val = self.shift;
                    match (addr >> 13) & 3 {
                        0 => {
                            self.control = val;
                            self.apply_mirroring();
                        }
                        1 => self.chr0 = val,
                        2 => self.chr1 = val,
                        _ => self.prg = val,
                    }
                    self.shift = 0;
                    self.count = 0;
                }
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.cycle += 1;
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            let bank = if self.b.chr_is_ram() && self.b.chr_ram.len() <= 0x2000 { self.chr_bank4(addr) & 1 } else { self.chr_bank4(addr) };
            self.b.chr_bank(0x1000, bank, addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let bank = if self.b.chr_ram.len() <= 0x2000 { self.chr_bank4(addr) & 1 } else { self.chr_bank4(addr) };
            self.b.chr_bank_write(0x1000, bank, addr, v)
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
        let mut v = vec![self.shift, self.count, self.control, self.chr0, self.chr1, self.prg];
        v.extend_from_slice(&self.cycle.to_le_bytes());
        v.extend_from_slice(&self.last_write.to_le_bytes());
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 6 {
            self.shift = d[0];
            self.count = d[1];
            self.control = d[2];
            self.chr0 = d[3];
            self.chr1 = d[4];
            self.prg = d[5];
            self.apply_mirroring();
        }
        if d.len() >= 22 {
            self.cycle = u64::from_le_bytes(d[6..14].try_into().unwrap());
            self.last_write = u64::from_le_bytes(d[14..22].try_into().unwrap());
        }
    }
}
