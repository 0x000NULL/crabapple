//! Mapper 5, MMC5 (ExROM), nesdev wiki "MMC5".
//!
//! The MMC5 has no direct view of the PPU's position, so it reconstructs it from the bus:
//! - **Scanlines.** Three consecutive reads of the same nametable address (the two dummy fetches
//!   at dots 337/339 plus the first fetch of the next line) start a new scanline. The first
//!   detection after a pause starts a frame ("in frame"). PPU silence for 3+ CPU cycles, or a
//!   CPU read of the NMI vector, ends it.
//! - **Fetch phase.** It counts reads from that point. Reads 128-159 of a line are the sprite
//!   pattern fetches (8 sprites x 4), which is how 8x16 mode picks CHR set A for sprites and set B
//!   for the background. In 8x8 mode the most recently written set serves everything.
//! - It snoops $2000/$2001 writes for the sprite size and rendering enable.
//!
//! Implemented:
//! - PRG modes 0-3 with ROM/RAM selection
//! - CHR modes 0-3 with $5130 high bits
//! - ExRAM modes 0-3, including extended attributes (mode 1)
//! - per-nametable mapping with fill mode
//! - the scanline IRQ, in-frame flag and multiplier
//! - the expansion audio: two pulses and raw PCM
//!
//! Not implemented: vertical split mode ($5200-$5202; only Uchuu Keibitai SDF uses it) and PCM
//! read mode.

use super::Board;
use super::Mapper;
use crate::apu::channels::{Envelope, LENGTH_TABLE};
use crate::cart::Mirroring;

const DUTY: [u8; 4] = [0b0000_0010, 0b0000_0110, 0b0001_1110, 0b1111_1001];

#[derive(Default)]
struct Pulse {
    env: Envelope,
    halt: bool,
    length: u8,
    duty: u8,
    step: u8,
    period: u16,
    timer: u16,
    enabled: bool,
}

impl Pulse {
    fn write(&mut self, reg: u16, v: u8) {
        match reg & 3 {
            0 => {
                self.duty = v >> 6;
                self.halt = v & 0x20 != 0;
                self.env.write(v);
            }
            2 => self.period = (self.period & 0x700) | v as u16,
            3 => {
                self.period = (self.period & 0xFF) | ((v as u16 & 7) << 8);
                if self.enabled {
                    self.length = LENGTH_TABLE[(v >> 3) as usize];
                }
                self.step = 0;
                self.env.start = true;
            }
            _ => {}
        }
    }
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.step = (self.step + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }
    fn clock_frame(&mut self) {
        self.env.clock();
        if self.length > 0 && !self.halt {
            self.length -= 1;
        }
    }
    fn output(&self) -> u8 {
        // No sweep and no low-period mute on the MMC5's pulses.
        if self.length == 0 || DUTY[self.duty as usize] >> (7 - self.step) & 1 == 0 {
            0
        } else {
            self.env.output()
        }
    }
}

pub struct Mmc5 {
    b: Board,
    exram: [u8; 0x400],
    prg_mode: u8,
    chr_mode: u8,
    ram_protect: [u8; 2],
    exram_mode: u8,
    nt_map: u8,
    fill_tile: u8,
    fill_attr: u8,
    prg_regs: [u8; 5],
    chr_a: [u16; 8],
    chr_b: [u16; 4],
    chr_hi: u8,
    last_set_b: bool,
    irq_compare: u8,
    irq_enable: bool,
    irq_pending: bool,
    in_frame: bool,
    scanline: u8,
    mul: [u8; 2],
    // PPU snooping.
    sprites_8x16: bool,
    rendering: bool,
    last_addr: u16,
    same_count: u8,
    fetch: u16,
    idle_cycles: u8,
    ext_attr: u8,
    // Audio.
    pulse: [Pulse; 2],
    pcm: u8,
    audio_divider: u32,
    odd: bool,
}

