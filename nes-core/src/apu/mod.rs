//! The 2A03 APU (nesdev wiki "APU", "APU Frame Counter", "APU Mixer").
//!
//! Contract with the bus: `tick` runs once at the end of every CPU cycle, after that cycle's
//! access. Register writes and $4015 reads happen mid-cycle, before it. `irq` is the APU's /IRQ
//! (frame interrupt OR DMC interrupt). The DMC requests DMA through `dmc.dma_request`; the bus
//! performs it and calls `dmc.dma_complete`.
//!
//! Output: the non-linear mixer is evaluated every CPU cycle and box-filtered down to
//! `SAMPLE_RATE`. The result then goes through the console's analogue chain: high-pass filters
//! at 90 Hz and 440 Hz and a 14 kHz low-pass. Samples are stereo i16 with both sides equal.

pub mod channels;

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

use crate::cart::Region;
use crate::timing::Timing;
use channels::{Dmc, Noise, Pulse, Triangle};

pub const SAMPLE_RATE: u32 = 48_000;

/// Write-cycle parity (a put cycle) on which a $4015 DMC enable takes 3 cycles (else 4).
const DMC_ENABLE_PARITY: u64 = 0;

#[derive(Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Apu {
    pub pulse1: Pulse,
    pub pulse2: Pulse,
    pub triangle: Triangle,
    pub noise: Noise,
    pub dmc: Dmc,
    /// CPU cycles until a $4015 DMC enable takes effect (0 = none pending).
    dmc_enable_at: u8,
    dmc_disable: bool,
    /// $4015 channel enables (bits 0-3).
    enable_bits: u8,
    /// CPU cycles since power-on (parity selects APU cycles).
    cycle: u64,
    fc_cycle: u32,
    fc_five: bool,
    fc_inhibit: bool,
    pub frame_irq: bool,
    /// A $4015 read is waiting to acknowledge the frame interrupt.
    irq_ack: bool,
    /// /IRQ as the CPU sees it: the flags change late in a cycle and reach the CPU's IRQ input
    /// one cycle later (cpu_interrupts_v2 3-nmi_and_irq, 5-branch_delays_irq).
    irq_out: bool,
    /// A $4017 write waiting to take effect: (value, CPU cycles left).
    fc_pending: Option<(u8, u8)>,
    pal: bool,
    /// Channel mask for debugging (bit per channel: P1 P2 T N D).
    pub mute: u8,

    // Resampling and the analogue filters.
    cpu_hz: u64,
    phase: u64,
    acc: f32,
    acc_n: u32,
    hp90: Filter,
    hp440: Filter,
    lp14k: Filter,
    #[cfg_attr(feature = "savestate", serde(skip))]
    pub samples: Vec<[i16; 2]>,
    /// Expansion-audio level contributed by the cartridge this cycle (0.0 when none).
    pub expansion: f32,
}

/// One-pole filter: high-pass (`hp == true`) or low-pass.
#[derive(Clone, Default)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
struct Filter {
    a: f32,
    hp: bool,
    prev_in: f32,
    prev_out: f32,
}

impl Filter {
    fn new(cutoff: f32, rate: f32, hp: bool) -> Self {
        let dt = 1.0 / rate;
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
        let a = if hp { rc / (rc + dt) } else { dt / (rc + dt) };
        Filter { a, hp, prev_in: 0.0, prev_out: 0.0 }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = if self.hp { self.a * (self.prev_out + x - self.prev_in) } else { self.prev_out + self.a * (x - self.prev_out) };
        self.prev_in = x;
        self.prev_out = y;
        y
    }
}

impl Apu {
    pub fn new(region: Region) -> Self {
        let pal = region != Region::Ntsc;
        let rate = SAMPLE_RATE as f32;
        let t = Timing::for_region(region);
        Apu {
            pulse1: Pulse::new(false),
            pulse2: Pulse::new(true),
            triangle: Triangle::default(),
            noise: Noise::new(pal),
            dmc: Dmc::new(pal),
            dmc_enable_at: 0,
            dmc_disable: false,
            enable_bits: 0,
            cycle: 0,
            fc_cycle: 0,
            fc_five: false,
            fc_inhibit: false,
            frame_irq: false,
            irq_ack: false,
            irq_out: false,
            fc_pending: None,
            pal: region == Region::Pal,
            mute: 0,
            cpu_hz: t.master_hz / t.cpu_div,
            phase: 0,
            acc: 0.0,
            acc_n: 0,
            hp90: Filter::new(90.0, rate, true),
            hp440: Filter::new(440.0, rate, true),
            lp14k: Filter::new(14_000.0, rate, false),
            samples: Vec::with_capacity(2048),
            expansion: 0.0,
        }
    }

