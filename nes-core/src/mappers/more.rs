//! The long tail of boards, one register file each, nesdev wiki page per mapper number:
//!
//! | mapper | board |
//! |---|---|
//! | 13 | CPROM: 16 KiB CHR-RAM, $1000 window switchable |
//! | 18 | Jaleco SS88006: nibble-written banks, 4/8/12/16-bit IRQ down-counter |
//! | 32 | Irem G-101 |
//! | 33 | Taito TC0190 |
//! | 48 | Taito TC0690 (TC0190 + MMC3-style scanline IRQ) |
//! | 65 | Irem H3001: 16-bit CPU-cycle IRQ |
//! | 67 | Sunsoft 3: 16-bit IRQ down-counter |
//! | 68 | Sunsoft 4: CHR-ROM nametables |
//! | 70, 152 | Bandai discrete (152 adds one-screen mirroring) |
//! | 72, 92 | Jaleco JF-17 / JF-19 (latched on a rising bit) |
//! | 75 | Konami VRC1 |
//! | 76, 88, 95, 154, 206 | Namco 108 variants (206 lives in mmc3.rs) |
//! | 77 | Irem (Napoleon Senki): 2 KiB CHR-ROM + 6 KiB CHR-RAM |
//! | 78 | Irem/Jaleco 74HC161 (Holy Diver: H/V; Cosmo Carrier: one-screen) |
//! | 80, 82 | Taito X1-005 / X1-017 |
//! | 89, 93 | Sunsoft 2 variants |
//! | 184 | Sunsoft 1 |
//! | 185 | CNROM with a CHR-enable check (copy protection) |
//! | 210 | Namco 175 / 340 |

use super::{Board, Mapper};
use crate::cart::Mirroring;

pub struct More {
    b: Board,
    id: u16,
    sub: u8,
    prg: [u8; 4],
    chr: [u16; 8],
    nt: [u8; 2],
    reg: [u8; 8],
    irq_counter: u16,
    irq_latch: u16,
    irq_enable: bool,
    irq_reload: bool,
    irq: bool,
    /// MMC3-style counter for 48 (TC0690) and the A12 filter state.
    a12: bool,
    a12_low_at: u64,
    cycle: u64,
}

fn mirror4(v: u8) -> Mirroring {
    match v & 3 {
        0 => Mirroring::Vertical,
        1 => Mirroring::Horizontal,
        2 => Mirroring::SingleLow,
        _ => Mirroring::SingleHigh,
    }
}

impl More {
    pub fn new(mut b: Board, id: u16) -> Self {
        let sub = b.header.as_ref().map_or(0, |h| if h.format == crate::cart::Format::Nes2 { h.submapper } else { 0 });
        if id == 13 && b.chr_ram.len() < 0x4000 {
            b.chr_ram = vec![0; 0x4000];
        }
        if id == 77 {
            b.chr_ram = vec![0; 0x2000];
        }
        if matches!(id, 80 | 82) && b.prg_ram.is_empty() {
            b.prg_ram = vec![0; if id == 82 { 0x1400 } else { 0x80 }];
        }
        let mut m = More {
            b,
            id,
            sub,
            prg: [0, 1, 0xFE, 0xFF],
            chr: [0, 1, 2, 3, 4, 5, 6, 7],
            nt: [0, 0],
            reg: [0; 8],
            irq_counter: 0,
            irq_latch: 0,
            irq_enable: false,
            irq_reload: false,
            irq: false,
            a12: false,
            a12_low_at: 0,
            cycle: 0,
        };
        if id == 185 {
            m.reg[0] = 0;
        }
        m
    }

