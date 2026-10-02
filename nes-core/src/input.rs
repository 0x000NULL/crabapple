//! Standard controllers on $4016/$4017 (nesdev wiki "Standard controller").
//!
//! Writing bit 0 of $4016 high keeps the shift registers reloading from the buttons; each read
//! returns the next bit (A, B, Select, Start, Up, Down, Left, Right) and an official pad returns 1
//! after the eighth read.

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

/// Button bits in report order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Buttons(pub u8);

impl Buttons {
    pub const A: u8 = 0x01;
    pub const B: u8 = 0x02;
    pub const SELECT: u8 = 0x04;
    pub const START: u8 = 0x08;
    pub const UP: u8 = 0x10;
    pub const DOWN: u8 = 0x20;
    pub const LEFT: u8 = 0x40;
    pub const RIGHT: u8 = 0x80;
    pub const NAMES: [&'static str; 8] = ["A", "B", "SELECT", "START", "UP", "DOWN", "LEFT", "RIGHT"];

    pub fn from_name(name: &str) -> Option<u8> {
        let n = name.to_ascii_uppercase();
        Self::NAMES.iter().position(|&k| k == n).map(|i| 1 << i)
    }
}

/// The NES Zapper on port 2: its photodiode and trigger replace the pad's serial data with
/// bits 3 (0 = light seen) and 4 (1 = trigger held) of $4017.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Zapper {
    /// Aim point on the 256x240 picture (off-screen when outside it).
    pub x: i32,
    pub y: i32,
    pub trigger: bool,
}

/// Lines after the beam passes the aim point during which the photodiode still reports light.
pub const ZAPPER_DECAY_LINES: i32 = 20;

#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Controllers {
    /// Pads 1-4. Pads 3 and 4 are only read through a Four Score.
    pub buttons: [Buttons; 4],
    /// Four Score / NES Satellite: reads 1-8 give pad 1/2, 9-16 pad 3/4, then a signature.
    pub four_score: bool,
    pub zapper: Option<Zapper>,
    shift: [u32; 2],
    strobe: bool,
    /// The bit the last clocked read returned (what a consecutive read sees).
    last: [u8; 2],
}

fn clean(mut b: u8) -> u8 {
    // A real D-pad cannot report opposite directions at once; games can crash when it does.
    if b & (Buttons::UP | Buttons::DOWN) == Buttons::UP | Buttons::DOWN {
        b &= !(Buttons::UP | Buttons::DOWN);
    }
    if b & (Buttons::LEFT | Buttons::RIGHT) == Buttons::LEFT | Buttons::RIGHT {
        b &= !(Buttons::LEFT | Buttons::RIGHT);
    }
    b
}

impl Controllers {
    pub fn write_strobe(&mut self, v: u8) {
        let s = v & 1 != 0;
        if self.strobe && !s {
            self.latch();
        }
        self.strobe = s;
        if s {
            self.latch();
        }
    }

    fn latch(&mut self) {
        for p in 0..2 {
            let main = clean(self.buttons[p].0) as u32;
            self.shift[p] = if self.four_score {
                // Signature (reads 17-24): $10 on port 1, $20 on port 2, in read order.
                let sig: u32 = if p == 0 { 0x08 } else { 0x04 };
                main | (clean(self.buttons[p + 2].0) as u32) << 8 | sig << 16 | 0xFF00_0000
            } else {
                main | 0xFFFF_FF00
            };
        }
    }

    /// One read of port `p` (0 or 1): returns bit 0 of the serial data. `clock` is false when
    /// the previous CPU cycle also read this port. The pad is clocked by the port's /OE line,
    /// which stays asserted across back-to-back reads, so they shift only once and the later
    /// reads return the same bit as the first (dmc_dma_during_read4/dma_4016_read, AccuracyCoin
    /// "Controller Clocking" 4-5).
    pub fn read(&mut self, p: usize, clock: bool) -> u8 {
        if self.strobe {
            return self.buttons[p].0 & 1;
        }
        if !clock {
            return self.last[p];
        }
        let bit = (self.shift[p] & 1) as u8;
        self.shift[p] = 0x8000_0000 | (self.shift[p] >> 1);
        self.last[p] = bit;
        bit
    }

    pub fn peek(&self, p: usize) -> u8 {
        if self.strobe {
            self.buttons[p].0 & 1
        } else {
            (self.shift[p] & 1) as u8
        }
    }
}

/// Whether a palette index (core pixel format, low 6 bits) is bright enough for the photodiode.
pub fn zapper_bright(px: u16) -> bool {
    let idx = (px & 0x3F) as u8;
    let hue = idx & 0x0F;
    let luma = idx >> 4;
    hue < 0x0D && (luma >= 2 || (luma == 1 && hue == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_score_stream() {
        let mut c = Controllers { four_score: true, ..Default::default() };
        c.buttons[0] = Buttons(Buttons::A);
        c.buttons[2] = Buttons(Buttons::B);
        c.write_strobe(1);
        c.write_strobe(0);
        let bits: Vec<u8> = (0..24).map(|_| c.read(0, true)).collect();
        assert_eq!(&bits[0..8], &[1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&bits[8..16], &[0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&bits[16..24], &[0, 0, 0, 1, 0, 0, 0, 0], "signature on $4016");
    }

    #[test]
    fn serial_order_and_ones_after_eight() {
        let mut c = Controllers::default();
        c.buttons[0] = Buttons(Buttons::A | Buttons::START | Buttons::RIGHT);
        c.write_strobe(1);
        c.write_strobe(0);
        let bits: Vec<u8> = (0..10).map(|_| c.read(0, true)).collect();
        assert_eq!(bits, [1, 0, 0, 1, 0, 0, 0, 1, 1, 1]);
    }
}