    /// The reset button: $4015 is cleared (all channels silenced) and $4017 is re-written with its
    /// last value; the triangle phase and DMC output level survive.
    pub fn reset(&mut self) {
        self.write(0x4015, 0);
        let v = (self.fc_five as u8) << 7 | (self.fc_inhibit as u8) << 6;
        self.write(0x4017, v);
        self.frame_irq = false;
        self.dmc.irq = false;
    }

    pub fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    pub fn irq(&self) -> bool {
        self.irq_out
    }

    pub fn write(&mut self, addr: u16, v: u8) {
        self.dmc.clock = self.cycle;
        match addr {
            0x4000..=0x4003 => {
                let en = self.enabled(0);
                self.pulse1.write(addr, v, en)
            }
            0x4004..=0x4007 => {
                let en = self.enabled(1);
                self.pulse2.write(addr, v, en)
            }
            0x4008..=0x400B => {
                let en = self.enabled(2);
                self.triangle.write(addr, v, en)
            }
            0x400C..=0x400F => {
                let en = self.enabled(3);
                self.noise.write(addr, v, en)
            }
            0x4010..=0x4013 => self.dmc.write(addr, v),
            0x4015 => {
                self.set_enable(0, v & 1 != 0);
                self.set_enable(1, v & 2 != 0);
                self.set_enable(2, v & 4 != 0);
                self.set_enable(3, v & 8 != 0);
                self.dmc.irq = false;
                if v & 0x10 == 0 {
                    // Lands at the end of this cycle, after its DMC tick: a reload that tick
                    // schedules still happens (AccuracyCoin "Explicit DMA Abort" 7).
                    self.dmc_disable = true;
                    self.dmc_enable_at = 0;
                } else {
                    // Enabling takes effect 3 or 4 cycles later, by APU-cycle parity, so a load DMA
                    // halts the CPU on the get cycle of the 2nd APU cycle after the write (wiki
                    // "DMA"; AccuracyCoin "DMA + $2002 Read"). Disabling is immediate.
                    self.dmc_enable_at = if self.cycle & 1 == DMC_ENABLE_PARITY { 3 } else { 4 };
                }
            }
            0x4017 => {
                self.fc_inhibit = v & 0x40 != 0;
                if self.fc_inhibit {
                    self.frame_irq = false;
                }
                // Takes effect 3 CPU cycles later if written on an APU cycle, else 4.
                let delay = if self.cycle & 1 == 0 { 3 } else { 4 };
                self.fc_pending = Some((v, delay));
            }
            _ => {}
        }
    }

    fn enabled(&self, ch: u8) -> bool {
        self.enable_bits & (1 << ch) != 0
    }

    fn set_enable(&mut self, ch: u8, on: bool) {
        if on {
            self.enable_bits |= 1 << ch;
        } else {
            self.enable_bits &= !(1 << ch);
            match ch {
                0 => self.pulse1.len.disable(),
                1 => self.pulse2.len.disable(),
                2 => self.triangle.len.disable(),
                _ => self.noise.len.disable(),
            }
        }
    }

    pub fn peek_status(&self) -> u8 {
        (self.pulse1.len.active() as u8)
            | (self.pulse2.len.active() as u8) << 1
            | (self.triangle.len.active() as u8) << 2
            | (self.noise.len.active() as u8) << 3
            | ((self.dmc.remaining > 0) as u8) << 4
            | (self.frame_irq as u8) << 6
            | (self.dmc.irq as u8) << 7
    }

    /// $4015 read: status, and acknowledges the frame interrupt. The acknowledge takes effect at
    /// the next put->get boundary (the start of an odd CPU cycle here, the DMA get parity), so a
    /// read on a get cycle leaves the flag set through the following put (AccuracyCoin "APU
    /// Frame Counter IRQ" 6-7).
    pub fn read_status(&mut self) -> u8 {
        let v = self.peek_status();
        self.irq_ack = true;
        v
    }

    fn quarter(&mut self) {
        self.pulse1.env.clock();
        self.pulse2.env.clock();
        self.noise.env.clock();
        self.triangle.clock_linear();
    }

    fn half(&mut self) {
        self.pulse1.len.clock();
        self.pulse2.len.clock();
        self.triangle.len.clock();
        self.noise.len.clock();
        self.pulse1.clock_sweep();
        self.pulse2.clock_sweep();
    }

