//! Mappers 24 (VRC6a) and 26 (VRC6b, A0/A1 swapped), nesdev wiki "VRC6" and "VRC6 audio".
//!
//! PRG: 16 KiB at $8000, 8 KiB at $C000, the last 8 KiB fixed at $E000, and 8 KiB PRG-RAM enabled
//! by $B003 bit 7. CHR: eight 1 KiB registers arranged by the $B003 banking mode. Mirroring comes
//! from $B003 bits 2-3. IRQ: the shared VRC counter. Audio: two 16-step pulses (duty 0-7, or
//! constant in digitized mode) and a sawtooth accumulator, with $9003 halting or speeding up all
//! three timers.

use super::vrc_irq::VrcIrq;
use super::{Board, Mapper};
use crate::cart::Mirroring;

#[derive(Default, Clone)]
struct Pulse {
    vol: u8,
    duty: u8,
    digital: bool,
    period: u16,
    enabled: bool,
    timer: u16,
    step: u8,
}

impl Pulse {
    fn clock(&mut self, shift: u8) {
        if !self.enabled {
            return;
        }
        if self.timer == 0 {
            self.timer = self.period >> shift;
            self.step = (self.step + 1) & 15;
        } else {
            self.timer -= 1;
        }
    }
    fn output(&self) -> u8 {
        if self.enabled && (self.digital || self.step <= self.duty) {
            self.vol
        } else {
            0
        }
    }
}

#[derive(Default, Clone)]
struct Saw {
    rate: u8,
    period: u16,
    enabled: bool,
    timer: u16,
    acc: u8,
    step: u8,
}

impl Saw {
    fn clock(&mut self, shift: u8) {
        if !self.enabled {
            return;
        }
        if self.timer == 0 {
            self.timer = self.period >> shift;
            // The accumulator adds on every other step; after the 14th step it resets.
            self.step += 1;
            if self.step == 14 {
                self.step = 0;
                self.acc = 0;
            } else if self.step & 1 == 0 {
                self.acc = self.acc.wrapping_add(self.rate);
            }
        } else {
            self.timer -= 1;
        }
    }
    fn output(&self) -> u8 {
        self.acc >> 3
    }
}

pub struct Vrc6 {
    b: Board,
    swap: bool,
    prg16: u8,
    prg8: u8,
    chr: [u8; 8],
    ctrl: u8,
    irq: VrcIrq,
    pulse: [Pulse; 2],
    saw: Saw,
    halt: bool,
    shift: u8,
}

/// Mixer scale: a VRC6 pulse at volume 15 is about as loud as an APU pulse at 15.
const LEVEL: f32 = 0.1494 / 15.0;

impl Vrc6 {
    pub fn new(mut b: Board, swap: bool) -> Self {
        if b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x2000];
        }
        Vrc6 { b, swap, prg16: 0, prg8: 0, chr: [0; 8], ctrl: 0, irq: VrcIrq::default(), pulse: [Pulse::default(), Pulse::default()], saw: Saw::default(), halt: false, shift: 0 }
    }

    fn chr_bank(&self, addr: u16) -> usize {
        let k = (addr as usize >> 10) & 7;
        match self.ctrl & 3 {
            0 => self.chr[k] as usize,
            1 => (self.chr[k >> 1] as usize) << 1 | (k & 1),
            _ => {
                if k < 4 {
                    self.chr[k] as usize
                } else {
                    (self.chr[4 + ((k - 4) >> 1)] as usize) << 1 | (k & 1)
                }
            }
        }
    }

    fn apply_mirroring(&mut self) {
        self.b.mirroring = match (self.ctrl >> 2) & 3 {
            0 => Mirroring::Vertical,
            1 => Mirroring::Horizontal,
            2 => Mirroring::SingleLow,
            _ => Mirroring::SingleHigh,
        };
    }
}

