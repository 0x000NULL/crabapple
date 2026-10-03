//! The five APU channels and their shared units (envelope, length counter, sweep), after the
//! nesdev wiki pages "APU Pulse", "APU Triangle", "APU Noise", "APU DMC", "APU Envelope",
//! "APU Length Counter" and "APU Sweep".

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

pub const LENGTH_TABLE: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16, 28, 32, 30,
];

const DUTY: [[u8; 8]; 4] = [[0, 1, 0, 0, 0, 0, 0, 0], [0, 1, 1, 0, 0, 0, 0, 0], [0, 1, 1, 1, 1, 0, 0, 0], [1, 0, 0, 1, 1, 1, 1, 1]];

const TRIANGLE: [u8; 32] = [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

pub const NOISE_NTSC: [u16; 16] = [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068];
pub const NOISE_PAL: [u16; 16] = [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778];
pub const DMC_NTSC: [u16; 16] = [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54];
pub const DMC_PAL: [u16; 16] = [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50];

#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Envelope {
    pub start: bool,
    pub looping: bool,
    pub constant: bool,
    pub volume: u8,
    divider: u8,
    decay: u8,
}

impl Envelope {
    pub fn write(&mut self, v: u8) {
        self.looping = v & 0x20 != 0;
        self.constant = v & 0x10 != 0;
        self.volume = v & 0x0F;
    }

    pub fn clock(&mut self) {
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = self.volume;
        } else if self.divider == 0 {
            self.divider = self.volume;
            if self.decay > 0 {
                self.decay -= 1;
            } else if self.looping {
                self.decay = 15;
            }
        } else {
            self.divider -= 1;
        }
    }

    pub fn output(&self) -> u8 {
        if self.constant {
            self.volume
        } else {
            self.decay
        }
    }
}

/// Length counter with the halt flag. Register writes are buffered and applied after the cycle's
/// half-frame clock (`commit`). A halt write therefore does not affect a clock in the same cycle,
/// and a reload in the same cycle as a clock of a non-zero counter is dropped (blargg apu_test
/// len_halt_timing / len_reload_timing).
#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Length {
    pub counter: u8,
    pub halt: bool,
    new_halt: bool,
    reload: Option<u8>,
    /// Counter value seen by a clock in this cycle, if one happened.
    clocked: Option<u8>,
}

impl Length {
    pub fn set_halt(&mut self, h: bool) {
        self.new_halt = h;
    }

    pub fn load(&mut self, enabled: bool, index: u8) {
        if enabled {
            self.reload = Some(LENGTH_TABLE[(index >> 3) as usize]);
        }
    }

    pub fn clock(&mut self) {
        self.clocked = Some(self.counter);
        if self.counter > 0 && !self.halt {
            self.counter -= 1;
        }
    }

    /// End of cycle: apply buffered writes.
    pub fn commit(&mut self) {
        if let Some(r) = self.reload.take() {
            if !matches!(self.clocked, Some(c) if c > 0) {
                self.counter = r;
            }
        }
        self.clocked = None;
        self.halt = self.new_halt;
    }

    pub fn disable(&mut self) {
        self.counter = 0;
        self.reload = None;
    }

    pub fn active(&self) -> bool {
        self.counter > 0
    }
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Pulse {
    pub env: Envelope,
    pub len: Length,
    duty: u8,
    step: u8,
    pub period: u16,
    timer: u16,
    sweep_enabled: bool,
    sweep_period: u8,
    sweep_negate: bool,
    sweep_shift: u8,
    sweep_reload: bool,
    sweep_divider: u8,
    /// Pulse 1 negates with ones' complement (subtracts one more).
    second: bool,
}

impl Pulse {
    pub fn new(second: bool) -> Self {
        Pulse { second, ..Default::default() }
    }

    pub fn write(&mut self, reg: u16, v: u8, enabled: bool) {
        match reg & 3 {
            0 => {
                self.duty = v >> 6;
                self.len.set_halt(v & 0x20 != 0);
                self.env.write(v);
            }
            1 => {
                self.sweep_enabled = v & 0x80 != 0;
                self.sweep_period = (v >> 4) & 7;
                self.sweep_negate = v & 0x08 != 0;
                self.sweep_shift = v & 7;
                self.sweep_reload = true;
            }
            2 => self.period = (self.period & 0x700) | v as u16,
            _ => {
                self.period = (self.period & 0xFF) | ((v as u16 & 7) << 8);
                self.len.load(enabled, v);
                self.step = 0;
                self.env.start = true;
            }
        }
    }

