//! Mapper 69, Sunsoft FME-7 / 5A / 5B, nesdev wiki "Sunsoft FME-7" and "Sunsoft 5B audio".
//!
//! Commands ($8000) and parameters ($A000):
//! - 0-7: 1 KiB CHR banks.
//! - 8: the $6000 window, ROM or RAM (bit 6), with RAM enable on bit 7.
//! - 9-B: 8 KiB PRG banks at $8000/$A000/$C000; the last bank is fixed at $E000.
//! - C: mirroring.
//! - D-F: a 16-bit IRQ down-counter clocked every CPU cycle.
//!
//! The 5B adds a YM2149-style PSG at $C000 (register select) / $E000 (data): three square tones,
//! a 5-bit noise LFSR, and a hardware envelope, with logarithmic volume (3 dB per step).

use super::{Board, Mapper};
use crate::cart::Mirroring;

#[derive(Default, Clone)]
struct Psg {
    regs: [u8; 16],
    tone_timer: [u16; 3],
    tone_out: [bool; 3],
    noise_timer: u8,
    lfsr: u32,
    env_timer: u16,
    env_step: u8,
    env_hold: bool,
    divider: u8,
}

impl Psg {
    fn write(&mut self, reg: u8, v: u8) {
        let r = (reg & 0x0F) as usize;
        self.regs[r] = v;
        if r == 13 {
            self.env_step = 0;
            self.env_hold = false;
            self.env_timer = 0;
        }
    }

    fn tone_period(&self, ch: usize) -> u16 {
        (self.regs[ch * 2] as u16 | (self.regs[ch * 2 + 1] as u16 & 0x0F) << 8).max(1)
    }

    /// One CPU cycle. The PSG divides the CPU clock by 16 for tones and noise (with an extra /2 on
    /// the 5B's tone toggles, folded into the toggle) and by 16 for the envelope.
    fn clock(&mut self) {
        self.divider = self.divider.wrapping_add(1);
        if self.divider & 15 != 0 {
            return;
        }
        for ch in 0..3 {
            self.tone_timer[ch] += 1;
            if self.tone_timer[ch] >= self.tone_period(ch) {
                self.tone_timer[ch] = 0;
                self.tone_out[ch] = !self.tone_out[ch];
            }
        }
        self.noise_timer += 1;
        if self.noise_timer >= (self.regs[6] & 0x1F).max(1) {
            self.noise_timer = 0;
            if self.lfsr == 0 {
                self.lfsr = 1;
            }
            let bit = (self.lfsr ^ (self.lfsr >> 3)) & 1;
            self.lfsr = (self.lfsr >> 1) | (bit << 16);
        }
        let env_period = (self.regs[11] as u16 | (self.regs[12] as u16) << 8).max(1);
        self.env_timer += 1;
        if self.env_timer >= env_period {
            self.env_timer = 0;
            if !self.env_hold {
                self.env_step += 1;
                if self.env_step >= 32 {
                    let shape = self.regs[13];
                    let cont = shape & 8 != 0;
                    let hold = shape & 1 != 0;
                    if !cont || hold {
                        self.env_hold = true;
                        self.env_step = 31;
                    } else {
                        self.env_step = 0;
                    }
                }
            }
        }
    }

    /// The envelope's current 5-bit level.
    fn env_level(&self) -> u8 {
        let shape = self.regs[13];
        let attack = shape & 4 != 0;
        let cont = shape & 8 != 0;
        let alt = shape & 2 != 0;
        let step = self.env_step & 31;
        let mut up = attack;
        if self.env_hold {
            // Final level: continuing shapes hold at the attack's end level unless alternating.
            if !cont {
                return 0;
            }
            if alt {
                up = !up;
            }
            return if up { 31 } else { 0 };
        }
        if up {
            step
        } else {
            31 - step
        }
    }

    fn output(&self) -> f32 {
        let mixer = self.regs[7];
        let noise = self.lfsr & 1 != 0;
        let mut sum = 0.0;
        for ch in 0..3 {
            let tone_on = mixer & (1 << ch) == 0;
            let noise_on = mixer & (8 << ch) == 0;
            let gate = (!tone_on || self.tone_out[ch]) && (!noise_on || noise);
            if !gate {
                continue;
            }
            let vreg = self.regs[8 + ch];
            let level = if vreg & 0x10 != 0 { self.env_level() } else { (vreg & 0x0F) * 2 + 1 };
            sum += db_level(level);
        }
        sum
    }
}

/// 5-bit level (1.5 dB steps) to amplitude, scaled so a full-volume tone is about as loud as an
/// APU pulse at volume 15.
fn db_level(level: u8) -> f32 {
    if level <= 1 {
        return 0.0;
    }
    0.15 * 10f32.powf((level as f32 - 31.0) * 1.5 / 20.0)
}

pub struct Fme7 {
    b: Board,
    cmd: u8,
    chr: [u8; 8],
    prg: [u8; 4],
    irq_ctrl: u8,
    counter: u16,
    irq: bool,
    psg_reg: u8,
    psg: Psg,
}

impl Fme7 {
    pub fn new(mut b: Board) -> Self {
        if b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x2000];
        }
        Fme7 { b, cmd: 0, chr: [0; 8], prg: [0; 4], irq_ctrl: 0, counter: 0, irq: false, psg_reg: 0, psg: Psg::default() }
    }
}

