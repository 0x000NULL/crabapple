//! Mapper 85, Konami VRC7 (Lagrange Point, Tiny Toon Adventures 2), nesdev wiki "VRC7" and
//! "VRC7 audio".
//!
//! Banking: three 8 KiB PRG banks plus the last fixed, and eight 1 KiB CHR banks. The second
//! register of each pair sits on A4 (VRC7a, submapper 2) or A3 (VRC7b, submapper 1); iNES 1.0
//! decodes both. $E000 sets mirroring, PRG-RAM enable and audio silence. IRQ: the shared VRC
//! counter.
//!
//! Audio: a YM2413 (OPLL) derivative with 6 two-operator FM channels, 15 fixed patches plus one
//! custom patch (the patch table is the hardware dump from the wiki). The channels update at 49716
//! Hz (every 36 CPU cycles). **This is an approximate model, not bit-exact:** operators are
//! floating-point sines (half-sine when rectified). Envelopes are exponential in dB with
//! rate-derived step sizes, plus AM (3.7 Hz, 4.8 dB) and vibrato (6.4 Hz) LFOs, key-level
//! scaling and modulator feedback. The wiki does not document the chip's internal log/exp and
//! rate tables.

use super::vrc_irq::VrcIrq;
use super::{Board, Mapper};
use crate::cart::Mirroring;

/// Fixed patches 1-15 (patch 0 is the custom one), from the nesdev wiki's hardware dump.
const PATCHES: [[u8; 8]; 15] = [
    [0x03, 0x21, 0x05, 0x06, 0xE8, 0x81, 0x42, 0x27],
    [0x13, 0x41, 0x14, 0x0D, 0xD8, 0xF6, 0x23, 0x12],
    [0x11, 0x11, 0x08, 0x08, 0xFA, 0xB2, 0x20, 0x12],
    [0x31, 0x61, 0x0C, 0x07, 0xA8, 0x64, 0x61, 0x27],
    [0x32, 0x21, 0x1E, 0x06, 0xE1, 0x76, 0x01, 0x28],
    [0x02, 0x01, 0x06, 0x00, 0xA3, 0xE2, 0xF4, 0xF4],
    [0x21, 0x61, 0x1D, 0x07, 0x82, 0x81, 0x11, 0x07],
    [0x23, 0x21, 0x22, 0x17, 0xA2, 0x72, 0x01, 0x17],
    [0x35, 0x11, 0x25, 0x00, 0x40, 0x73, 0x72, 0x01],
    [0xB5, 0x01, 0x0F, 0x0F, 0xA8, 0xA5, 0x51, 0x02],
    [0x17, 0xC1, 0x24, 0x07, 0xF8, 0xF8, 0x22, 0x12],
    [0x71, 0x23, 0x11, 0x06, 0x65, 0x74, 0x18, 0x16],
    [0x01, 0x02, 0xD3, 0x05, 0xC9, 0x95, 0x03, 0x02],
    [0x61, 0x63, 0x0C, 0x00, 0x94, 0xC0, 0x33, 0xF6],
    [0x21, 0x72, 0x0D, 0x00, 0xC1, 0xD5, 0x56, 0x06],
];

/// Frequency multipliers x2 (so 1/2 is 1).
const MULT2: [f32; 16] = [1.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 20.0, 24.0, 24.0, 30.0, 30.0];
const RATE_HZ: f32 = 49716.0;
const MAX_ATT: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    #[default]
    Off,
}

#[derive(Clone, Default)]
struct Op {
    phase: f32,
    att: f32,
    stage: Stage,
}

impl Op {
    fn key_on(&mut self) {
        self.phase = 0.0;
        self.stage = Stage::Attack;
    }

    /// dB per sample for a 4-bit rate (plus key-rate offset).
    fn step(rate: u8, ksr: u8) -> f32 {
        if rate == 0 {
            return 0.0;
        }
        let r = (rate as f32 * 4.0 + ksr as f32).min(63.0);
        // Rate 63 decays 48 dB in ~1 ms; each 4 rate steps halve the time.
        48.0 / (0.0011 * RATE_HZ) / 2f32.powf((60.0 - r) / 4.0)
    }