    fn target(&self) -> u16 {
        let change = self.period >> self.sweep_shift;
        if self.sweep_negate {
            let sub = if self.second { change } else { change + 1 };
            self.period.saturating_sub(sub)
        } else {
            self.period + change
        }
    }

    fn muted(&self) -> bool {
        self.period < 8 || (!self.sweep_negate && self.target() > 0x7FF)
    }

    /// Every APU cycle (two CPU cycles).
    pub fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.step = (self.step + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }

    pub fn clock_sweep(&mut self) {
        if self.sweep_divider == 0 && self.sweep_enabled && self.sweep_shift > 0 && !self.muted() {
            self.period = self.target();
        }
        if self.sweep_divider == 0 || self.sweep_reload {
            self.sweep_divider = self.sweep_period;
            self.sweep_reload = false;
        } else {
            self.sweep_divider -= 1;
        }
    }

    pub fn output(&self) -> u8 {
        if !self.len.active() || self.muted() || DUTY[self.duty as usize][self.step as usize] == 0 {
            0
        } else {
            self.env.output()
        }
    }
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Triangle {
    pub len: Length,
    control: bool,
    linear_reload_value: u8,
    linear: u8,
    linear_reload: bool,
    period: u16,
    timer: u16,
    step: u8,
}

impl Triangle {
    pub fn write(&mut self, reg: u16, v: u8, enabled: bool) {
        match reg & 3 {
            0 => {
                self.control = v & 0x80 != 0;
                self.len.set_halt(self.control);
                self.linear_reload_value = v & 0x7F;
            }
            2 => self.period = (self.period & 0x700) | v as u16,
            3 => {
                self.period = (self.period & 0xFF) | ((v as u16 & 7) << 8);
                self.len.load(enabled, v);
                self.linear_reload = true;
            }
            _ => {}
        }
    }

    /// Every CPU cycle.
    pub fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            if self.len.active() && self.linear > 0 {
                self.step = (self.step + 1) & 31;
            }
        } else {
            self.timer -= 1;
        }
    }

    pub fn clock_linear(&mut self) {
        if self.linear_reload {
            self.linear = self.linear_reload_value;
        } else if self.linear > 0 {
            self.linear -= 1;
        }
        if !self.control {
            self.linear_reload = false;
        }
    }

    pub fn output(&self) -> u8 {
        TRIANGLE[self.step as usize]
    }
}

#[derive(Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Noise {
    pub env: Envelope,
    pub len: Length,
    mode: bool,
    period: u16,
    timer: u16,
    lfsr: u16,
    pal: bool,
}

impl Noise {
    pub fn new(pal: bool) -> Self {
        Noise { env: Envelope::default(), len: Length::default(), mode: false, period: NOISE_NTSC[0], timer: 0, lfsr: 1, pal }
    }

    pub fn write(&mut self, reg: u16, v: u8, enabled: bool) {
        match reg & 3 {
            0 => {
                self.len.set_halt(v & 0x20 != 0);
                self.env.write(v);
            }
            2 => {
                self.mode = v & 0x80 != 0;
                let t = if self.pal { &NOISE_PAL } else { &NOISE_NTSC };
                self.period = t[(v & 0x0F) as usize];
            }
            3 => {
                self.len.load(enabled, v);
                self.env.start = true;
            }
            _ => {}
        }
    }

    /// Every APU cycle (two CPU cycles); the period table is in CPU cycles, all even.
    pub fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period / 2 - 1;
            let tap = if self.mode { 6 } else { 1 };
            let fb = (self.lfsr ^ (self.lfsr >> tap)) & 1;
            self.lfsr = (self.lfsr >> 1) | (fb << 14);
        } else {
            self.timer -= 1;
        }
    }

    pub fn output(&self) -> u8 {
        if !self.len.active() || self.lfsr & 1 != 0 {
            0
        } else {
            self.env.output()
        }
    }
}

/// CPU cycles between a DMC stop and the reload point (the timer tick that would request the
/// next byte) for which the reload DMA starts and aborts.
const ABORT_WINDOW: std::ops::RangeInclusive<u64> = 1..=2;

