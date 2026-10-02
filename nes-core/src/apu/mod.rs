//! The 2A03 APU. M0-M3 stub: register latches and silence. The full implementation (pulse x2,
//! triangle, noise, DMC with DMA, frame counter IRQ, non-linear mixer) is milestone M4.
//!
//! Contract with the bus: `tick` once per CPU cycle; `irq` is the APU's /IRQ contribution;
//! `samples` collects stereo i16 output at `sample_rate`.

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Apu {
    regs: [u8; 0x18],
    #[cfg_attr(feature = "savestate", serde(skip))]
    pub samples: Vec<[i16; 2]>,
}

impl Apu {
    pub fn new() -> Self {
        Apu::default()
    }

    pub fn tick(&mut self) {}

    pub fn write(&mut self, addr: u16, v: u8) {
        self.regs[(addr - 0x4000) as usize % 0x18] = v;
    }

    /// $4015 read.
    pub fn read_status(&mut self) -> u8 {
        0
    }

    pub fn peek_status(&self) -> u8 {
        0
    }

    pub fn irq(&self) -> bool {
        false
    }

    pub fn sample_rate(&self) -> u32 {
        48_000
    }
}
