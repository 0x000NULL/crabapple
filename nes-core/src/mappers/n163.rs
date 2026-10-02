//! Mapper 19, Namco 163 (and 129), nesdev wiki "Namco 163" and "Namco 163 audio".
//!
//! PRG: three 8 KiB banks ($E000/$E800/$F000) plus the last fixed, and 8 KiB PRG-RAM. CHR: eight
//! 1 KiB banks plus four nametable banks. Bank values $E0-$FF select CIRAM (page = bit 0) for the
//! nametable slots, and for the pattern halves unless $E800 bit 6/7 disables that. IRQ: a 15-bit
//! up-counter at $5000/$5800 that raises IRQ on reaching $7FFF.
//!
//! Audio: 128 bytes of internal RAM (port $4800, address $F800 with auto-increment). The top 64
//! bytes hold up to eight wavetable channels of 4-bit samples. One channel is processed every 15
//! CPU cycles, round-robin over the enabled ones (time-multiplexed on hardware; mixed here as
//! their average, which is what the multiplexing averages to).

use super::{Board, Mapper};

pub struct N163 {
    b: Board,
    chr: [u8; 8],
    nt: [u8; 4],
    prg: [u8; 3],
    no_ciram_lo: bool,
    no_ciram_hi: bool,
    irq_counter: u16,
    irq: bool,
    ram: [u8; 128],
    addr: u8,
    sound_off: bool,
    slot_timer: u8,
    current: u8,
    out: [i16; 8],
}

impl N163 {
    pub fn new(mut b: Board) -> Self {
        if b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x2000];
        }
        N163 {
            b,
            chr: [0; 8],
            nt: [0; 4],
            prg: [0; 3],
            no_ciram_lo: false,
            no_ciram_hi: false,
            irq_counter: 0,
            irq: false,
            ram: [0; 128],
            addr: 0,
            sound_off: false,
            slot_timer: 0,
            current: 7,
            out: [0; 8],
        }
    }

    fn channels(&self) -> u8 {
        ((self.ram[0x7F] >> 4) & 7) + 1
    }

    /// Advance one channel's phase and recompute its output.
    fn step_channel(&mut self, ch: u8) {
        let base = 0x40 + ch as usize * 8;
        let r = &self.ram;
        let freq = r[base] as u32 | (r[base + 2] as u32) << 8 | ((r[base + 4] & 3) as u32) << 16;
        let mut phase = r[base + 1] as u32 | (r[base + 3] as u32) << 8 | (r[base + 5] as u32) << 16;
        let len = (256 - (r[base + 4] & 0xFC) as u32) << 16;
        phase = (phase + freq) % len.max(1 << 16);
        let wave = r[base + 6] as u32;
        let vol = (r[base + 7] & 0x0F) as i16;
        let nib = (wave + (phase >> 16)) & 0xFF;
        let byte = self.ram[(nib >> 1) as usize];
        let sample = if nib & 1 != 0 { byte >> 4 } else { byte & 0x0F } as i16;
        self.out[ch as usize] = (sample - 8) * vol;
        self.ram[base + 1] = phase as u8;
        self.ram[base + 3] = (phase >> 8) as u8;
        self.ram[base + 5] = (phase >> 16) as u8;
    }

    fn pattern(&self, addr: u16) -> (bool, usize) {
        let v = self.chr[(addr >> 10) as usize];
        let no_ciram = if addr < 0x1000 { self.no_ciram_lo } else { self.no_ciram_hi };
        if v >= 0xE0 && !no_ciram {
            (true, (v & 1) as usize)
        } else {
            (false, v as usize)
        }
    }
}

