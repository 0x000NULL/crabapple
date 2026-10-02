//! Master-clock ratios per region (nesdev wiki "Cycle reference chart").
//!
//! NTSC: master 21.477272 MHz, CPU /12, PPU /4 (3 dots per CPU cycle).
//! PAL:  master 26.601712 MHz, CPU /16, PPU /5 (3.2 dots per CPU cycle).
//! Dendy: master 26.601712 MHz, CPU /15, PPU /5 (3 dots per CPU cycle, PAL frame).
//!
//! Within a CPU cycle the bus splits the master clocks around the access: a read latches data
//! late in the cycle and a write drives it early (M2 phases), so the PPU is caught up to
//! slightly different points for reads and writes. See `Bus::begin_cycle`.

use crate::cart::Region;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "savestate", derive(serde::Serialize, serde::Deserialize))]
pub struct Timing {
    pub master_hz: u64,
    pub cpu_div: u64,
    pub ppu_div: u64,
    /// Master clocks from cycle start to the data access, for reads and writes.
    pub read_phase: u64,
    pub write_phase: u64,
}

impl Timing {
    pub fn for_region(r: Region) -> Timing {
        match r {
            Region::Ntsc => Timing { master_hz: 21_477_272, cpu_div: 12, ppu_div: 4, read_phase: 5, write_phase: 7 },
            Region::Pal => Timing { master_hz: 26_601_712, cpu_div: 16, ppu_div: 5, read_phase: 7, write_phase: 9 },
            Region::Dendy => Timing { master_hz: 26_601_712, cpu_div: 15, ppu_div: 5, read_phase: 7, write_phase: 8 },
        }
    }

    pub fn cpu_hz(&self) -> f64 {
        self.master_hz as f64 / self.cpu_div as f64
    }

    /// Frames per second (PPU dots per frame, ignoring the NTSC odd-frame skip's half dot).
    pub fn fps(&self, r: Region) -> f64 {
        let lines = if r == Region::Ntsc { 262.0 } else { 312.0 };
        let dots = if r == Region::Ntsc { 341.0 * lines - 0.5 } else { 341.0 * lines };
        self.master_hz as f64 / self.ppu_div as f64 / dots
    }
}