/// The delta-modulation channel. Its memory reader does not fetch bytes itself: it raises
/// `dma_request`, and the bus performs the DMA (stealing CPU cycles) and calls `dma_complete`.
#[derive(Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Dmc {
    pub irq_enable: bool,
    pub irq: bool,
    looping: bool,
    period: u16,
    timer: u16,
    pub level: u8,
    sample_addr: u16,
    sample_len: u16,
    pub addr: u16,
    pub remaining: u16,
    buffer: Option<u8>,
    shift: u8,
    bits: u8,
    silence: bool,
    pub dma_request: bool,
    /// A reload DMA that playback stopped just before: the CPU is halted for one cycle and the
    /// DMA aborts (wiki "DMA", explicit and implicit stops). The bus clears it on the next cycle.
    pub dma_abort: bool,
    /// The APU cycle now running (kept by the APU) and the one in which playback last stopped.
    pub clock: u64,
    stopped_at: Option<u64>,
    pal: bool,
}

impl Dmc {
    pub fn new(pal: bool) -> Self {
        Dmc {
            irq_enable: false,
            irq: false,
            looping: false,
            period: if pal { DMC_PAL[0] } else { DMC_NTSC[0] },
            timer: 0,
            level: 0,
            sample_addr: 0xC000,
            sample_len: 1,
            addr: 0xC000,
            remaining: 0,
            buffer: None,
            shift: 0,
            bits: 8,
            silence: true,
            dma_request: false,
            dma_abort: false,
            clock: 0,
            stopped_at: None,
            pal,
        }
    }

    pub fn write(&mut self, reg: u16, v: u8) {
        match reg & 3 {
            0 => {
                self.irq_enable = v & 0x80 != 0;
                if !self.irq_enable {
                    self.irq = false;
                }
                self.looping = v & 0x40 != 0;
                let t = if self.pal { &DMC_PAL } else { &DMC_NTSC };
                self.period = t[(v & 0x0F) as usize];
            }
            1 => self.level = v & 0x7F,
            2 => self.sample_addr = 0xC000 | (v as u16) << 6,
            _ => self.sample_len = (v as u16) << 4 | 1,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        if !on {
            if self.remaining > 0 {
                self.stopped_at = Some(self.clock);
            }
            // A DMA already scheduled still runs (AccuracyCoin "Explicit DMA Abort" 6-7).
            self.remaining = 0;
        } else if self.remaining == 0 {
            self.addr = self.sample_addr;
            self.remaining = self.sample_len;
            if self.buffer.is_none() {
                self.dma_request = true;
            }
        }
    }

    /// The bus fetched the requested byte.
    pub fn dma_complete(&mut self, v: u8) {
        self.dma_request = false;
        self.buffer = Some(v);
        self.addr = if self.addr == 0xFFFF { 0x8000 } else { self.addr + 1 };
        if self.remaining == 0 {
            // playback was stopped while this DMA was already scheduled
            return;
        }
        self.remaining -= 1;
        if self.remaining == 0 {
            if self.looping {
                self.addr = self.sample_addr;
                self.remaining = self.sample_len;
            } else {
                self.stopped_at = Some(self.clock);
                if self.irq_enable {
                    self.irq = true;
                }
            }
        }
    }

    /// Every APU cycle (two CPU cycles); the rate table is in CPU cycles, all even. Clocking on
    /// APU cycles keeps DMC DMA requests on a fixed CPU-cycle parity, as on hardware.
    pub fn clock_timer(&mut self) {
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period / 2 - 1;
        if !self.silence {
            if self.shift & 1 != 0 {
                if self.level <= 125 {
                    self.level += 2;
                }
            } else if self.level >= 2 {
                self.level -= 2;
            }
        }
        self.shift >>= 1;
        self.bits -= 1;
        if self.bits == 0 {
            self.bits = 8;
            match self.buffer.take() {
                Some(b) => {
                    self.silence = false;
                    self.shift = b;
                    if self.remaining > 0 {
                        self.dma_request = true;
                    } else if self.stopped_at.is_some_and(|c| ABORT_WINDOW.contains(&self.clock.wrapping_sub(c))) {
                        // Stopped in the APU cycle before this reload would schedule: the DMA
                        // still starts and is aborted after one cycle.
                        self.dma_abort = true;
                    }
                }
                None => self.silence = true,
            }
        }
    }
}