impl Mapper for N163 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        match addr {
            0x4800..=0x4FFF => {
                let v = self.ram[(self.addr & 0x7F) as usize];
                if self.addr & 0x80 != 0 {
                    self.addr = 0x80 | (self.addr.wrapping_add(1) & 0x7F);
                }
                Some(v)
            }
            _ => self.cpu_peek(addr),
        }
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        let last = self.b.prg_last(0x2000);
        match addr {
            0x4800..=0x4FFF => Some(self.ram[(self.addr & 0x7F) as usize]),
            0x5000..=0x57FF => Some(self.irq_counter as u8),
            0x5800..=0x5FFF => Some((self.irq_counter >> 8) as u8),
            0x6000..=0x7FFF => self.b.wram_read(addr),
            0x8000..=0xDFFF => Some(self.b.prg_bank(0x2000, (self.prg[((addr - 0x8000) >> 13) as usize] & 0x3F) as usize, addr)),
            0xE000..=0xFFFF => Some(self.b.prg_bank(0x2000, last, addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x4800..=0x4FFF => {
                self.ram[(self.addr & 0x7F) as usize] = v;
                if self.addr & 0x80 != 0 {
                    self.addr = 0x80 | (self.addr.wrapping_add(1) & 0x7F);
                }
            }
            0x5000..=0x57FF => {
                self.irq_counter = (self.irq_counter & 0xFF00) | v as u16;
                self.irq = false;
            }
            0x5800..=0x5FFF => {
                self.irq_counter = (self.irq_counter & 0x00FF) | (v as u16) << 8;
                self.irq = false;
            }
            0x6000..=0x7FFF => self.b.wram_write(addr, v),
            0x8000..=0xBFFF => self.chr[((addr - 0x8000) >> 11) as usize] = v,
            0xC000..=0xDFFF => self.nt[((addr - 0xC000) >> 11) as usize] = v,
            0xE000..=0xE7FF => {
                self.prg[0] = v & 0x3F;
                self.sound_off = v & 0x40 != 0;
            }
            0xE800..=0xEFFF => {
                self.prg[1] = v & 0x3F;
                self.no_ciram_lo = v & 0x40 != 0;
                self.no_ciram_hi = v & 0x80 != 0;
            }
            0xF000..=0xF7FF => self.prg[2] = v & 0x3F,
            0xF800..=0xFFFF => self.addr = v,
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        // Bit 15 of the 16-bit register is the enable; the low 15 bits count up to $7FFF.
        if self.irq_counter & 0x8000 != 0 && self.irq_counter & 0x7FFF != 0x7FFF {
            self.irq_counter += 1;
            if self.irq_counter & 0x7FFF == 0x7FFF {
                self.irq = true;
            }
        }
        if self.sound_off {
            return;
        }
        self.slot_timer += 1;
        if self.slot_timer >= 15 {
            self.slot_timer = 0;
            let n = self.channels();
            let ch = self.current;
            self.step_channel(ch);
            self.current = if self.current <= 8 - n { 7 } else { self.current - 1 };
        }
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn audio(&self) -> f32 {
        if self.sound_off {
            return 0.0;
        }
        let n = self.channels() as usize;
        let sum: i16 = self.out[8 - n..].iter().sum();
        // A full-scale single channel (+-120) is about as loud as an APU pulse at volume 15.
        sum as f32 / n as f32 * (0.15 / 120.0)
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            match self.pattern(addr) {
                (true, page) => ciram[page * 0x400 + (addr as usize & 0x3FF)],
                (false, bank) => self.b.chr_bank(0x400, bank, addr),
            }
        } else {
            let v = self.nt[((addr >> 10) & 3) as usize];
            if v >= 0xE0 {
                ciram[(v as usize & 1) * 0x400 + (addr as usize & 0x3FF)]
            } else {
                self.b.chr_bank(0x400, v as usize, addr)
            }
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            match self.pattern(addr) {
                (true, page) => ciram[page * 0x400 + (addr as usize & 0x3FF)] = v,
                (false, bank) => self.b.chr_bank_write(0x400, bank, addr, v),
            }
        } else {
            let n = self.nt[((addr >> 10) & 3) as usize];
            if n >= 0xE0 {
                ciram[(n as usize & 1) * 0x400 + (addr as usize & 0x3FF)] = v;
            }
        }
    }
    fn board(&self) -> &Board {
        &self.b
    }
    fn board_mut(&mut self) -> &mut Board {
        &mut self.b
    }
    fn save_regs(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(160);
        v.extend_from_slice(&self.chr);
        v.extend_from_slice(&self.nt);
        v.extend_from_slice(&self.prg);
        v.extend_from_slice(&[self.no_ciram_lo as u8, self.no_ciram_hi as u8, self.irq as u8, self.addr, self.sound_off as u8, self.slot_timer, self.current]);
        v.extend_from_slice(&self.irq_counter.to_le_bytes());
        v.extend_from_slice(&self.ram);
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 8 + 4 + 3 + 7 + 2 + 128 {
            self.chr.copy_from_slice(&d[0..8]);
            self.nt.copy_from_slice(&d[8..12]);
            self.prg.copy_from_slice(&d[12..15]);
            self.no_ciram_lo = d[15] != 0;
            self.no_ciram_hi = d[16] != 0;
            self.irq = d[17] != 0;
            self.addr = d[18];
            self.sound_off = d[19] != 0;
            self.slot_timer = d[20];
            self.current = d[21];
            self.irq_counter = u16::from_le_bytes([d[22], d[23]]);
            self.ram.copy_from_slice(&d[24..152]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cart::Cartridge;

    fn n163() -> N163 {
        let mut img = vec![b'N', b'E', b'S', 0x1A, 16, 32, 0x30, 0x10, 0, 0, 0, 0, 0, 0, 0, 0];
        img.extend((0..16 * 0x4000).map(|i| (i / 0x2000) as u8));
        img.extend((0..32 * 0x2000).map(|i| (i / 0x400) as u8));
        N163::new(Board::new(Cartridge::parse(&img).unwrap()))
    }

    #[test]
    fn ram_port_autoincrement_and_irq() {
        let mut m = n163();
        m.cpu_write(0xF800, 0x80 | 0x10);
        m.cpu_write(0x4800, 0xAB);
        m.cpu_write(0x4800, 0xCD);
        m.cpu_write(0xF800, 0x80 | 0x10);
        assert_eq!((m.cpu_read(0x4800), m.cpu_read(0x4800)), (Some(0xAB), Some(0xCD)));
        m.cpu_write(0x5000, 0xFD);
        m.cpu_write(0x5800, 0xFF); // enabled, counter $7FFD
        m.cpu_clock();
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq());
    }

    #[test]
    fn nametable_ciram_selection_and_wave_output() {
        let mut m = n163();
        let mut ciram = [0u8; 0x800];
        ciram[0x400 + 5] = 0x77;
        m.cpu_write(0xC000, 0xE1);
        assert_eq!(m.ppu_read(0x2005, &mut ciram), 0x77);
        // One channel (channel 7): a square-ish wave in nibbles 0..16, full volume.
        for i in 0..8 {
            m.ram[i] = if i < 4 { 0xFF } else { 0x00 };
        }
        let base = 0x78;
        m.ram[base] = 0x00; // freq lo
        m.ram[base + 2] = 0x40; // freq mid -> fast
        m.ram[base + 4] = 256u16.wrapping_sub(16) as u8 & 0xFC; // length 16 nibbles
        m.ram[base + 6] = 0;
        m.ram[base + 7] = 0x0F;
        m.ram[0x7F] = 0x0F; // one channel, volume
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for _ in 0..20_000 {
            m.cpu_clock();
            lo = lo.min(m.audio());
            hi = hi.max(m.audio());
        }
        assert!(hi > 0.05 && lo < -0.05, "{lo} {hi}");
    }
}