impl Mapper for Fme7 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => {
                let r = self.prg[0];
                if r & 0x40 != 0 {
                    if r & 0x80 != 0 {
                        self.b.wram_read(addr)
                    } else {
                        None
                    }
                } else {
                    Some(self.b.prg_bank(0x2000, (r & 0x3F) as usize, addr))
                }
            }
            0x8000..=0xDFFF => Some(self.b.prg_bank(0x2000, (self.prg[((addr - 0x8000) >> 13) as usize + 1] & 0x3F) as usize, addr)),
            0xE000..=0xFFFF => Some(self.b.prg_bank(0x2000, self.b.prg_last(0x2000), addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x6000..=0x7FFF => {
                if self.prg[0] & 0xC0 == 0xC0 {
                    self.b.wram_write(addr, v);
                }
            }
            0x8000..=0x9FFF => self.cmd = v & 0x0F,
            0xA000..=0xBFFF => match self.cmd {
                0..=7 => self.chr[self.cmd as usize] = v,
                8..=0xB => self.prg[(self.cmd - 8) as usize] = v,
                0xC => {
                    self.b.mirroring = match v & 3 {
                        0 => Mirroring::Vertical,
                        1 => Mirroring::Horizontal,
                        2 => Mirroring::SingleLow,
                        _ => Mirroring::SingleHigh,
                    }
                }
                0xD => {
                    self.irq_ctrl = v;
                    self.irq = false;
                }
                0xE => self.counter = (self.counter & 0xFF00) | v as u16,
                _ => self.counter = (self.counter & 0x00FF) | (v as u16) << 8,
            },
            0xC000..=0xDFFF => self.psg_reg = v,
            0xE000..=0xFFFF => self.psg.write(self.psg_reg, v),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if self.irq_ctrl & 0x80 != 0 {
            let (n, wrapped) = self.counter.overflowing_sub(1);
            self.counter = n;
            if wrapped && self.irq_ctrl & 1 != 0 {
                self.irq = true;
            }
        }
        self.psg.clock();
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn audio(&self) -> f32 {
        self.psg.output()
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            self.b.chr_bank(0x400, self.chr[(addr >> 10) as usize] as usize, addr)
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            let bank = self.chr[(addr >> 10) as usize] as usize;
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
        let mut v = vec![self.cmd, self.irq_ctrl, self.irq as u8, self.psg_reg];
        v.extend_from_slice(&self.chr);
        v.extend_from_slice(&self.prg);
        v.extend_from_slice(&self.counter.to_le_bytes());
        v.extend_from_slice(&self.psg.regs);
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 4 + 8 + 4 + 2 + 16 {
            self.cmd = d[0];
            self.irq_ctrl = d[1];
            self.irq = d[2] != 0;
            self.psg_reg = d[3];
            self.chr.copy_from_slice(&d[4..12]);
            self.prg.copy_from_slice(&d[12..16]);
            self.counter = u16::from_le_bytes([d[16], d[17]]);
            self.psg.regs.copy_from_slice(&d[18..34]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn fme7() -> Fme7 {
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, 0x50, 0x40, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        Fme7::new(Board::new(Cartridge::parse(&img).unwrap()))
    }

    #[test]
    fn banking_and_ram_window() {
        let mut m = fme7();
        m.cpu_write(0x8000, 0x09);
        m.cpu_write(0xA000, 5);
        m.cpu_write(0x8000, 0x08);
        m.cpu_write(0xA000, 7); // ROM bank 7 at $6000
        assert_eq!((m.cpu_read(0x8000), m.cpu_read(0x6000), m.cpu_read(0xE000)), (Some(5), Some(7), Some(31)));
        m.cpu_write(0xA000, 0xC0); // RAM, enabled
        m.cpu_write(0x6000, 0x99);
        assert_eq!(m.cpu_read(0x6000), Some(0x99));
    }

    #[test]
    fn irq_counter_wraps() {
        let mut m = fme7();
        m.cpu_write(0x8000, 0x0E);
        m.cpu_write(0xA000, 2);
        m.cpu_write(0x8000, 0x0F);
        m.cpu_write(0xA000, 0);
        m.cpu_write(0x8000, 0x0D);
        m.cpu_write(0xA000, 0x81);
        for _ in 0..2 {
            m.cpu_clock();
        }
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq(), "IRQ when the counter wraps past 0");
        m.cpu_write(0xA000, 0x81);
        assert!(!m.irq(), "writing D acknowledges");
    }

    #[test]
    fn psg_tone_makes_sound() {
        let mut m = fme7();
        for (r, v) in [(0u8, 0x40u8), (1, 0), (7, 0b0011_1110), (8, 0x0F)] {
            m.cpu_write(0xC000, r);
            m.cpu_write(0xE000, v);
        }
        let mut levels = std::collections::BTreeSet::new();
        for _ in 0..20_000 {
            m.cpu_clock();
            levels.insert((m.audio() * 1000.0) as i32);
        }
        assert!(levels.len() >= 2 && *levels.iter().max().unwrap() > 100, "{levels:?}");
    }
}