    /// 8 KiB PRG bank for `addr` ($8000-$FFFF), as an index into 8 KiB banks.
    fn prg8(&self, addr: u16) -> usize {
        let last = self.b.prg_last(0x2000);
        let slot = ((addr - 0x8000) >> 13) as usize;
        match self.id {
            18 | 65 | 210 | 75 | 80 | 82 | 33 | 48 => match slot {
                3 => last,
                2 if matches!(self.id, 18 | 210 | 75 | 80 | 82) => self.prg[2] as usize,
                2 if self.id == 65 => self.prg[2] as usize,
                2 => last - 1,
                s => self.prg[s] as usize,
            },
            32 => {
                // Bit 1 of $9000 swaps $8000 and $C000.
                let swap = self.reg[0] & 2 != 0;
                match (slot, swap) {
                    (0, false) | (2, true) => self.prg[0] as usize,
                    (1, _) => self.prg[1] as usize,
                    (0, true) | (2, false) => last - 1,
                    _ => last,
                }
            }
            76 | 88 | 95 | 154 => match slot {
                0 => self.prg[0] as usize,
                1 => self.prg[1] as usize,
                2 => last - 1,
                _ => last,
            },
            // 16 KiB-banked boards: slot pairs.
            67 | 68 | 70 | 152 | 78 | 93 | 89 | 72 | 92 => {
                let b16 = if slot < 2 { self.prg[0] as usize } else { self.b.prg_last(0x4000) };
                let b16 = if self.id == 92 && slot < 2 { 0 } else { b16 };
                let b16 = if self.id == 92 && slot >= 2 { self.prg[0] as usize } else { b16 };
                b16 * 2 + (slot & 1)
            }
            // 32 KiB-banked.
            77 => self.prg[0] as usize * 4 + slot,
            // 13, 184, 185: fixed; a 16 KiB PRG mirrors into $C000 (NROM-128 style)
            _ => slot % (last + 1),
        }
    }

    /// CHR byte offset table: (bank, size) for a pattern address.
    fn chr_map(&self, addr: u16) -> (usize, usize) {
        let k = (addr >> 10) as usize & 7;
        match self.id {
            18 | 32 | 65 | 75 => {
                if self.id == 75 {
                    let half = (addr >> 12) as usize & 1;
                    return (self.chr[half] as usize, 0x1000);
                }
                (self.chr[k] as usize, 0x400)
            }
            33 | 48 => {
                if k < 4 {
                    (self.chr[k >> 1] as usize, 0x800)
                } else {
                    (self.chr[k - 2] as usize, 0x400)
                }
            }
            80 | 82 => {
                // Two 2 KiB banks and four 1 KiB banks; 82 can swap halves.
                let swap = self.id == 82 && self.reg[1] & 2 != 0;
                let kk = if swap { k ^ 4 } else { k };
                if kk < 4 {
                    (self.chr[kk >> 1] as usize >> if self.id == 82 { 1 } else { 0 }, 0x800)
                } else {
                    (self.chr[kk - 2] as usize, 0x400)
                }
            }
            67 | 68 => (self.chr[k >> 1] as usize, 0x800),
            76 => (self.chr[k >> 1] as usize, 0x800),
            88 | 95 | 154 => {
                // R0/R1: 2 KiB (low bit ignored) in the first 64 KiB; R2-R5: 1 KiB, which 88 and
                // 154 force into the second 64 KiB.
                if k < 4 {
                    ((self.chr[k >> 1] as usize & 0x3E) + (k & 1), 0x400)
                } else {
                    let force = if self.id == 95 { 0 } else { 0x40 };
                    (self.chr[k - 2] as usize | force, 0x400)
                }
            }
            184 => {
                let half = (addr >> 12) as usize & 1;
                (self.chr[half] as usize, 0x1000)
            }
            210 => (self.chr[k] as usize, 0x400),
            13 => {
                if addr < 0x1000 {
                    (0, 0x1000)
                } else {
                    (self.chr[0] as usize & 3, 0x1000)
                }
            }
            77 => (self.chr[0] as usize, 0x800),
            89 | 70 | 152 | 78 | 72 | 92 | 185 => (self.chr[0] as usize, 0x2000),
            _ => (0, 0x2000),
        }
    }

