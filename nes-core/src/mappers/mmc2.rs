//! Mappers 9 (MMC2, PxROM: Punch-Out!!) and 10 (MMC4, FxROM: Fire Emblem), nesdev wiki "MMC2"
//! and "MMC4".
//!
//! Each 4 KiB CHR half has two bank registers chosen by a latch. The latch flips when the PPU
//! reads tile $FD or $FE's pattern data. MMC2's low latch reacts to exactly $0FD8 / $0FE8, and its
//! high latch to $1FD8-$1FDF / $1FE8-$1FEF. MMC4 uses the ranges for both. The switch takes effect
//! after the triggering fetch. PRG: MMC2 has an 8 KiB bank at $8000 and the last three 8 KiB banks
//! fixed; MMC4 has a 16 KiB bank at $8000 and the last 16 KiB fixed, plus 8 KiB PRG-RAM.

use super::{Board, Mapper};
use crate::cart::Mirroring;

pub struct Mmc2 {
    b: Board,
    mmc4: bool,
    prg: u8,
    chr: [[u8; 2]; 2],
    latch: [usize; 2],
}

impl Mmc2 {
    pub fn new(b: Board, mmc4: bool) -> Self {
        Mmc2 { b, mmc4, prg: 0, chr: [[0; 2]; 2], latch: [1, 1] }
    }

    fn watch(&mut self, addr: u16) {
        let half = (addr >> 12) as usize & 1;
        let a = addr & 0x0FFF;
        let exact = !self.mmc4 && half == 0;
        let (fd, fe) = if exact { (a == 0x0FD8, a == 0x0FE8) } else { ((0x0FD8..=0x0FDF).contains(&a), (0x0FE8..=0x0FEF).contains(&a)) };
        if fd {
            self.latch[half] = 0;
        } else if fe {
            self.latch[half] = 1;
        }
    }
}

impl Mapper for Mmc2 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => self.b.wram_read(addr),
            0x8000..=0xFFFF if self.mmc4 => {
                let bank = if addr < 0xC000 { self.prg as usize & 0x0F } else { self.b.prg_last(0x4000) };
                Some(self.b.prg_bank(0x4000, bank, addr))
            }
            0x8000..=0xFFFF => {
                let last = self.b.prg_last(0x2000);
                let bank = match addr {
                    0x8000..=0x9FFF => self.prg as usize & 0x0F,
                    0xA000..=0xBFFF => last - 2,
                    0xC000..=0xDFFF => last - 1,
                    _ => last,
                };
                Some(self.b.prg_bank(0x2000, bank, addr))
            }
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x6000..=0x7FFF => self.b.wram_write(addr, v),
            0xA000..=0xAFFF => self.prg = v,
            0xB000..=0xBFFF => self.chr[0][0] = v & 0x1F,
            0xC000..=0xCFFF => self.chr[0][1] = v & 0x1F,
            0xD000..=0xDFFF => self.chr[1][0] = v & 0x1F,
            0xE000..=0xEFFF => self.chr[1][1] = v & 0x1F,
            0xF000..=0xFFFF => self.b.mirroring = if v & 1 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical },
            _ => {}
        }
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        let v = self.ppu_peek(addr, ciram);
        if addr < 0x2000 {
            self.watch(addr);
        }
        v
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            let half = (addr >> 12) as usize & 1;
            self.b.chr_bank(0x1000, self.chr[half][self.latch[half]] as usize, addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let half = (addr >> 12) as usize & 1;
            let bank = self.chr[half][self.latch[half]] as usize;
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
        vec![self.prg, self.chr[0][0], self.chr[0][1], self.chr[1][0], self.chr[1][1], self.latch[0] as u8, self.latch[1] as u8]
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 7 {
            self.prg = d[0];
            self.chr = [[d[1], d[2]], [d[3], d[4]]];
            self.latch = [d[5] as usize & 1, d[6] as usize & 1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn board(mapper: u8) -> Board {
        // 128 KiB PRG, 128 KiB CHR; each 4 KiB CHR bank filled with its own number.
        let mut img = vec![b'N', b'E', b'S', 0x1A, 8, 16, mapper << 4, mapper & 0xF0, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..8 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..16 * 0x2000).map(|i| (i / 0x1000) as u8));
        Board::new(Cartridge::parse(&img).unwrap())
    }

    #[test]
    fn mmc2_latch_switches_after_fd_fe_fetch() {
        let mut m = Mmc2::new(board(9), false);
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0xB000, 4); // low half, $FD
        m.cpu_write(0xC000, 5); // low half, $FE (latch starts at FE)
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 5);
        assert_eq!(m.ppu_read(0x0FD8, &mut ciram), 5, "the triggering fetch uses the old bank");
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 4);
        m.ppu_read(0x0FD9, &mut ciram); // MMC2's low latch reacts to $0FD8 exactly
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 4);
        m.ppu_read(0x0FE8, &mut ciram);
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 5);
        // PRG: 8 KiB switchable + three fixed.
        m.cpu_write(0xA000, 3);
        assert_eq!(m.cpu_read(0x8000), Some(3));
        assert_eq!(m.cpu_read(0xE000), Some(15));
        assert_eq!(m.cpu_read(0xA000), Some(13));
    }

    #[test]
    fn mmc4_ranges_and_16k_prg() {
        let mut m = Mmc2::new(board(10), true);
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0xB000, 2);
        m.cpu_write(0xC000, 3);
        m.ppu_read(0x0FDC, &mut ciram); // a range, unlike MMC2
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 2);
        m.cpu_write(0xA000, 2);
        assert_eq!(m.cpu_read(0x8000), Some(4)); // 16 KiB bank 2 = 8 KiB bank 4
        assert_eq!(m.cpu_read(0xC000), Some(14));
    }
}
