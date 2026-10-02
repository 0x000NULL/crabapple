//! Bandai FCG / LZ93D50 boards: mappers 16 (FCG-1/2 and LZ93D50 with a 24C02), 153 (LZ93D50 with
//! 8 KiB SRAM and a 512 KiB PRG outer bank), and 159 (LZ93D50 with a 24C01). See the nesdev wiki
//! "Bandai FCG board" and "Bandai LZ93D50".
//!
//! Registers repeat every 16 bytes: $0-$7 are 1 KiB CHR banks (on 153, bit 0 of each is the PRG
//! outer bank), $8 is the 16 KiB PRG bank at $8000 (the last bank is fixed), $9 is mirroring, $A
//! is IRQ control, $B/$C are the 16-bit IRQ counter or latch, and $D is the EEPROM's I2C lines.
//! FCG-1/2 decode $6000-$7FFF; LZ93D50 decodes $8000-$FFFF. iNES mapper 16 (submapper 0) decodes
//! both.
//!
//! IRQ: a 16-bit down-counter clocked every CPU cycle while enabled. When it reaches 0, IRQ is
//! raised. The LZ93D50 writes $B/$C to a latch that $A copies into the counter; the FCG writes
//! the counter directly.
//!
//! EEPROM: the 24C02 is standard I2C (device address $A0, 256 bytes). The 24C01 (X24C01) has no
//! device address: a start condition, a 7-bit word address and the R/W bit, 128 bytes. The data
//! line is read back on bit 4 of $6000-$7FFF. Contents persist as the board's battery RAM.

use super::{Board, Mapper};
use crate::cart::Mirroring;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Idle,
    /// Receiving a byte (device address, word address or data), MSB first.
    Recv,
    /// Sending the 9th-clock ACK.
    Ack,
    /// Sending a byte to the host, MSB first.
    Send,
    /// Waiting for the host's ACK/NACK after a sent byte.
    HostAck,
}

/// What the byte being received means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Device,
    Word,
    Data,
}

struct Eeprom {
    x24c01: bool,
    mem: Vec<u8>,
    scl: bool,
    sda: bool,
    out: bool,
    phase: Phase,
    target: Target,
    shift: u8,
    bits: u8,
    addr: u8,
    reading: bool,
    dirty: bool,
}

impl Eeprom {
    fn new(x24c01: bool) -> Self {
        Eeprom {
            x24c01,
            mem: vec![0xFF; if x24c01 { 128 } else { 256 }],
            scl: false,
            sda: false,
            out: true,
            phase: Phase::Idle,
            target: Target::Device,
            shift: 0,
            bits: 0,
            addr: 0,
            reading: false,
            dirty: false,
        }
    }

    fn mask(&self) -> u8 {
        (self.mem.len() - 1) as u8
    }

    /// New SCL/SDA levels from the host.
    fn write(&mut self, scl: bool, sda: bool) {
        let (pscl, psda) = (self.scl, self.sda);
        self.scl = scl;
        self.sda = sda;
        if pscl && scl && psda && !sda {
            // Start: SDA falls while SCL is high.
            self.phase = Phase::Recv;
            self.target = if self.x24c01 { Target::Word } else { Target::Device };
            self.bits = 0;
            self.shift = 0;
            self.out = true;
            return;
        }
        if pscl && scl && !psda && sda {
            // Stop.
            self.phase = Phase::Idle;
            self.out = true;
            return;
        }
        if !pscl && scl {
            self.rise();
        } else if pscl && !scl {
            self.fall();
        }
    }

    fn rise(&mut self) {
        match self.phase {
            Phase::Recv => {
                self.shift = self.shift << 1 | self.sda as u8;
                self.bits += 1;
            }
            Phase::HostAck => {
                // The host NACKs (SDA high) to end a read.
                if self.sda {
                    self.phase = Phase::Idle;
                }
            }
            _ => {}
        }
    }

    fn fall(&mut self) {
        match self.phase {
            Phase::Recv if self.bits == 8 => {
                let b = self.shift;
                match self.target {
                    Target::Device => {
                        self.reading = b & 1 != 0;
                        self.target = if self.reading { Target::Data } else { Target::Word };
                    }
                    Target::Word => {
                        if self.x24c01 {
                            self.addr = (b >> 1) & self.mask();
                            self.reading = b & 1 != 0;
                        } else {
                            self.addr = b & self.mask();
                        }
                        self.target = Target::Data;
                    }
                    Target::Data => {
                        let a = self.addr as usize;
                        if self.mem[a] != b {
                            self.mem[a] = b;
                            self.dirty = true;
                        }
                        // Page writes wrap within 4 (24C01) or 8 (24C02) bytes.
                        let page = if self.x24c01 { 3 } else { 7 };
                        self.addr = (self.addr & !page) | (self.addr.wrapping_add(1) & page);
                    }
                }
                self.phase = Phase::Ack;
                self.out = false;
            }
            Phase::Ack => {
                if self.reading && self.target == Target::Data {
                    self.phase = Phase::Send;
                    self.shift = self.mem[self.addr as usize];
                    self.addr = self.addr.wrapping_add(1) & self.mask();
                    self.bits = 0;
                    self.out = self.shift & 0x80 != 0;
                } else {
                    self.phase = Phase::Recv;
                    self.bits = 0;
                    self.shift = 0;
                    self.out = true;
                }
            }
            Phase::Send => {
                self.bits += 1;
                if self.bits == 8 {
                    self.phase = Phase::HostAck;
                    self.out = true;
                } else {
                    self.out = self.shift & (0x80 >> self.bits) != 0;
                }
            }
            Phase::HostAck => {
                // The host ACKed: the next byte's first bit goes out on this falling edge.
                self.phase = Phase::Send;
                self.shift = self.mem[self.addr as usize];
                self.addr = self.addr.wrapping_add(1) & self.mask();
                self.bits = 0;
                self.out = self.shift & 0x80 != 0;
            }
            _ => {}
        }
    }
}