    fn envelope(&mut self, attack: u8, decay: u8, sustain_lvl: u8, release: u8, sustained: bool, ksr: u8) {
        match self.stage {
            Stage::Attack => {
                if attack == 15 {
                    self.att = 0.0;
                } else {
                    // Exponential approach: faster near silence.
                    self.att -= Op::step(attack, ksr) * (1.0 + self.att / 6.0);
                }
                if self.att <= 0.0 {
                    self.att = 0.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let target = sustain_lvl as f32 * 3.0;
                self.att += Op::step(decay, ksr);
                if self.att >= target {
                    self.att = target;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => {
                if !sustained {
                    self.att += Op::step(release, ksr);
                }
            }
            Stage::Release => self.att += Op::step(release, ksr),
            Stage::Off => self.att = MAX_ATT,
        }
        if self.att >= MAX_ATT {
            self.att = MAX_ATT;
            if self.stage != Stage::Attack {
                self.stage = Stage::Off;
            }
        }
    }
}

#[derive(Clone, Default)]
struct Channel {
    fnum: u16,
    block: u8,
    key: bool,
    sustain: bool,
    inst: u8,
    vol: u8,
    ops: [Op; 2],
    fb: [f32; 2],
    out: f32,
}

#[derive(Clone)]
struct Opll {
    custom: [u8; 8],
    regs: [u8; 0x40],
    ch: [Channel; 6],
    lfo_t: f32,
}

impl Opll {
    fn new() -> Self {
        Opll { custom: [0; 8], regs: [0; 0x40], ch: Default::default(), lfo_t: 0.0 }
    }

    fn patch(&self, inst: u8) -> [u8; 8] {
        if inst == 0 {
            self.custom
        } else {
            PATCHES[inst as usize - 1]
        }
    }

    fn write(&mut self, reg: u8, v: u8) {
        let r = reg as usize & 0x3F;
        self.regs[r] = v;
        match r {
            0x00..=0x07 => self.custom[r] = v,
            0x10..=0x15 => self.ch[r - 0x10].fnum = (self.ch[r - 0x10].fnum & 0x100) | v as u16,
            0x20..=0x25 => {
                let c = &mut self.ch[r - 0x20];
                c.fnum = (c.fnum & 0xFF) | ((v as u16 & 1) << 8);
                c.block = (v >> 1) & 7;
                c.sustain = v & 0x20 != 0;
                let key = v & 0x10 != 0;
                if key && !c.key {
                    c.ops[0].key_on();
                    c.ops[1].key_on();
                } else if !key && c.key {
                    for o in &mut c.ops {
                        if o.stage != Stage::Off {
                            o.stage = Stage::Release;
                        }
                    }
                }
                c.key = key;
            }
            0x30..=0x35 => {
                let c = &mut self.ch[r - 0x30];
                c.inst = v >> 4;
                c.vol = v & 0x0F;
            }
            _ => {}
        }
    }

    /// One 49716 Hz sample for all channels; returns the summed output.
    fn sample(&mut self) -> f32 {
        use std::f32::consts::TAU;
        self.lfo_t += 1.0 / RATE_HZ;
        let am_db = 2.4 * (1.0 - (TAU * 3.7 * self.lfo_t).cos()); // 0..4.8 dB
        let vib = 1.0 + 0.004 * (TAU * 6.4 * self.lfo_t).sin();
        let mut total = 0.0;
        for i in 0..6 {
            let p = self.patch(self.ch[i].inst);
            let c = &mut self.ch[i];
            let base = c.fnum as f32 * (1u32 << c.block) as f32 / (1u32 << 19) as f32; // cycles/sample at mult 1
            let ksr_base = (c.block << 1) | ((c.fnum >> 8) as u8 & 1);
            let mut level = [0.0f32; 2];
            for o in 0..2 {
                let m = p[o];
                let ksr = if m & 0x10 != 0 { ksr_base } else { ksr_base >> 2 };
                let ad = p[4 + o];
                let sr = p[6 + o];
                let sustained = m & 0x20 != 0 || c.sustain;
                c.ops[o].envelope(ad >> 4, ad & 0x0F, sr >> 4, if !c.key && c.sustain { 5 } else { sr & 0x0F }, sustained && c.key, ksr);
                let vibrato = if m & 0x40 != 0 { vib } else { 1.0 };
                c.ops[o].phase = (c.ops[o].phase + base * MULT2[(m & 0x0F) as usize] / 2.0 * vibrato).fract();
                // Key-level scaling: attenuation per octave by the K bits (0, 1.5, 3, 6 dB).
                let kls = [0.0, 1.5, 3.0, 6.0][(if o == 0 { p[2] } else { p[3] } >> 6) as usize];
                let ksl_db = kls * (c.block as f32 + c.fnum as f32 / 512.0 - 2.0).max(0.0);
                let tl_db = if o == 0 { (p[2] & 0x3F) as f32 * 0.75 } else { c.vol as f32 * 3.0 };
                let am = if m & 0x80 != 0 { am_db } else { 0.0 };
                let att = (c.ops[o].att + ksl_db + tl_db + am).min(96.0);
                level[o] = 10f32.powf(-att / 20.0);
            }
            let wave = |phase: f32, rect: bool| {
                let s = (phase * TAU).sin();
                if rect && s < 0.0 {
                    0.0
                } else {
                    s
                }
            };
            let fb = p[3] & 7;
            let fb_mod = if fb == 0 { 0.0 } else { (c.fb[0] + c.fb[1]) * 0.5 * std::f32::consts::PI / 16.0 * (1 << (fb - 1)) as f32 / TAU };
            let m_out = wave(c.ops[0].phase + fb_mod, p[3] & 0x08 != 0) * level[0];
            c.fb = [c.fb[1], m_out];
            let c_out = wave(c.ops[1].phase + m_out * 2.0, p[3] & 0x10 != 0) * level[1];
            c.out = c_out;
            total += c_out;
        }
        total
    }
}

pub struct Vrc7 {
    b: Board,
    a_line: u16,
    prg: [u8; 3],
    chr: [u8; 8],
    ctrl: u8,
    irq: VrcIrq,
    audio_reg: u8,
    opll: Opll,
    divider: u8,
    level: f32,
}

impl Vrc7 {
    pub fn new(mut b: Board) -> Self {
        let sub = b.header.as_ref().map_or(0, |h| if h.format == crate::cart::Format::Nes2 { h.submapper } else { 0 });
        let a_line = match sub {
            1 => 0x08,
            2 => 0x10,
            _ => 0x18,
        };
        if b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x2000];
        }
        Vrc7 { b, a_line, prg: [0; 3], chr: [0; 8], ctrl: 0, irq: VrcIrq::default(), audio_reg: 0, opll: Opll::new(), divider: 0, level: 0.0 }
    }
}

impl Mapper for Vrc7 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF if self.ctrl & 0x80 != 0 => self.b.wram_read(addr),
            0x8000..=0xDFFF => Some(self.b.prg_bank(0x2000, (self.prg[((addr - 0x8000) >> 13) as usize] & 0x3F) as usize, addr)),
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
        let hi = addr & self.a_line != 0;
        match (addr & 0xF000, hi) {
            (0x8000, false) => self.prg[0] = v,
            (0x8000, true) => self.prg[1] = v,
            (0x9000, false) => self.prg[2] = v,
            (0x9000, true) => {
                // $9010 selects the audio register, $9030 writes it (A5 distinguishes them).
                if addr & 0x20 != 0 {
                    self.opll.write(self.audio_reg, v);
                } else {
                    self.audio_reg = v;
                }
            }
            (0xA000..=0xD000, _) => {
                let n = (((addr & 0xF000) - 0xA000) >> 11) as usize + hi as usize;
                self.chr[n] = v;
            }
            (0xE000, false) => {
                self.ctrl = v;
                self.b.mirroring = match v & 3 {
                    0 => Mirroring::Vertical,
                    1 => Mirroring::Horizontal,
                    2 => Mirroring::SingleLow,
                    _ => Mirroring::SingleHigh,
                };
                if v & 0x40 != 0 {
                    self.opll = Opll::new();
                }
            }
            (0xE000, true) => self.irq.latch = v,
            (0xF000, false) => self.irq.write_control(v),
            (0xF000, true) => self.irq.ack(),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.irq.clock();
        self.divider += 1;
        if self.divider >= 36 {
            self.divider = 0;
            self.level = if self.ctrl & 0x40 != 0 { 0.0 } else { self.opll.sample() };
        }
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn audio(&self) -> f32 {
        // Six full-scale channels together are a little louder than both APU pulses at maximum.
        self.level * 0.07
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
        // The FM operators' analogue state is not saved; register contents are, and notes that
        // were sounding restart on their next key-on.
        let mut v = vec![self.ctrl, self.audio_reg];
        v.extend_from_slice(&self.prg);
        v.extend_from_slice(&self.chr);
        v.extend_from_slice(&self.irq.save());
        v.extend_from_slice(&self.opll.regs);
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 2 + 3 + 8 + 7 + 0x40 {
            self.ctrl = d[0];
            self.audio_reg = d[1];
            self.prg.copy_from_slice(&d[2..5]);
            self.chr.copy_from_slice(&d[5..13]);
            self.irq.load(&d[13..20]);
            self.opll = Opll::new();
            for r in 0..0x40u8 {
                self.opll.write(r, d[20 + r as usize]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn vrc7() -> Vrc7 {
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, 0x50, 0x50, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        Vrc7::new(Board::new(Cartridge::parse(&img).unwrap()))
    }

    #[test]
    fn banking_both_a_lines() {
        let mut m = vrc7();
        m.cpu_write(0x8000, 3);
        m.cpu_write(0x8010, 4); // VRC7a line
        m.cpu_write(0x9000, 5);
        assert_eq!((m.cpu_read(0x8000), m.cpu_read(0xA000), m.cpu_read(0xC000), m.cpu_read(0xE000)), (Some(3), Some(4), Some(5), Some(31)));
        m.cpu_write(0x8008, 6); // VRC7b line
        assert_eq!(m.cpu_read(0xA000), Some(6));
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0xB010, 33);
        assert_eq!(m.ppu_read(0x0C00, &mut ciram), 33);
    }

    #[test]
    fn fm_note_sounds_and_releases() {
        let mut m = vrc7();
        let w = |m: &mut Vrc7, r: u8, v: u8| {
            m.cpu_write(0x9010, r);
            m.cpu_write(0x9030, v);
        };
        w(&mut m, 0x30, 0x30); // channel 0: patch 3, full volume
        w(&mut m, 0x10, 0xAC);
        w(&mut m, 0x20, 0x18); // key on, octave 4
        let mut peak = 0.0f32;
        for _ in 0..36 * 4000 {
            m.cpu_clock();
            peak = peak.max(m.audio().abs());
        }
        assert!(peak > 0.01, "note audible: {peak}");
        w(&mut m, 0x20, 0x08); // key off
        for _ in 0..36 * 49716 {
            m.cpu_clock();
        }
        assert!(m.audio().abs() < peak * 0.05, "released");
    }
}
