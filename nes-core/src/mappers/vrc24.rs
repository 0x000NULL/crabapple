//! Konami VRC2 and VRC4, mappers 21, 22, 23 and 25 (nesdev wiki "VRC2 and VRC4").
//!
//! One register map, with the two register-select lines wired to different CPU address lines per
//! board. The NES 2.0 submapper picks the exact pair. For iNES 1.0 (submapper 0) both candidates
//! are OR'd, which works because no board decodes the other pair.
//!
//! | mapper | submapper 1 | submapper 2 | submapper 3 |
//! |---|---|---|---|
//! | 21 | VRC4a: A1, A2 | VRC4c: A6, A7 | |
//! | 22 | VRC2a: A1, A0 (CHR banks >> 1) | | |
//! | 23 | VRC4f: A0, A1 | VRC4e: A2, A3 | VRC2b: A0, A1 |
//! | 25 | VRC4b: A1, A0 | VRC4d: A3, A2 | VRC2c: A1, A0 |
//!
//! PRG: two 8 KiB banks plus the last two fixed; VRC4 can swap $8000/$C000. CHR: eight 1 KiB banks
//! written as nibble pairs. VRC4 adds four-way mirroring, PRG swap and the VRC IRQ. A VRC2 board
//! without PRG-RAM has a 1-bit latch at $6000-$6FFF (bit 0 reads back, the rest is open bus),
//! which games probe; Ganbare Goemon 2 hangs on a blank screen without it.

use super::vrc_irq::VrcIrq;
use super::{Board, Mapper};
use crate::cart::Mirroring;

pub struct Vrc24 {
    b: Board,
    /// Address-line masks for register bit 0 and bit 1.
    line0: u16,
    line1: u16,
    vrc2: bool,
    chr_shift: u8,
    prg: [u8; 2],
    chr: [u16; 8],
    swap: bool,
    irq: VrcIrq,
    latch: u8,
}

impl Vrc24 {
    pub fn new(mut b: Board, mapper: u16) -> Self {
        let sub = b.header.as_ref().map_or(0, |h| if h.format == crate::cart::Format::Nes2 { h.submapper } else { 0 });
        let (l0, l1, vrc2) = match (mapper, sub) {
            (21, 1) => (0x02, 0x04, false),
            (21, 2) => (0x40, 0x80, false),
            (21, _) => (0x42, 0x84, false),
            (22, _) => (0x02, 0x01, true),
            (23, 1) => (0x01, 0x02, false),
            (23, 2) => (0x04, 0x08, false),
            (23, 3) => (0x01, 0x02, true),
            (23, _) => (0x05, 0x0A, false),
            (25, 1) => (0x02, 0x01, false),
            (25, 2) => (0x08, 0x04, false),
            (25, 3) => (0x02, 0x01, true),
            _ => (0x0A, 0x05, false),
        };
        if b.prg_ram.is_empty() && !vrc2 {
            b.prg_ram = vec![0; 0x2000];
        }
        Vrc24 { b, line0: l0, line1: l1, vrc2, chr_shift: if mapper == 22 { 1 } else { 0 }, prg: [0; 2], chr: [0; 8], swap: false, irq: VrcIrq::default(), latch: 0 }
    }

    fn reg(&self, addr: u16) -> u16 {
        let r0 = (addr & self.line0 != 0) as u16;
        let r1 = (addr & self.line1 != 0) as u16;
        (addr & 0xF000) | r1 << 1 | r0
    }
}

