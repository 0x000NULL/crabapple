//! Mapper 4, MMC3 (TxROM), nesdev wiki "MMC3".
//!
//! Banking: R0/R1 are 2 KiB CHR banks and R2-R5 1 KiB CHR banks (the halves swapped by $8000 bit 7).
//! R6/R7 are 8 KiB PRG banks, with $8000 bit 6 choosing whether R6 sits at $8000 or $C000. The
//! second-last bank fills the other of those slots, and the last bank is fixed at $E000.
//!
//! Scanline counter: clocked by rising edges of PPU A12. Edges are filtered: A12 must have been low
//! for at least three falling edges of M2 (CPU cycles), so the brief dips between sprite pattern
//! fetches don't count. On a clock the counter reloads from the latch if it is 0 or a reload was
//! requested; otherwise it decrements. Revision B/C (Sharp, the default) asserts IRQ whenever the
//! counter is 0 after a clock. Revision A (NES 2.0 submapper 4) asserts it only when the counter
//! became 0 by decrementing, or by a reload that $C001 requested.

use super::{Board, Mapper};
use crate::cart::Mirroring;

pub struct Mmc3 {
    b: Board,
    select: u8,
    regs: [u8; 8],
    wram_enable: bool,
    wram_protect: bool,
    latch: u8,
    counter: u8,
    reload: bool,
    irq_enable: bool,
    irq: bool,
    rev_a: bool,
    // A12 edge detector.
    a12: bool,
    a12_low_at: u64,
    cycle: u64,
}

impl Mmc3 {
    pub fn new(b: Board) -> Self {
        let rev_a = b.header.as_ref().map_or(false, |h| h.format == crate::cart::Format::Nes2 && h.submapper == 4);
        Mmc3 {
            b,
            select: 0,
            regs: [0, 2, 4, 5, 6, 7, 0, 1],
            wram_enable: true,
            wram_protect: false,
            latch: 0,
            counter: 0,
            reload: false,
            irq_enable: false,
            irq: false,
            rev_a,
            a12: false,
            a12_low_at: 0,
            cycle: 0,
        }
    }

    fn prg_bank(&self, addr: u16) -> usize {
        let last = self.b.prg_last(0x2000);
        let slot = (addr as usize >> 13) & 3;
        let swap = self.select & 0x40 != 0;
        match (slot, swap) {
            (0, false) | (2, true) => self.regs[6] as usize & 0x3F,
            (1, _) => self.regs[7] as usize & 0x3F,
            (0, true) | (2, false) => last - 1,
            _ => last,
        }
    }

    fn chr_bank(&self, addr: u16) -> usize {
        let a = if self.select & 0x80 != 0 { addr ^ 0x1000 } else { addr };
        let k = (a as usize >> 10) & 7;
        match k {
            0 | 1 => (self.regs[0] as usize & 0xFE) + (k & 1),
            2 | 3 => (self.regs[1] as usize & 0xFE) + (k & 1),
            _ => self.regs[k - 2] as usize,
        }
    }

    fn watch_a12(&mut self, addr: u16) {
        let high = addr & 0x1000 != 0;
        if high && !self.a12 {
            if self.cycle.wrapping_sub(self.a12_low_at) >= 4 {
                self.clock_counter();
            }
        } else if !high && self.a12 {
            self.a12_low_at = self.cycle;
        }
        self.a12 = high;
    }

    fn clock_counter(&mut self) {
        let was = self.counter;
        let reloaded = self.reload;
        if self.counter == 0 || self.reload {
            self.counter = self.latch;
            self.reload = false;
        } else {
            self.counter -= 1;
        }
        let fire = if self.rev_a { self.counter == 0 && (was != 0 || reloaded) } else { self.counter == 0 };
        if fire && self.irq_enable {
            self.irq = true;
        }
    }
}

impl Mapper for Mmc3 {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF if self.wram_enable => self.b.wram_read(addr),
            0x8000..=0xFFFF => Some(self.b.prg_bank(0x2000, self.prg_bank(addr), addr)),
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match (addr, addr & 1) {
            (0x6000..=0x7FFF, _) => {
                if self.wram_enable && !self.wram_protect {
                    self.b.wram_write(addr, v)
                }
            }
            (0x8000..=0x9FFF, 0) => self.select = v,
            (0x8000..=0x9FFF, _) => self.regs[(self.select & 7) as usize] = v,
            (0xA000..=0xBFFF, 0) => {
                if self.b.mirroring != Mirroring::FourScreen {
                    self.b.mirroring = if v & 1 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical };
                }
            }
            (0xA000..=0xBFFF, _) => {
                self.wram_enable = v & 0x80 != 0;
                self.wram_protect = v & 0x40 != 0;
            }
            (0xC000..=0xDFFF, 0) => self.latch = v,
            (0xC000..=0xDFFF, _) => {
                self.counter = 0;
                self.reload = true;
            }
            (0xE000..=0xFFFF, 0) => {
                self.irq_enable = false;
                self.irq = false;
            }
            (0xE000..=0xFFFF, _) => self.irq_enable = true,
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.cycle += 1;
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn ppu_addr(&mut self, addr: u16) {
        self.watch_a12(addr);
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.watch_a12(addr);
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
        self.watch_a12(addr);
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
        let mut v = vec![self.select];
        v.extend_from_slice(&self.regs);
        v.extend_from_slice(&[
            self.wram_enable as u8,
            self.wram_protect as u8,
            self.latch,
            self.counter,
            self.reload as u8,
            self.irq_enable as u8,
            self.irq as u8,
            self.a12 as u8,
        ]);
        v.extend_from_slice(&self.cycle.to_le_bytes());
        v.extend_from_slice(&self.a12_low_at.to_le_bytes());
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() >= 17 {
            self.select = d[0];
            self.regs.copy_from_slice(&d[1..9]);
            self.wram_enable = d[9] != 0;
            self.wram_protect = d[10] != 0;
            self.latch = d[11];
            self.counter = d[12];
            self.reload = d[13] != 0;
            self.irq_enable = d[14] != 0;
            self.irq = d[15] != 0;
            self.a12 = d[16] != 0;
        }
        if d.len() >= 33 {
            self.cycle = u64::from_le_bytes(d[17..25].try_into().unwrap());
            self.a12_low_at = u64::from_le_bytes(d[25..33].try_into().unwrap());
        }
    }
}