impl Mapper for Vrc6 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF if self.ctrl & 0x80 != 0 => self.b.wram_read(addr),
            0x8000..=0xBFFF => Some(self.b.prg_bank(0x4000, self.prg16 as usize & 0x0F, addr)),
            0xC000..=0xDFFF => Some(self.b.prg_bank(0x2000, self.prg8 as usize & 0x1F, addr)),
            0xE000..=0xFFFF => Some(self.b.prg_bank(0x2000, self.b.prg_last(0x2000), addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        if (0x6000..0x8000).contains(&addr) {
            if self.ctrl & 0x80 != 0 {
                self.b.wram_write(addr, v);
            }
            return;
        }
        let a = if self.swap { (addr & 0xF000) | ((addr & 1) << 1) | ((addr >> 1) & 1) } else { addr & 0xF003 };
        match a {
            0x8000..=0x8003 => self.prg16 = v,
            0x9000 | 0xA000 => {
                let p = &mut self.pulse[((a >> 12) - 9) as usize];
                p.vol = v & 0x0F;
                p.duty = (v >> 4) & 7;
                p.digital = v & 0x80 != 0;
            }
            0x9001 | 0xA001 => {
                let p = &mut self.pulse[((a >> 12) - 9) as usize];
                p.period = (p.period & 0xF00) | v as u16;
            }
            0x9002 | 0xA002 => {
                let p = &mut self.pulse[((a >> 12) - 9) as usize];
                p.period = (p.period & 0xFF) | ((v as u16 & 0x0F) << 8);
                p.enabled = v & 0x80 != 0;
                if !p.enabled {
                    p.step = 0;
                }
            }
            0x9003 => {
                self.halt = v & 1 != 0;
                self.shift = if v & 4 != 0 { 8 } else if v & 2 != 0 { 4 } else { 0 };
            }
            0xB000 => self.saw.rate = v & 0x3F,
            0xB001 => self.saw.period = (self.saw.period & 0xF00) | v as u16,
            0xB002 => {
                self.saw.period = (self.saw.period & 0xFF) | ((v as u16 & 0x0F) << 8);
                self.saw.enabled = v & 0x80 != 0;
                if !self.saw.enabled {
                    self.saw.acc = 0;
                    self.saw.step = 0;
                }
            }
            0xB003 => {
                self.ctrl = v;
                self.apply_mirroring();
            }
            0xC000..=0xC003 => self.prg8 = v,
            0xD000..=0xD003 => self.chr[(a & 3) as usize] = v,
            0xE000..=0xE003 => self.chr[4 + (a & 3) as usize] = v,
            0xF000 => self.irq.latch = v,
            0xF001 => self.irq.write_control(v),
            0xF002 => self.irq.ack(),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.irq.clock();
        if !self.halt {
            let s = self.shift;
            self.pulse[0].clock(s);
            self.pulse[1].clock(s);
            self.saw.clock(s);
        }
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn audio(&self) -> f32 {
        (self.pulse[0].output() + self.pulse[1].output() + self.saw.output()) as f32 * LEVEL
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            self.b.chr_bank(0x400, self.chr_bank(addr), addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let bank = self.chr_bank(addr);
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
        let mut v = vec![self.prg16, self.prg8, self.ctrl, self.halt as u8, self.shift];
        v.extend_from_slice(&self.chr);
        v.extend_from_slice(&self.irq.save());
        for p in &self.pulse {
            v.extend_from_slice(&[p.vol, p.duty, p.digital as u8, p.enabled as u8, p.step]);
            v.extend_from_slice(&p.period.to_le_bytes());
            v.extend_from_slice(&p.timer.to_le_bytes());
        }
        let s = &self.saw;
        v.extend_from_slice(&[s.rate, s.enabled as u8, s.acc, s.step]);
        v.extend_from_slice(&s.period.to_le_bytes());
        v.extend_from_slice(&s.timer.to_le_bytes());
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() < 5 + 8 + 7 + 18 + 8 {
            return;
        }
        self.prg16 = d[0];
        self.prg8 = d[1];
        self.ctrl = d[2];
        self.halt = d[3] != 0;
        self.shift = d[4];
        self.chr.copy_from_slice(&d[5..13]);
        self.irq.load(&d[13..20]);
        let mut o = 20;
        for p in &mut self.pulse {
            p.vol = d[o];
            p.duty = d[o + 1];
            p.digital = d[o + 2] != 0;
            p.enabled = d[o + 3] != 0;
            p.step = d[o + 4];
            p.period = u16::from_le_bytes([d[o + 5], d[o + 6]]);
            p.timer = u16::from_le_bytes([d[o + 7], d[o + 8]]);
            o += 9;
        }
        let s = &mut self.saw;
        s.rate = d[o];
        s.enabled = d[o + 1] != 0;
        s.acc = d[o + 2];
        s.step = d[o + 3];
        s.period = u16::from_le_bytes([d[o + 4], d[o + 5]]);
        s.timer = u16::from_le_bytes([d[o + 6], d[o + 7]]);
        self.apply_mirroring();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn vrc6(mapper: u8) -> Vrc6 {
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, mapper << 4, mapper & 0xF0, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        Vrc6::new(Board::new(Cartridge::parse(&img).unwrap()), mapper == 26)
    }

    #[test]
    fn banking_and_swapped_lines() {
        let mut m = vrc6(24);
        m.cpu_write(0x8000, 3);
        m.cpu_write(0xC000, 9);
        assert_eq!((m.cpu_read(0x8000), m.cpu_read(0xA000), m.cpu_read(0xC000), m.cpu_read(0xE000)), (Some(6), Some(7), Some(9), Some(31)));
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0xD001, 40);
        assert_eq!(m.ppu_read(0x0400, &mut ciram), 40);
        // VRC6b: $D002 means register 1 (A0/A1 swapped).
        let mut b = vrc6(26);
        b.cpu_write(0xD002, 41);
        assert_eq!(b.ppu_read(0x0400, &mut ciram), 41);
    }

    #[test]
    fn saw_ramps_and_resets() {
        let mut m = vrc6(24);
        m.cpu_write(0xB000, 0x08);
        m.cpu_write(0xB001, 0);
        m.cpu_write(0xB002, 0x80);
        let mut seen = Vec::new();
        for _ in 0..14 {
            m.cpu_clock();
            seen.push(m.saw.output());
        }
        assert_eq!(seen.iter().copied().max(), Some(6), "six adds of 8, >> 3: {seen:?}");
        assert_eq!(*seen.last().unwrap(), 0, "reset after 14 steps");
    }
}