impl Mmc5 {
    pub fn new(mut b: Board) -> Self {
        if b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x10000];
        }
        Mmc5 {
            b,
            exram: [0; 0x400],
            prg_mode: 3,
            chr_mode: 0,
            ram_protect: [0; 2],
            exram_mode: 0,
            nt_map: 0,
            fill_tile: 0,
            fill_attr: 0,
            prg_regs: [0, 0, 0, 0, 0xFF],
            chr_a: [0; 8],
            chr_b: [0; 4],
            chr_hi: 0,
            last_set_b: false,
            irq_compare: 0,
            irq_enable: false,
            irq_pending: false,
            in_frame: false,
            scanline: 0,
            mul: [0xFF; 2],
            sprites_8x16: false,
            rendering: false,
            last_addr: 0,
            same_count: 0,
            fetch: 0,
            idle_cycles: 0,
            ext_attr: 0,
            pulse: [Pulse::default(), Pulse::default()],
            pcm: 0,
            audio_divider: 0,
            odd: false,
        }
    }

    /// PRG mapping: (8 KiB bank number, is RAM) for a CPU address in $6000-$FFFF.
    fn prg_map(&self, addr: u16) -> (usize, bool) {
        if addr < 0x8000 {
            return ((self.prg_regs[0] & 0x07) as usize, true);
        }
        let slot = ((addr - 0x8000) >> 13) as usize; // 0..4
        let (reg, size) = match self.prg_mode & 3 {
            0 => (4, 4),
            1 => {
                if slot < 2 {
                    (2, 2)
                } else {
                    (4, 2)
                }
            }
            2 => match slot {
                0 | 1 => (2, 2),
                2 => (3, 1),
                _ => (4, 1),
            },
            _ => (slot + 1, 1),
        };
        let v = self.prg_regs[reg];
        let ram = reg != 4 && v & 0x80 == 0;
        let base = (v & 0x7F) as usize & !(size - 1);
        (base + (slot & (size - 1)), ram)
    }

    fn prg_read(&self, addr: u16) -> u8 {
        let (bank, ram) = self.prg_map(addr);
        if ram {
            let len = self.b.prg_ram.len();
            self.b.prg_ram[(bank * 0x2000 + (addr as usize & 0x1FFF)) % len]
        } else {
            self.b.prg_bank(0x2000, bank, addr)
        }
    }

    fn ram_writable(&self) -> bool {
        self.ram_protect == [2, 1]
    }

    /// CHR byte for a pattern fetch, choosing set A or B.
    fn chr_read(&self, addr: u16, use_b: bool) -> u8 {
        let a = addr as usize;
        let (bank, size) = if use_b {
            let r = &self.chr_b;
            match self.chr_mode & 3 {
                0 => (r[3] as usize, 0x2000),
                1 => (r[3] as usize, 0x1000),
                2 => (r[1 + ((a >> 11) & 1) * 2] as usize, 0x800),
                _ => (r[(a >> 10) & 3] as usize, 0x400),
            }
        } else {
            let r = &self.chr_a;
            match self.chr_mode & 3 {
                0 => (r[7] as usize, 0x2000),
                1 => (r[3 + ((a >> 12) & 1) * 4] as usize, 0x1000),
                2 => (r[1 + ((a >> 11) & 3) * 2] as usize, 0x800),
                _ => (r[(a >> 10) & 7] as usize, 0x400),
            }
        };
        self.b.chr_bank(size, bank, addr)
    }

    fn nt_source(&self, addr: u16) -> u8 {
        (self.nt_map >> (((addr >> 10) & 3) * 2)) & 3
    }

    fn nt_read(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        let off = (addr & 0x3FF) as usize;
        let is_attr = off >= 0x3C0;
        match self.nt_source(addr) {
            0 => ciram[off],
            1 => ciram[0x400 + off],
            2 => {
                if self.exram_mode < 2 {
                    self.exram[off]
                } else {
                    0
                }
            }
            _ => {
                if is_attr {
                    self.fill_attr * 0x55
                } else {
                    self.fill_tile
                }
            }
        }
    }

    /// Track the scanline detector and fetch counter for one PPU read.
    fn snoop(&mut self, addr: u16) {
        self.idle_cycles = 0;
        if (0x2000..0x3000).contains(&addr) && addr == self.last_addr {
            self.same_count += 1;
            if self.same_count == 2 {
                // This read is the third of the same nametable address: a new scanline begins.
                if self.in_frame {
                    self.scanline = self.scanline.wrapping_add(1);
                    if self.scanline == self.irq_compare && self.irq_compare != 0 {
                        self.irq_pending = true;
                    }
                } else {
                    self.in_frame = true;
                    self.scanline = 0;
                }
                self.fetch = 0;
            }
        } else {
            self.same_count = 0;
        }
        self.last_addr = addr;
    }

    fn sprite_phase(&self) -> bool {
        (128..160).contains(&self.fetch)
    }
}

