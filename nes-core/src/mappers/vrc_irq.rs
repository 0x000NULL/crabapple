//! The Konami VRC IRQ counter (VRC4, VRC6, VRC7), nesdev wiki "VRC IRQ".
//!
//! An 8-bit up-counter that reloads from the latch and raises IRQ when it overflows past $FF.
//! In cycle mode it ticks every CPU cycle. In scanline mode a prescaler subtracts 3 per CPU cycle
//! from 341 and ticks the counter each time it wraps, which is about once per scanline (113.67
//! cycles).

#[derive(Clone, Default)]
pub struct VrcIrq {
    pub latch: u8,
    counter: u8,
    prescaler: i16,
    enable: bool,
    enable_after_ack: bool,
    cycle_mode: bool,
    pub pending: bool,
}

impl VrcIrq {
    pub fn write_control(&mut self, v: u8) {
        self.enable_after_ack = v & 1 != 0;
        self.enable = v & 2 != 0;
        self.cycle_mode = v & 4 != 0;
        if self.enable {
            self.counter = self.latch;
            self.prescaler = 341;
        }
        self.pending = false;
    }

    pub fn ack(&mut self) {
        self.pending = false;
        self.enable = self.enable_after_ack;
    }

    pub fn clock(&mut self) {
        if !self.enable {
            return;
        }
        if self.cycle_mode {
            self.tick();
        } else {
            self.prescaler -= 3;
            if self.prescaler <= 0 {
                self.prescaler += 341;
                self.tick();
            }
        }
    }

    fn tick(&mut self) {
        if self.counter == 0xFF {
            self.counter = self.latch;
            self.pending = true;
        } else {
            self.counter += 1;
        }
    }

    pub fn save(&self) -> [u8; 7] {
        let p = self.prescaler.to_le_bytes();
        [self.latch, self.counter, p[0], p[1], self.enable as u8 | (self.enable_after_ack as u8) << 1 | (self.cycle_mode as u8) << 2, self.pending as u8, 0]
    }

    pub fn load(&mut self, d: &[u8]) {
        if d.len() >= 6 {
            self.latch = d[0];
            self.counter = d[1];
            self.prescaler = i16::from_le_bytes([d[2], d[3]]);
            self.enable = d[4] & 1 != 0;
            self.enable_after_ack = d[4] & 2 != 0;
            self.cycle_mode = d[4] & 4 != 0;
            self.pending = d[5] != 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_mode_overflow_and_ack() {
        let mut q = VrcIrq::default();
        q.latch = 0xFD;
        q.write_control(0b111); // cycle mode, enabled, enable-after-ack
        q.clock();
        q.clock();
        assert!(!q.pending);
        q.clock(); // $FF -> overflow
        assert!(q.pending);
        q.ack();
        assert!(!q.pending);
    }

    #[test]
    fn scanline_mode_is_341_over_3() {
        let mut q = VrcIrq::default();
        q.latch = 0xFE;
        q.write_control(0b010);
        let mut cycles = 0;
        while !q.pending {
            q.clock();
            cycles += 1;
        }
        // Two counter ticks: the first ~114 cycles in, the second ~228.
        assert!((226..=229).contains(&cycles), "{cycles}");
    }
}