    fn chr_read(&self, addr: u16) -> u8 {
        if self.id == 185 && !self.chr_enabled() {
            return 0xFF;
        }
        if self.id == 77 && addr >= 0x0800 {
            return self.b.chr_ram[(addr as usize - 0x0800) % self.b.chr_ram.len()];
        }
        let (bank, size) = self.chr_map(addr);
        if self.id == 13 {
            return self.b.chr_ram[(bank * size + (addr as usize & (size - 1))) % self.b.chr_ram.len()];
        }
        self.b.chr_bank(size, bank, addr)
    }

    /// CNROM copy protection (185). NES 2.0 submappers 4-7 name the chip-select value (bits 0-1
    /// of the latch) that enables CHR-ROM; any other value disables it. Submapper 0 uses the
    /// wiki's fallback, which works with all known games: CHR reads fail for the first two
    /// reads after reset, then succeed.
    fn chr_enabled(&self) -> bool {
        match self.sub {
            4..=7 => self.reg[0] & 3 == self.sub - 4,
            _ => self.reg[2] >= 2,
        }
    }

    fn mmc3_clock(&mut self) {
        if self.irq_counter == 0 || self.irq_reload {
            self.irq_counter = self.irq_latch;
            self.irq_reload = false;
        } else {
            self.irq_counter -= 1;
        }
        if self.irq_counter == 0 && self.irq_enable {
            self.irq = true;
        }
    }

    fn watch_a12(&mut self, addr: u16) {
        if self.id != 48 {
            return;
        }
        let high = addr & 0x1000 != 0;
        if high && !self.a12 && self.cycle.wrapping_sub(self.a12_low_at) >= 4 {
            self.mmc3_clock();
        } else if !high && self.a12 {
            self.a12_low_at = self.cycle;
        }
        self.a12 = high;
    }