    fn frame_counter(&mut self) {
        if let Some((v, d)) = self.fc_pending {
            if d <= 1 {
                self.fc_pending = None;
                self.fc_five = v & 0x80 != 0;
                self.fc_cycle = 0;
                if self.fc_five {
                    self.quarter();
                    self.half();
                }
            } else {
                self.fc_pending = Some((v, d - 1));
            }
        }
        // Step positions in CPU cycles after the sequence (re)starts (NTSC / PAL).
        let (s1, s2, s3, s4, s5) = if self.pal { (8313, 16627, 24939, 33253, 41565) } else { (7457, 14913, 22371, 29829, 37281) };
        let c = self.fc_cycle;
        if c == s1 || c == s3 {
            self.quarter();
        } else if c == s2 {
            self.quarter();
            self.half();
        } else if !self.fc_five {
            // The flag is raised on the first two of the three IRQ cycles even when interrupts
            // are inhibited, and the third settles it according to the inhibit flag; /IRQ is
            // only asserted when not inhibited (AccuracyCoin "APU Frame Counter IRQ" I-L).
            if c == s4 - 1 {
                self.frame_irq = true;
            } else if c == s4 {
                self.quarter();
                self.half();
                self.frame_irq = true;
            } else if c == s4 + 1 {
                self.frame_irq = !self.fc_inhibit;
                self.fc_cycle = 0;
            }
        } else if c == s5 {
            self.quarter();
            self.half();
        } else if c == s5 + 1 {
            self.fc_cycle = 0;
        }
        self.fc_cycle += 1;
    }

    pub fn tick(&mut self) {
        self.dmc.clock = self.cycle;
        if self.dmc_enable_at > 0 {
            self.dmc_enable_at -= 1;
            if self.dmc_enable_at == 0 {
                self.dmc.set_enabled(true);
            }
        }
        self.irq_out = (self.frame_irq && !self.fc_inhibit) || self.dmc.irq;
        // `cycle` is the cycle now ending; the acknowledge lands as the next (odd) cycle begins.
        if self.irq_ack && self.cycle & 1 == 0 {
            self.frame_irq = false;
            self.irq_ack = false;
        }
        self.frame_counter();
        if self.cycle & 1 == 1 {
            self.pulse1.clock_timer();
            self.pulse2.clock_timer();
            self.noise.clock_timer();
            self.dmc.clock_timer();
        }
        if self.dmc_disable {
            self.dmc_disable = false;
            self.dmc.set_enabled(false);
        }
        self.triangle.clock_timer();
        self.pulse1.len.commit();
        self.pulse2.len.commit();
        self.triangle.len.commit();
        self.noise.len.commit();
        self.cycle += 1;
        self.mix();
    }

    fn mix(&mut self) {
        let m = self.mute;
        let p1 = if m & 1 == 0 { self.pulse1.output() } else { 0 } as usize;
        let p2 = if m & 2 == 0 { self.pulse2.output() } else { 0 } as usize;
        let t = if m & 4 == 0 { self.triangle.output() } else { 0 } as usize;
        let n = if m & 8 == 0 { self.noise.output() } else { 0 } as usize;
        let d = if m & 16 == 0 { self.dmc.level } else { 0 } as usize;
        let out = PULSE_TABLE.get()[p1 + p2] + tnd(t, n, d) + self.expansion;
        self.acc += out;
        self.acc_n += 1;
        self.phase += SAMPLE_RATE as u64;
        if self.phase >= self.cpu_hz {
            self.phase -= self.cpu_hz;
            let x = self.acc / self.acc_n as f32;
            self.acc = 0.0;
            self.acc_n = 0;
            let y = self.lp14k.run(self.hp440.run(self.hp90.run(x)));
            let s = (y * 38_000.0).clamp(-32768.0, 32767.0) as i16;
            self.samples.push([s, s]);
        }
    }
}

/// The exact non-linear mixer formulas (nesdev "APU Mixer"). The pulse sum has 31 values and
/// is tabulated. The triangle/noise/DMC group is computed directly: the 203-entry
/// linear-sum table approximation leaves an audible residue in blargg's apu_mixer cancellation
/// tests.
struct Table<const N: usize> {
    cell: std::sync::OnceLock<[f32; N]>,
    f: fn(usize) -> f32,
}

impl<const N: usize> Table<N> {
    fn get(&self) -> &[f32; N] {
        self.cell.get_or_init(|| std::array::from_fn(self.f))
    }
}

static PULSE_TABLE: Table<31> = Table { cell: std::sync::OnceLock::new(), f: |i| if i == 0 { 0.0 } else { 95.88 / (8128.0 / i as f32 + 100.0) } };

#[inline]
fn tnd(t: usize, n: usize, d: usize) -> f32 {
    let x = t as f32 / 8227.0 + n as f32 / 12241.0 + d as f32 / 22638.0;
    if x == 0.0 {
        0.0
    } else {
        159.79 / (1.0 / x + 100.0)
    }
}