impl Mapper for Mmc5 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        match addr {
            0x5204 => {
                let v = (self.irq_pending as u8) << 7 | (self.in_frame as u8) << 6;
                self.irq_pending = false;
                Some(v)
            }
            0xFFFA | 0xFFFB => {
                self.in_frame = false;
                self.irq_pending = false;
                Some(self.prg_read(addr))
            }
            _ => self.cpu_peek(addr),
        }
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x5015 => Some((self.pulse[0].length > 0) as u8 | ((self.pulse[1].length > 0) as u8) << 1),
            0x5204 => Some((self.irq_pending as u8) << 7 | (self.in_frame as u8) << 6),
            0x5205 => Some((self.mul[0] as u16 * self.mul[1] as u16) as u8),
            0x5206 => Some(((self.mul[0] as u16 * self.mul[1] as u16) >> 8) as u8),
            0x5C00..=0x5FFF if self.exram_mode >= 2 => Some(self.exram[(addr & 0x3FF) as usize]),
            0x6000..=0xFFFF => Some(self.prg_read(addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x5000..=0x5003 => self.pulse[0].write(addr, v),
            0x5004..=0x5007 => self.pulse[1].write(addr, v),
            0x5011 => {
                if v != 0 {
                    self.pcm = v;
                }
            }
            0x5015 => {
                for (i, p) in self.pulse.iter_mut().enumerate() {
                    p.enabled = v & (1 << i) != 0;
                    if !p.enabled {
                        p.length = 0;
                    }
                }
            }
            0x5100 => self.prg_mode = v & 3,
            0x5101 => self.chr_mode = v & 3,
            0x5102 => self.ram_protect[0] = v & 3,
            0x5103 => self.ram_protect[1] = v & 3,
            0x5104 => self.exram_mode = v & 3,
            0x5105 => {
                self.nt_map = v;
                if self.b.mirroring != Mirroring::FourScreen {
                    // Kept for debuggers; the real routing is nt_source().
                    self.b.mirroring = match v {
                        0x44 => Mirroring::Vertical,
                        0x50 => Mirroring::Horizontal,
                        0x00 => Mirroring::SingleLow,
                        0x55 => Mirroring::SingleHigh,
                        _ => self.b.mirroring,
                    };
                }
            }
            0x5106 => self.fill_tile = v,
            0x5107 => self.fill_attr = v & 3,
            0x5113..=0x5117 => self.prg_regs[(addr - 0x5113) as usize] = v,
            0x5120..=0x5127 => {
                self.chr_a[(addr - 0x5120) as usize] = v as u16 | (self.chr_hi as u16) << 8;
                self.last_set_b = false;
            }
            0x5128..=0x512B => {
                self.chr_b[(addr - 0x5128) as usize] = v as u16 | (self.chr_hi as u16) << 8;
                self.last_set_b = true;
            }
            0x5130 => self.chr_hi = v & 3,
            0x5203 => self.irq_compare = v,
            0x5204 => self.irq_enable = v & 0x80 != 0,
            0x5205 => self.mul[0] = v,
            0x5206 => self.mul[1] = v,
            0x5C00..=0x5FFF => {
                let i = (addr & 0x3FF) as usize;
                match self.exram_mode {
                    0 | 1 => self.exram[i] = if self.in_frame { v } else { 0 },
                    2 => self.exram[i] = v,
                    _ => {}
                }
            }
            0x6000..=0xFFFF => {
                let (bank, ram) = self.prg_map(addr);
                if ram && self.ram_writable() {
                    let len = self.b.prg_ram.len();
                    let i = (bank * 0x2000 + (addr as usize & 0x1FFF)) % len;
                    if self.b.prg_ram[i] != v {
                        self.b.prg_ram[i] = v;
                        if self.b.battery {
                            self.b.dirty = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fn ppu_reg_write(&mut self, reg: u16, v: u8) {
        match reg {
            0 => self.sprites_8x16 = v & 0x20 != 0,
            1 => {
                self.rendering = v & 0x18 != 0;
                if !self.rendering {
                    self.in_frame = false;
                }
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        // The PPU fetches every other dot while rendering; three silent CPU cycles mean it stopped.
        if self.idle_cycles < 3 {
            self.idle_cycles += 1;
            if self.idle_cycles == 3 {
                self.in_frame = false;
            }
        }
        self.odd = !self.odd;
        if self.odd {
            for p in &mut self.pulse {
                p.clock_timer();
            }
        }
        // Envelope and length run from a fixed ~240 Hz divider, not the APU frame counter.
        self.audio_divider += 1;
        if self.audio_divider >= 7457 {
            self.audio_divider = 0;
            for p in &mut self.pulse {
                p.clock_frame();
            }
        }
    }
    fn irq(&self) -> bool {
        self.irq_pending && self.irq_enable
    }
    fn audio(&self) -> f32 {
        let p = (self.pulse[0].output() + self.pulse[1].output()) as f32;
        let pulses = if p == 0.0 { 0.0 } else { 95.88 / (8128.0 / p + 100.0) };
        pulses + self.pcm as f32 * (0.42 / 255.0)
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.snoop(addr);
        let idx = self.fetch;
        self.fetch = self.fetch.saturating_add(1);
        if addr >= 0x2000 {
            let off = addr & 0x3FF;
            if self.exram_mode == 1 && off < 0x3C0 && !self.sprite_phase() {
                // Extended attributes: this tile's ExRAM byte supplies its palette and CHR bank.
                self.ext_attr = self.exram[off as usize];
            }
            if self.exram_mode == 1 && off >= 0x3C0 && !self.sprite_phase() && idx % 4 == 1 {
                return (self.ext_attr >> 6) * 0x55;
            }
            return self.nt_read(addr, ciram);
        }
        if self.exram_mode == 1 && !self.sprite_phase() && self.in_frame {
            let bank = (self.ext_attr & 0x3F) as usize | (self.chr_hi as usize) << 6;
            return self.b.chr_bank(0x1000, bank, addr);
        }
        let use_b = if self.sprites_8x16 && self.rendering && self.in_frame { !self.sprite_phase() } else { self.last_set_b };
        self.chr_read(addr, use_b)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr >= 0x2000 {
            self.nt_read(addr, ciram)
        } else {
            self.chr_read(addr, self.last_set_b)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr >= 0x2000 {
            let off = (addr & 0x3FF) as usize;
            match self.nt_source(addr) {
                0 => ciram[off] = v,
                1 => ciram[0x400 + off] = v,
                2 => {
                    if self.exram_mode < 2 {
                        self.exram[off] = v
                    }
                }
                _ => {}
            }
        } else if self.b.chr_is_ram() {
            self.b.chr_bank_write(0x2000, 0, addr, v);
        }
    }
    fn board(&self) -> &Board {
        &self.b
    }
    fn board_mut(&mut self) -> &mut Board {
        &mut self.b
    }
    fn save_regs(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(0x440);
        v.extend_from_slice(&self.exram);
        v.extend_from_slice(&[
            self.prg_mode,
            self.chr_mode,
            self.ram_protect[0],
            self.ram_protect[1],
            self.exram_mode,
            self.nt_map,
            self.fill_tile,
            self.fill_attr,
        ]);
        v.extend_from_slice(&self.prg_regs);
        for c in self.chr_a.iter().chain(self.chr_b.iter()) {
            v.extend_from_slice(&c.to_le_bytes());
        }
        v.extend_from_slice(&[
            self.chr_hi,
            self.last_set_b as u8,
            self.irq_compare,
            self.irq_enable as u8,
            self.irq_pending as u8,
            self.in_frame as u8,
            self.scanline,
            self.mul[0],
            self.mul[1],
            self.sprites_8x16 as u8,
            self.rendering as u8,
            self.pcm,
        ]);
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() < 0x400 + 8 + 5 + 24 + 12 {
            return;
        }
        self.exram.copy_from_slice(&d[..0x400]);
        let r = &d[0x400..];
        self.prg_mode = r[0];
        self.chr_mode = r[1];
        self.ram_protect = [r[2], r[3]];
        self.exram_mode = r[4];
        self.nt_map = r[5];
        self.fill_tile = r[6];
        self.fill_attr = r[7];
        self.prg_regs.copy_from_slice(&r[8..13]);
        for i in 0..12 {
            let c = u16::from_le_bytes([r[13 + i * 2], r[14 + i * 2]]);
            if i < 8 {
                self.chr_a[i] = c
            } else {
                self.chr_b[i - 8] = c
            }
        }
        let t = &r[37..];
        self.chr_hi = t[0];
        self.last_set_b = t[1] != 0;
        self.irq_compare = t[2];
        self.irq_enable = t[3] != 0;
        self.irq_pending = t[4] != 0;
        self.in_frame = t[5] != 0;
        self.scanline = t[6];
        self.mul = [t[7], t[8]];
        self.sprites_8x16 = t[9] != 0;
        self.rendering = t[10] != 0;
        self.pcm = t[11];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn mmc5() -> Mmc5 {
        // 256 KiB PRG (each 8 KiB bank filled with its number), 256 KiB CHR (each 1 KiB bank numbered).
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, 0x52, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        Mmc5::new(Board::new(Cartridge::parse(&img).unwrap()))
    }

    #[test]
    fn prg_modes() {
        let mut m = mmc5();
        assert_eq!(m.cpu_read(0xE000), Some(31), "power-on: last bank at $E000");
        m.cpu_write(0x5100, 3);
        m.cpu_write(0x5114, 0x85);
        m.cpu_write(0x5115, 0x86);
        m.cpu_write(0x5116, 0x87);
        assert_eq!((m.cpu_read(0x8000), m.cpu_read(0xA000), m.cpu_read(0xC000)), (Some(5), Some(6), Some(7)));
        m.cpu_write(0x5100, 1);
        m.cpu_write(0x5115, 0x8B);
        assert_eq!((m.cpu_read(0x8000), m.cpu_read(0xA000), m.cpu_read(0xC000)), (Some(10), Some(11), Some(30)));
        // RAM in the $8000 window, write-protected until $5102=2/$5103=1.
        m.cpu_write(0x5100, 3);
        m.cpu_write(0x5114, 0x01);
        m.cpu_write(0x8000, 0x77);
        assert_eq!(m.cpu_read(0x8000), Some(0));
        m.cpu_write(0x5102, 2);
        m.cpu_write(0x5103, 1);
        m.cpu_write(0x8000, 0x77);
        assert_eq!(m.cpu_read(0x8000), Some(0x77));
        m.cpu_write(0x5113, 0x01);
        assert_eq!(m.cpu_read(0x6000), Some(0x77), "same RAM bank seen at $6000");
    }

    #[test]
    fn multiplier_and_chr_modes() {
        let mut m = mmc5();
        m.cpu_write(0x5205, 200);
        m.cpu_write(0x5206, 100);
        assert_eq!(m.cpu_read(0x5205), Some((20000u16 & 0xFF) as u8));
        assert_eq!(m.cpu_read(0x5206), Some((20000u16 >> 8) as u8));
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0x5101, 3);
        m.cpu_write(0x5123, 9);
        assert_eq!(m.ppu_read(0x0C00, &mut ciram), 9);
        m.cpu_write(0x5130, 1);
        m.cpu_write(0x5120, 2); // bank $102 wraps in 256 KiB of 1 KiB banks -> 2
        assert_eq!(m.ppu_read(0x0000, &mut ciram), 2);
    }

    #[test]
    fn scanline_irq_from_repeated_nametable_reads() {
        let mut m = mmc5();
        let mut ciram = [0u8; 0x800];
        m.cpu_write(0x5203, 2);
        m.cpu_write(0x5204, 0x80);
        let line = |m: &mut Mmc5, ciram: &mut [u8; 0x800]| {
            for _ in 0..3 {
                m.ppu_read(0x2005, ciram);
            }
            for i in 0..20u16 {
                m.ppu_read(0x0010 + i, ciram);
            }
        };
        line(&mut m, &mut ciram); // starts the frame (scanline 0)
        assert!(m.in_frame);
        line(&mut m, &mut ciram); // 1
        assert!(!m.irq());
        line(&mut m, &mut ciram); // 2 -> IRQ
        assert!(m.irq());
        assert_eq!(m.cpu_read(0x5204).unwrap() & 0xC0, 0xC0);
        assert!(!m.irq(), "reading $5204 acknowledges");
        for _ in 0..3 {
            m.cpu_clock();
        }
        assert!(!m.in_frame, "PPU silence ends the frame");
    }
}