    fn write_reg(&mut self, addr: u16, v: u8) {
        match self.id {
            13 => self.chr[0] = v as u16,
            18 => {
                let a = addr & 0xF003;
                let set_nib = |x: &mut u16, hi: bool, v: u8| {
                    *x = if hi { (*x & 0x0F) | ((v as u16 & 0x0F) << 4) } else { (*x & 0xF0) | (v as u16 & 0x0F) };
                };
                match a {
                    0x8000..=0x8003 | 0x9000..=0x9001 => {
                        let n = (((a & 0xF000) - 0x8000) >> 11) as usize + ((a & 2) >> 1) as usize;
                        let mut x = self.prg[n] as u16;
                        set_nib(&mut x, a & 1 != 0, v);
                        self.prg[n] = x as u8;
                    }
                    0xA000..=0xD003 => {
                        let n = (((a & 0xF000) - 0xA000) >> 11) as usize + ((a & 2) >> 1) as usize;
                        set_nib(&mut self.chr[n], a & 1 != 0, v);
                    }
                    0xE000..=0xE003 => {
                        let sh = (a & 3) * 4;
                        self.irq_latch = (self.irq_latch & !(0xF << sh)) | ((v as u16 & 0xF) << sh);
                    }
                    0xF000 => {
                        self.irq_counter = self.irq_latch;
                        self.irq = false;
                    }
                    0xF001 => {
                        self.irq_enable = v & 1 != 0;
                        self.reg[0] = v; // size bits 1-3
                        self.irq = false;
                    }
                    0xF002 => self.b.mirroring = [Mirroring::Horizontal, Mirroring::Vertical, Mirroring::SingleLow, Mirroring::SingleHigh][(v & 3) as usize],
                    _ => {}
                }
            }
            32 => match addr & 0xF007 {
                0x8000..=0x8007 => self.prg[0] = v & 0x1F,
                0x9000..=0x9007 => {
                    self.reg[0] = v;
                    if self.sub != 1 {
                        self.b.mirroring = if v & 1 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical };
                    }
                }
                0xA000..=0xA007 => self.prg[1] = v & 0x1F,
                a @ 0xB000..=0xB007 => self.chr[(a & 7) as usize] = v as u16,
                _ => {}
            },
            33 | 48 => match addr & 0xE003 {
                0x8000 => {
                    self.prg[0] = v & 0x3F;
                    if self.id == 33 {
                        self.b.mirroring = if v & 0x40 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical };
                    }
                }
                0x8001 => self.prg[1] = v & 0x3F,
                0x8002 => self.chr[0] = v as u16,
                0x8003 => self.chr[1] = v as u16,
                a @ 0xA000..=0xA003 => self.chr[2 + (a & 3) as usize] = v as u16,
                0xC000 => self.irq_latch = (v ^ 0xFF) as u16,
                0xC001 => {
                    self.irq_reload = true;
                    self.irq_counter = 0;
                }
                0xC002 => self.irq_enable = true,
                0xC003 => {
                    self.irq_enable = false;
                    self.irq = false;
                }
                0xE000 if self.id == 48 => self.b.mirroring = if v & 0x40 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical },
                _ => {}
            },
            65 => match addr {
                0x8000 => self.prg[0] = v,
                0x9001 => self.b.mirroring = if v & 0x80 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical },
                0x9003 => {
                    self.irq_enable = v & 0x80 != 0;
                    self.irq = false;
                }
                0x9004 => {
                    self.irq_counter = self.irq_latch;
                    self.irq = false;
                }
                0x9005 => self.irq_latch = (self.irq_latch & 0x00FF) | (v as u16) << 8,
                0x9006 => self.irq_latch = (self.irq_latch & 0xFF00) | v as u16,
                0xA000 => self.prg[1] = v,
                0xB000..=0xB007 => self.chr[(addr & 7) as usize] = v as u16,
                0xC000 => self.prg[2] = v,
                _ => {}
            },
            67 => match addr & 0xF800 {
                0x8800 => self.chr[0] = v as u16,
                0x9800 => self.chr[1] = v as u16,
                0xA800 => self.chr[2] = v as u16,
                0xB800 => self.chr[3] = v as u16,
                0xC800 => {
                    // Two writes: high byte then low byte.
                    if self.reg[1] == 0 {
                        self.irq_counter = (self.irq_counter & 0x00FF) | (v as u16) << 8;
                    } else {
                        self.irq_counter = (self.irq_counter & 0xFF00) | v as u16;
                    }
                    self.reg[1] ^= 1;
                }
                0xD800 => {
                    self.irq_enable = v & 0x10 != 0;
                    self.reg[1] = 0;
                    self.irq = false;
                }
                0xE800 => self.b.mirroring = mirror4(v),
                0xF800 => self.prg[0] = v & 0x0F,
                _ => {}
            },
            68 => match addr & 0xF000 {
                0x8000 => self.chr[0] = v as u16,
                0x9000 => self.chr[1] = v as u16,
                0xA000 => self.chr[2] = v as u16,
                0xB000 => self.chr[3] = v as u16,
                0xC000 => self.nt[0] = v | 0x80,
                0xD000 => self.nt[1] = v | 0x80,
                0xE000 => {
                    self.reg[0] = v;
                    self.b.mirroring = mirror4(v);
                }
                _ => self.prg[0] = v & 0x0F,
            },
            70 | 152 => {
                self.prg[0] = (v >> 4) & if self.id == 152 { 7 } else { 0xF };
                self.chr[0] = (v & 0x0F) as u16;
                if self.id == 152 {
                    self.b.mirroring = if v & 0x80 != 0 { Mirroring::SingleHigh } else { Mirroring::SingleLow };
                }
            }
            72 | 92 => {
                // Banks latch on a rising edge of bit 7 (PRG) / bit 6 (CHR).
                if v & 0x80 != 0 && self.reg[0] & 0x80 == 0 {
                    self.prg[0] = v & 0x0F;
                }
                if v & 0x40 != 0 && self.reg[0] & 0x40 == 0 {
                    self.chr[0] = (v & 0x0F) as u16;
                }
                self.reg[0] = v;
            }
            75 => match addr & 0xF000 {
                0x8000 => self.prg[0] = v & 0x0F,
                0x9000 => {
                    self.b.mirroring = if v & 1 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical };
                    self.reg[0] = v;
                    self.chr[0] = (self.chr[0] & 0x0F) | ((v as u16 & 2) << 3);
                    self.chr[1] = (self.chr[1] & 0x0F) | ((v as u16 & 4) << 2);
                }
                0xA000 => self.prg[1] = v & 0x0F,
                0xC000 => self.prg[2] = v & 0x0F,
                0xE000 => self.chr[0] = (self.chr[0] & 0x10) | (v as u16 & 0x0F),
                0xF000 => self.chr[1] = (self.chr[1] & 0x10) | (v as u16 & 0x0F),
                _ => {}
            },
            76 | 88 | 95 | 154 => {
                // 154: the one-screen latch takes bit 6 of every write to $8000-$FFFF, not
                // just the 108's bank-select register
                if self.id == 154 {
                    self.b.mirroring = if v & 0x40 != 0 { Mirroring::SingleHigh } else { Mirroring::SingleLow };
                }
                if addr & 0xE001 == 0x8000 {
                    self.reg[0] = v & 7;
                } else if addr & 0xE001 == 0x8001 {
                    let r = self.reg[0] as usize;
                    match (self.id, r) {
                        (76, 2..=5) => self.chr[r - 2] = v as u16,
                        (76, _) | (_, 6..=7) if r >= 6 => self.prg[r - 6] = v & 0x1F,
                        (_, 0..=1) => self.chr[r] = (v & 0x3F) as u16,
                        (_, 2..=5) => self.chr[r] = (v & 0x3F) as u16,
                        _ => {}
                    }
                    if self.id == 95 && r < 2 {
                        self.nt[r] = (v >> 5) & 1;
                    }
                }
            }
            77 => {
                self.prg[0] = v & 0x0F;
                self.chr[0] = (v >> 4) as u16;
            }
            78 => {
                self.prg[0] = v & 7;
                self.chr[0] = (v >> 4) as u16;
                self.b.mirroring = if self.sub == 3 {
                    if v & 8 != 0 {
                        Mirroring::Vertical
                    } else {
                        Mirroring::Horizontal
                    }
                } else if v & 8 != 0 {
                    Mirroring::SingleHigh
                } else {
                    Mirroring::SingleLow
                };
            }
            89 | 93 => {
                self.prg[0] = (v >> 4) & 7;
                if self.id == 89 {
                    self.chr[0] = ((v & 7) | ((v >> 4) & 8)) as u16;
                    self.b.mirroring = if v & 8 != 0 { Mirroring::SingleHigh } else { Mirroring::SingleLow };
                }
            }
            184 => {
                self.chr[0] = (v & 7) as u16;
                self.chr[1] = ((v >> 4) & 7 | 4) as u16;
            }
            185 => self.reg[0] = v,
            210 => match addr & 0xF800 {
                0x8000..=0xB800 => self.chr[((addr - 0x8000) >> 11) as usize] = v as u16,
                0xE000 => {
                    self.prg[0] = v & 0x3F;
                    if self.sub != 1 {
                        // Namco 340: mirroring in bits 6-7.
                        self.b.mirroring = match v >> 6 {
                            0 => Mirroring::SingleLow,
                            1 => Mirroring::Vertical,
                            2 => Mirroring::SingleHigh,
                            _ => Mirroring::Horizontal,
                        };
                    }
                }
                0xE800 => self.prg[1] = v & 0x3F,
                0xF000 => self.prg[2] = v & 0x3F,
                _ => {}
            },
            _ => {}
        }
    }
}