impl Mapper for Vrc24 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        let last = self.b.prg_last(0x2000);
        let bank = match addr {
            0x6000..=0x6FFF if self.b.prg_ram.is_empty() && self.vrc2 => {
                // Upper bits float to the address high byte an absolute read leaves on the bus.
                return Some(((addr >> 8) as u8 & 0xFE) | self.latch);
            }
            0x6000..=0x7FFF => return self.b.wram_read(addr),
            0x8000..=0x9FFF => {
                if self.swap {
                    last - 1
                } else {
                    self.prg[0] as usize
                }
            }
            0xA000..=0xBFFF => self.prg[1] as usize,
            0xC000..=0xDFFF => {
                if self.swap {
                    self.prg[0] as usize
                } else {
                    last - 1
                }
            }
            0xE000..=0xFFFF => last,
            _ => return None,
        };
        Some(self.b.prg_bank(0x2000, bank, addr))
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        if (0x6000..0x8000).contains(&addr) {
            if self.b.prg_ram.is_empty() && self.vrc2 && addr < 0x7000 {
                self.latch = v & 1;
            } else {
                self.b.wram_write(addr, v);
            }
            return;
        }
        let r = self.reg(addr);
        match r {
            0x8000..=0x8003 => self.prg[0] = v & 0x1F,
            0x9000..=0x9001 => {
                self.b.mirroring = if self.vrc2 {
                    if v & 1 != 0 {
                        Mirroring::Horizontal
                    } else {
                        Mirroring::Vertical
                    }
                } else {
                    match v & 3 {
                        0 => Mirroring::Vertical,
                        1 => Mirroring::Horizontal,
                        2 => Mirroring::SingleLow,
                        _ => Mirroring::SingleHigh,
                    }
                };
            }
            0x9002..=0x9003 if !self.vrc2 => self.swap = v & 2 != 0,
            0xA000..=0xA003 => self.prg[1] = v & 0x1F,
            0xB000..=0xEFFF => {
                let n = (((r - 0xB000) >> 12) * 2 + ((r >> 1) & 1)) as usize;
                if r & 1 == 0 {
                    self.chr[n] = (self.chr[n] & 0x1F0) | (v as u16 & 0x0F);
                } else {
                    self.chr[n] = (self.chr[n] & 0x0F) | ((v as u16 & 0x1F) << 4);
                }
            }
            0xF000 if !self.vrc2 => self.irq.latch = (self.irq.latch & 0xF0) | (v & 0x0F),
            0xF001 if !self.vrc2 => self.irq.latch = (self.irq.latch & 0x0F) | (v << 4),
            0xF002 if !self.vrc2 => self.irq.write_control(v),
            0xF003 if !self.vrc2 => self.irq.ack(),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if !self.vrc2 {
            self.irq.clock();
        }
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            let bank = (self.chr[(addr >> 10) as usize] >> self.chr_shift) as usize;
            self.b.chr_bank(0x400, bank, addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let bank = (self.chr[(addr >> 10) as usize] >> self.chr_shift) as usize;
            self.b.chr_bank_write(0x400, bank, addr, v)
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
        let mut v = vec![self.prg[0], self.prg[1], self.swap as u8];
        for c in &self.chr {
            v.extend_from_slice(&c.to_le_bytes());
        }
        v.extend_from_slice(&self.irq.save());
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 3 + 16 + 7 {
            self.prg = [d[0], d[1]];
            self.swap = d[2] != 0;
            for i in 0..8 {
                self.chr[i] = u16::from_le_bytes([d[3 + i * 2], d[4 + i * 2]]);
            }
            self.irq.load(&d[19..26]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn vrc(mapper: u8) -> Vrc24 {
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, mapper << 4, mapper & 0xF0, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        Vrc24::new(Board::new(Cartridge::parse(&img).unwrap()), mapper as u16)
    }

    #[test]
    fn vrc4_25_chr_nibbles_and_prg_swap() {
        let mut m = vrc(25);
        let mut ciram = [0u8; 0x800];
        // Mapper 25 (VRC4b/d): register bit0 on A1|A3, bit1 on A0|A2. Bank 1 = $B000 + bit1.
        m.cpu_write(0xB001, 0x05); // bank 1 low nibble
        m.cpu_write(0xB003, 0x02); // bank 1 high bits -> $25
        assert_eq!(m.ppu_read(0x0400, &mut ciram), 0x25);
        m.cpu_write(0x8000, 4);
        assert_eq!(m.cpu_read(0x8000), Some(4));
        m.cpu_write(0x9004, 2); // $9002 (via A2) = swap mode
        assert_eq!(m.cpu_read(0x8000), Some(30));
        assert_eq!(m.cpu_read(0xC000), Some(4));
    }

    #[test]
    fn vrc2a_chr_ignores_low_bit() {
        let mut m = vrc(22);
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0xB000, 0x07);
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 3);
    }
}
