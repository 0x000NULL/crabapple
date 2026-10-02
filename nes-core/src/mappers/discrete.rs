//! More discrete-logic boards, nesdev wiki pages per mapper number:
//! - 34 BNROM (a 32 KiB PRG latch) / NINA-001 (registers at $7FFD-$7FFF, 4 KiB CHR halves).
//!   NES 2.0 submapper 1 picks NINA-001, 2 picks BNROM; iNES picks NINA-001 when CHR is over
//!   8 KiB.
//! - 71 Camerica BF9093: 16 KiB at $8000 from $C000-$FFFF writes, last bank fixed;
//!   submapper 1 (Fire Hawk) adds single-screen mirroring at $9000.
//! - 79/146 NINA-03/06: writes to $4100-$5FFF with A8 set: bit 3 = 32 KiB PRG, bits 0-2 = CHR.
//! - 87 Jaleco/Konami: $6000-$7FFF writes, CHR with bits 0/1 swapped.
//! - 140 Jaleco JF-11/14: $6000-$7FFF writes, PRG = bits 4-5, CHR = bits 0-3.
//! - 180 UNROM with the switchable bank at $C000 and bank 0 fixed at $8000 (Crazy Climber).

use super::{Board, Mapper};
use crate::cart::Mirroring;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bnrom,
    Nina001,
    Camerica,
    Nina03,
    Jaleco87,
    Jaleco140,
    Unrom180,
}

pub struct Discrete {
    b: Board,
    kind: Kind,
    prg: u8,
    chr: [u8; 2],
    fire_hawk: bool,
}

impl Discrete {
    pub fn new(b: Board, mapper: u16) -> Self {
        let (nes2, sub) = b.header.as_ref().map_or((false, 0), |h| (h.format == crate::cart::Format::Nes2, h.submapper));
        let kind = match mapper {
            34 => {
                if (nes2 && sub == 1) || (!(nes2 && sub == 2) && b.chr_rom.len() > 0x2000) {
                    Kind::Nina001
                } else {
                    Kind::Bnrom
                }
            }
            71 => Kind::Camerica,
            79 | 146 => Kind::Nina03,
            87 => Kind::Jaleco87,
            140 => Kind::Jaleco140,
            _ => Kind::Unrom180,
        };
        let fire_hawk = mapper == 71 && nes2 && sub == 1;
        let mut d = Discrete { b, kind, prg: 0, chr: [0, 1], fire_hawk };
        if kind == Kind::Nina001 && d.b.prg_ram.is_empty() {
            d.b.prg_ram = vec![0; 0x2000];
        }
        d
    }
}

impl Mapper for Discrete {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => self.b.wram_read(addr),
            0x8000..=0xFFFF => Some(match self.kind {
                Kind::Bnrom | Kind::Nina001 | Kind::Nina03 | Kind::Jaleco140 => self.b.prg_bank(0x8000, self.prg as usize, addr),
                Kind::Camerica => {
                    let bank = if addr < 0xC000 { self.prg as usize } else { self.b.prg_last(0x4000) };
                    self.b.prg_bank(0x4000, bank, addr)
                }
                Kind::Unrom180 => {
                    let bank = if addr < 0xC000 { 0 } else { self.prg as usize };
                    self.b.prg_bank(0x4000, bank, addr)
                }
                Kind::Jaleco87 => self.b.prg_bank(0x8000, 0, addr),
            }),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match (self.kind, addr) {
            (Kind::Nina001, 0x7FFD) => self.prg = v & 1,
            (Kind::Nina001, 0x7FFE) => self.chr[0] = v & 0x0F,
            (Kind::Nina001, 0x7FFF) => self.chr[1] = v & 0x0F,
            (Kind::Nina03, 0x4100..=0x5FFF) if addr & 0x100 != 0 => {
                self.prg = (v >> 3) & 1;
                self.chr[0] = v & 7;
            }
            (Kind::Jaleco87, 0x6000..=0x7FFF) => self.chr[0] = ((v & 1) << 1) | ((v >> 1) & 1),
            (Kind::Jaleco140, 0x6000..=0x7FFF) => {
                self.prg = (v >> 4) & 3;
                self.chr[0] = v & 0x0F;
            }
            (_, 0x6000..=0x7FFF) => self.b.wram_write(addr, v),
            (Kind::Bnrom, 0x8000..=0xFFFF) => self.prg = v,
            (Kind::Camerica, 0x8000..=0xBFFF) => {
                if self.fire_hawk {
                    self.b.mirroring = if v & 0x10 != 0 { Mirroring::SingleHigh } else { Mirroring::SingleLow };
                }
            }
            (Kind::Camerica, 0xC000..=0xFFFF) => self.prg = v & 0x0F,
            (Kind::Unrom180, 0x8000..=0xFFFF) => self.prg = v & 0x07,
            _ => {}
        }
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr >= 0x2000 {
            return self.b.nt_read(addr, ciram);
        }
        match self.kind {
            Kind::Nina001 => self.b.chr_bank(0x1000, self.chr[(addr >> 12) as usize & 1] as usize, addr),
            Kind::Nina03 | Kind::Jaleco87 | Kind::Jaleco140 => self.b.chr_bank(0x2000, self.chr[0] as usize, addr),
            _ => self.b.chr_bank(0x2000, 0, addr),
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr >= 0x2000 {
            self.b.nt_write(addr, v, ciram)
        } else {
            self.b.chr_bank_write(0x2000, 0, addr, v)
        }
    }
    fn board(&self) -> &Board {
        &self.b
    }
    fn board_mut(&mut self) -> &mut Board {
        &mut self.b
    }
    fn save_regs(&self) -> Vec<u8> {
        vec![self.prg, self.chr[0], self.chr[1]]
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 3 {
            self.prg = d[0];
            self.chr = [d[1], d[2]];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn board(mapper: u8, prg16: u8, chr8: u8) -> Discrete {
        let mut img = vec![b'N', b'E', b'S', 0x1A, prg16, chr8, mapper << 4, mapper & 0xF0, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..prg16 as usize * 0x4000).map(|i| (i / 0x4000) as u8));
        img.extend((0..chr8 as usize * 0x2000).map(|i| (i / 0x1000) as u8));
        Discrete::new(Board::new(Cartridge::parse(&img).unwrap()), mapper as u16)
    }

    #[test]
    fn variants() {
        let mut ciram = [0u8; 0x800];
        let mut n = board(34, 4, 2); // NINA-001 (CHR > 8K)
        assert!(n.kind == Kind::Nina001);
        n.cpu_write(0x7FFD, 1);
        n.cpu_write(0x7FFF, 3);
        assert_eq!(n.cpu_read(0x8000), Some(2));
        assert_eq!(n.ppu_read(0x1000, &mut ciram), 3);
        let mut c = board(71, 8, 0);
        c.cpu_write(0xC000, 5);
        assert_eq!((c.cpu_read(0x8000), c.cpu_read(0xC000)), (Some(5), Some(7)));
        let mut u = board(180, 8, 0);
        u.cpu_write(0x8000, 3);
        assert_eq!((u.cpu_read(0x8000), u.cpu_read(0xC000)), (Some(0), Some(3)));
        let mut j = board(87, 2, 4);
        j.cpu_write(0x6000, 0b01); // swapped: bank 2
        assert_eq!(j.ppu_read(0x0000, &mut ciram), 4);
        let mut nina = board(79, 4, 4);
        nina.cpu_write(0x4100, 0b1010);
        assert_eq!(nina.cpu_read(0x8000), Some(2));
        assert_eq!(nina.ppu_read(0x0000, &mut ciram), 4);
    }
}