pub struct Bandai {
    b: Board,
    mapper: u16,
    decode_low: bool,
    decode_high: bool,
    lz: bool,
    chr: [u8; 8],
    prg: u8,
    irq_enable: bool,
    counter: u16,
    latch: u16,
    irq: bool,
    eeprom: Option<Eeprom>,
    wram_enable: bool,
    outer_bank: u8,
}

impl Bandai {
    pub fn new(mut b: Board, mapper: u16) -> Self {
        let (nes2, sub) = b.header.as_ref().map_or((false, 0), |h| (h.format == crate::cart::Format::Nes2, h.submapper));
        let (decode_low, decode_high, lz) = match (mapper, nes2, sub) {
            (16, true, 4) => (true, false, false),
            (16, true, 5) | (153, _, _) | (159, _, _) => (false, true, true),
            _ => (true, true, false),
        };
        let eeprom = match mapper {
            159 => Some(Eeprom::new(true)),
            16 if !(nes2 && sub == 4) => Some(Eeprom::new(false)),
            _ => None,
        };
        if mapper == 153 && b.prg_ram.is_empty() {
            b.prg_ram = vec![0; 0x2000];
        }
        if let Some(e) = &eeprom {
            // The EEPROM is the save: the board's battery RAM mirrors it (no PRG-RAM window).
            b.prg_ram = e.mem.clone();
            b.battery = true;
        }
        Bandai { b, mapper, decode_low, decode_high, lz, chr: [0; 8], prg: 0, irq_enable: false, counter: 0, latch: 0, irq: false, eeprom, wram_enable: false, outer_bank: 0 }
    }

    fn outer(&self) -> usize {
        if self.mapper == 153 {
            self.outer_bank as usize * 16
        } else {
            0
        }
    }

    fn reg_write(&mut self, reg: u16, v: u8) {
        match reg & 0x0F {
            r @ 0..=7 => {
                self.chr[r as usize] = v;
                if r < 4 {
                    // 153: bit 0 of the last-written of $0-$3 is PRG A18 (the 512 KiB outer bank).
                    self.outer_bank = v & 1;
                }
            }
            8 => self.prg = v & 0x0F,
            9 => {
                self.b.mirroring = match v & 3 {
                    0 => Mirroring::Vertical,
                    1 => Mirroring::Horizontal,
                    2 => Mirroring::SingleLow,
                    _ => Mirroring::SingleHigh,
                }
            }
            0xA => {
                self.irq_enable = v & 1 != 0;
                self.irq = false;
                if self.lz {
                    self.counter = self.latch;
                }
            }
            0xB => {
                if self.lz {
                    self.latch = (self.latch & 0xFF00) | v as u16;
                } else {
                    self.counter = (self.counter & 0xFF00) | v as u16;
                }
            }
            0xC => {
                if self.lz {
                    self.latch = (self.latch & 0x00FF) | (v as u16) << 8;
                } else {
                    self.counter = (self.counter & 0x00FF) | (v as u16) << 8;
                }
            }
            0xD => {
                if let Some(e) = &mut self.eeprom {
                    e.write(v & 0x20 != 0, v & 0x40 != 0);
                } else {
                    self.wram_enable = v & 0x20 != 0;
                }
            }
            _ => {}
        }
    }
}

