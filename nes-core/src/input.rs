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

#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Controllers {
    pub buttons: [Buttons; 2],
    shift: [u8; 2],
    strobe: bool,
    /// The bit the last clocked read returned (what a consecutive read sees).
    last: [u8; 2],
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
            let mut b = self.buttons[p].0;
            // A real D-pad cannot report opposite directions at once; games can crash when it does.
            if b & (Buttons::UP | Buttons::DOWN) == Buttons::UP | Buttons::DOWN {
                b &= !(Buttons::UP | Buttons::DOWN);
            }
            if b & (Buttons::LEFT | Buttons::RIGHT) == Buttons::LEFT | Buttons::RIGHT {
                b &= !(Buttons::LEFT | Buttons::RIGHT);
            }
            self.shift[p] = b;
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
        let bit = self.shift[p] & 1;
        self.shift[p] = 0x80 | (self.shift[p] >> 1);
        self.last[p] = bit;
        bit
    }

    pub fn peek(&self, p: usize) -> u8 {
        if self.strobe {
            self.buttons[p].0 & 1
        } else {
            self.shift[p] & 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