impl Mapper for More {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => {
                if matches!(self.id, 80 | 82) {
                    if self.id == 80 && (0x7F00..=0x7FFF).contains(&addr) {
                        return self.b.prg_ram.get((addr & 0x7F) as usize).copied();
                    }
                    if self.id == 82 && (0x6000..0x7400).contains(&addr) {
                        return self.b.prg_ram.get((addr - 0x6000) as usize).copied();
                    }
                    return None;
                }
                self.b.wram_read(addr)
            }
            0x8000..=0xFFFF => Some(self.b.prg_bank(0x2000, self.prg8(addr), addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match self.id {
            80 | 82 if (0x7EF0..=0x7EFF).contains(&addr) => {
                let r = addr & 0x0F;
                match (self.id, r) {
                    (80, 0) | (80, 1) => self.chr[r as usize] = (v >> 1) as u16,
                    (80, 2..=5) => self.chr[r as usize] = v as u16,
                    (80, 6) | (80, 7) => self.b.mirroring = if v & 1 != 0 { Mirroring::Vertical } else { Mirroring::Horizontal },
                    (80, 0xA) | (80, 0xB) => self.prg[0] = v,
                    (80, 0xC) | (80, 0xD) => self.prg[1] = v,
                    (80, 0xE) | (80, 0xF) => self.prg[2] = v,
                    (82, 0..=5) => self.chr[r as usize] = v as u16,
                    (82, 6) => {
                        self.reg[1] = v;
                        self.b.mirroring = if v & 1 != 0 { Mirroring::Vertical } else { Mirroring::Horizontal };
                    }
                    (82, 0xA) => self.prg[0] = v >> 2,
                    (82, 0xB) => self.prg[1] = v >> 2,
                    (82, 0xC) => self.prg[2] = v >> 2,
                    _ => {}
                }
            }
            80 if (0x7F00..=0x7FFF).contains(&addr) => {
                let i = (addr & 0x7F) as usize;
                if let Some(x) = self.b.prg_ram.get_mut(i) {
                    *x = v;
                    if self.b.battery {
                        self.b.dirty = true;
                    }
                }
            }
            82 if (0x6000..0x7400).contains(&addr) => {
                let i = (addr - 0x6000) as usize;
                if let Some(x) = self.b.prg_ram.get_mut(i) {
                    *x = v;
                    if self.b.battery {
                        self.b.dirty = true;
                    }
                }
            }
            184 if (0x6000..0x8000).contains(&addr) => self.write_reg(addr, v),
            _ => match addr {
                0x6000..=0x7FFF => self.b.wram_write(addr, v),
                0x8000..=0xFFFF => {
                    // Discrete boards with bus conflicts.
                    // 185 is CNROM and always has them; the others only when NES 2.0 says so.
                    let conflicts = self.id == 185 || (matches!(self.id, 70 | 152 | 78 | 89 | 93 | 13 | 72 | 92) && self.sub == 2);
                    let v = if conflicts { v & self.cpu_peek(addr).unwrap_or(0xFF) } else { v };
                    self.write_reg(addr, v)
                }
                _ => {}
            },
        }
    }
    fn cpu_clock(&mut self) {
        self.cycle += 1;
        match self.id {
            18 if self.irq_enable => {
                let mask: u16 = if self.reg[0] & 8 != 0 {
                    0x000F
                } else if self.reg[0] & 4 != 0 {
                    0x00FF
                } else if self.reg[0] & 2 != 0 {
                    0x0FFF
                } else {
                    0xFFFF
                };
                let low = self.irq_counter & mask;
                if low == 0 {
                    return;
                }
                let n = low - 1;
                self.irq_counter = (self.irq_counter & !mask) | n;
                if n == 0 {
                    self.irq = true;
                }
            }
            65 if self.irq_enable && self.irq_counter > 0 => {
                self.irq_counter -= 1;
                if self.irq_counter == 0 {
                    self.irq = true;
                }
            }
            67 if self.irq_enable => {
                let (n, wrapped) = self.irq_counter.overflowing_sub(1);
                self.irq_counter = n;
                if wrapped {
                    self.irq = true;
                    self.irq_enable = false;
                }
            }
            _ => {}
        }
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn ppu_addr(&mut self, addr: u16) {
        self.watch_a12(addr);
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.watch_a12(addr);
        let v = self.ppu_peek(addr, ciram);
        if self.id == 185 && addr < 0x2000 && self.reg[2] < 2 {
            self.reg[2] += 1;
        }
        v
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            return self.chr_read(addr);
        }
        if self.id == 68 && self.reg[0] & 0x10 != 0 {
            // CHR-ROM nametables: the two NT registers pick 1 KiB of CHR-ROM.
            let page = super::mirror(self.b.mirroring, addr) >> 10;
            return self.b.chr_bank(0x400, self.nt[page] as usize, addr);
        }
        if self.id == 95 {
            let page = self.nt[((addr >> 11) & 1) as usize] as usize;
            return ciram[page * 0x400 + (addr as usize & 0x3FF)];
        }
        self.b.nt_read(addr, ciram)
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            if self.id == 13 {
                let (bank, size) = self.chr_map(addr);
                let len = self.b.chr_ram.len();
                self.b.chr_ram[(bank * size + (addr as usize & (size - 1))) % len] = v;
            } else if self.id == 77 && addr >= 0x0800 {
                let len = self.b.chr_ram.len();
                self.b.chr_ram[(addr as usize - 0x0800) % len] = v;
            } else {
                let (bank, size) = self.chr_map(addr);
                self.b.chr_bank_write(size, bank, addr, v);
            }
            return;
        }
        if self.id == 68 && self.reg[0] & 0x10 != 0 {
            return;
        }
        if self.id == 95 {
            let page = self.nt[((addr >> 11) & 1) as usize] as usize;
            ciram[page * 0x400 + (addr as usize & 0x3FF)] = v;
            return;
        }
        self.b.nt_write(addr, v, ciram)
    }
    fn board(&self) -> &Board {
        &self.b
    }
    fn board_mut(&mut self) -> &mut Board {
        &mut self.b
    }
    fn save_regs(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(48);
        v.extend_from_slice(&self.prg);
        for c in &self.chr {
            v.extend_from_slice(&c.to_le_bytes());
        }
        v.extend_from_slice(&self.nt);
        v.extend_from_slice(&self.reg);
        v.extend_from_slice(&self.irq_counter.to_le_bytes());
        v.extend_from_slice(&self.irq_latch.to_le_bytes());
        v.extend_from_slice(&[self.irq_enable as u8, self.irq_reload as u8, self.irq as u8, self.a12 as u8]);
        v.extend_from_slice(&self.cycle.to_le_bytes());
        v.extend_from_slice(&self.a12_low_at.to_le_bytes());
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() < 4 + 16 + 2 + 8 + 4 + 4 + 16 {
            return;
        }
        self.prg.copy_from_slice(&d[0..4]);
        for i in 0..8 {
            self.chr[i] = u16::from_le_bytes([d[4 + i * 2], d[5 + i * 2]]);
        }
        self.nt.copy_from_slice(&d[20..22]);
        self.reg.copy_from_slice(&d[22..30]);
        self.irq_counter = u16::from_le_bytes([d[30], d[31]]);
        self.irq_latch = u16::from_le_bytes([d[32], d[33]]);
        self.irq_enable = d[34] != 0;
        self.irq_reload = d[35] != 0;
        self.irq = d[36] != 0;
        self.a12 = d[37] != 0;
        self.cycle = u64::from_le_bytes(d[38..46].try_into().unwrap());
        self.a12_low_at = u64::from_le_bytes(d[46..54].try_into().unwrap());
    }
}