impl Mapper for Bandai {
    fn cpu_read(&mut self, addr: u16) -> Option<u8> {
        self.cpu_peek(addr)
    }
    fn cpu_peek(&self, addr: u16) -> Option<u8> {
        match addr {
            0x6000..=0x7FFF => {
                if let Some(e) = &self.eeprom {
                    Some((e.out as u8) << 4 | ((addr >> 8) as u8 & 0xEF))
                } else if self.mapper == 153 && self.wram_enable {
                    self.b.wram_read(addr)
                } else {
                    None
                }
            }
            0x8000..=0xBFFF => Some(self.b.prg_bank(0x4000, self.outer() + self.prg as usize, addr)),
            0xC000..=0xFFFF => {
                let last = if self.mapper == 153 { self.outer() + 15 } else { self.b.prg_last(0x4000) };
                Some(self.b.prg_bank(0x4000, last, addr))
            }
            _ => None,
        }
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x6000..=0x7FFF => {
                if self.decode_low {
                    self.reg_write(addr, v);
                } else if self.mapper == 153 && self.wram_enable {
                    self.b.wram_write(addr, v);
                }
            }
            0x8000..=0xFFFF if self.decode_high => self.reg_write(addr, v),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if self.irq_enable {
            if self.counter == 0 {
                self.irq = true;
            }
            self.counter = self.counter.wrapping_sub(1);
            if self.counter == 0 {
                self.irq = true;
            }
        }
        if let Some(e) = &mut self.eeprom {
            if std::mem::take(&mut e.dirty) {
                // Mirror the EEPROM into the board's battery RAM so it saves like PRG-RAM.
                self.b.prg_ram.copy_from_slice(&e.mem);
                self.b.dirty = true;
            }
        }
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn save_loaded(&mut self) {
        if let Some(e) = &mut self.eeprom {
            let n = e.mem.len().min(self.b.prg_ram.len());
            e.mem[..n].copy_from_slice(&self.b.prg_ram[..n]);
        }
    }
    fn ppu_read(&mut self, addr: u16, ciram: &mut [u8; 0x800]) -> u8 {
        self.ppu_peek(addr, ciram)
    }
    fn ppu_peek(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if addr < 0x2000 {
            if self.b.chr_is_ram() || self.mapper == 153 {
                self.b.chr_bank(0x2000, 0, addr)
            } else {
                self.b.chr_bank(0x400, self.chr[(addr >> 10) as usize] as usize, addr)
            }
        } else {
            self.b.nt_read(addr, ciram)
        }
    }
    fn ppu_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if addr < 0x2000 {
            self.b.chr_bank_write(0x2000, 0, addr, v)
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
        let mut v = self.chr.to_vec();
        v.extend_from_slice(&[self.prg, self.irq_enable as u8, self.irq as u8, self.wram_enable as u8 | self.outer_bank << 1]);
        v.extend_from_slice(&self.counter.to_le_bytes());
        v.extend_from_slice(&self.latch.to_le_bytes());
        if let Some(e) = &self.eeprom {
            v.extend_from_slice(&e.mem);
        }
        v
    }
    fn load_regs(&mut self, d: &[u8]) {
        if d.len() < 16 {
            return;
        }
        self.chr.copy_from_slice(&d[0..8]);
        self.prg = d[8];
        self.irq_enable = d[9] != 0;
        self.irq = d[10] != 0;
        self.wram_enable = d[11] & 1 != 0;
        self.outer_bank = (d[11] >> 1) & 1;
        self.counter = u16::from_le_bytes([d[12], d[13]]);
        self.latch = u16::from_le_bytes([d[14], d[15]]);
        if let Some(e) = &mut self.eeprom {
            let n = e.mem.len();
            if d.len() >= 16 + n {
                e.mem.copy_from_slice(&d[16..16 + n]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(e: &mut Eeprom, byte: u8) -> bool {
        for i in (0..8).rev() {
            let b = byte >> i & 1 != 0;
            e.write(false, b);
            e.write(true, b);
            e.write(false, b);
        }
        // ACK clock: release SDA, read it while SCL is high.
        e.write(false, true);
        e.write(true, true);
        let ack = !e.out;
        e.write(false, true);
        ack
    }

    fn start(e: &mut Eeprom) {
        e.write(true, true);
        e.write(true, false);
        e.write(false, false);
    }

    fn stop(e: &mut Eeprom) {
        e.write(false, false);
        e.write(true, false);
        e.write(true, true);
    }

    fn read_byte(e: &mut Eeprom, nack: bool) -> u8 {
        let mut v = 0;
        for _ in 0..8 {
            e.write(false, true);
            e.write(true, true);
            v = v << 1 | e.out as u8;
        }
        e.write(false, nack);
        e.write(true, nack);
        e.write(false, nack);
        v
    }

    #[test]
    fn eeprom_24c02_write_then_random_read() {
        let mut e = Eeprom::new(false);
        start(&mut e);
        assert!(bits(&mut e, 0xA0));
        assert!(bits(&mut e, 0x10));
        assert!(bits(&mut e, 0x5A));
        assert!(bits(&mut e, 0xC3));
        stop(&mut e);
        assert_eq!(&e.mem[0x10..0x12], &[0x5A, 0xC3]);
        start(&mut e);
        bits(&mut e, 0xA0);
        bits(&mut e, 0x10);
        start(&mut e);
        bits(&mut e, 0xA1);
        assert_eq!(read_byte(&mut e, false), 0x5A);
        assert_eq!(read_byte(&mut e, true), 0xC3);
        stop(&mut e);
    }

    #[test]
    fn eeprom_24c01_has_no_device_address() {
        let mut e = Eeprom::new(true);
        start(&mut e);
        assert!(bits(&mut e, 0x05 << 1));
        assert!(bits(&mut e, 0x77));
        stop(&mut e);
        assert_eq!(e.mem[5], 0x77);
        start(&mut e);
        bits(&mut e, 0x05 << 1 | 1);
        assert_eq!(read_byte(&mut e, true), 0x77);
    }
}
