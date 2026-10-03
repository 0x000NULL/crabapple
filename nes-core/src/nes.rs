//! The machine: CPU + bus, and the frame loop the frontend and harness drive.

use crate::bus::Bus;
use crate::cart::{Cartridge, Region};
use crate::cpu::{trace, Cpu, CpuBus};
use crate::input::Buttons;
use crate::mappers;
use crate::CoreError;

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Force a region; `None` uses the header (multi-region and unknown default to NTSC).
    pub region: Option<Region>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// VBlank started (scanline 241 dot 1): the frame buffer is complete.
    Done,
    /// The CPU executed a KIL opcode.
    Jammed,
}

pub struct Nes {
    pub cpu: Cpu,
    pub bus: Bus,
    pub region: Region,
    pub crc32: u32,
}

impl Nes {
    pub fn new(rom: &[u8], opts: Options) -> Result<Nes, CoreError> {
        let cart = Cartridge::parse(rom)?;
        let region = opts.region.or(cart.header.region).unwrap_or(Region::Ntsc);
        let crc32 = cart.crc32;
        let trainer = cart.trainer.clone();
        let mapper = mappers::build(cart)?;
        let mut bus = Bus::new(mapper, region);
        if let Some(t) = trainer {
            // Trainers load at $7000.
            for (i, b) in t.iter().enumerate() {
                bus.mapper.cpu_write(0x7000 + i as u16, *b);
            }
        }
        let mut cpu = Cpu::new();
        cpu.step(&mut bus); // reset sequence: 7 cycles, PC from $FFFC
        Ok(Nes { cpu, bus, region, crc32 })
    }

    /// Run one instruction (or interrupt / reset sequence).
    #[inline]
    pub fn step(&mut self) {
        self.cpu.step(&mut self.bus);
    }

    /// Run until VBlank starts.
    pub fn run_frame(&mut self) -> StopReason {
        self.bus.ppu.frame_done = false;
        while !self.bus.ppu.frame_done {
            if self.cpu.jammed {
                // Keep the PPU going so the picture stays live, but report it.
                while !self.bus.ppu.frame_done {
                    self.cpu.step(&mut self.bus);
                }
                return StopReason::Jammed;
            }
            self.cpu.step(&mut self.bus);
        }
        StopReason::Done
    }

    /// Run `n` CPU cycles (or slightly more, finishing the current instruction).
    pub fn run_cycles(&mut self, n: u64) {
        let end = self.bus.cycles + n;
        while self.bus.cycles < end {
            self.cpu.step(&mut self.bus);
        }
    }

    /// Press the reset button.
    pub fn reset(&mut self) {
        self.bus.ppu.reset();
        self.bus.apu.reset();
        self.cpu.request_reset();
        self.cpu.step(&mut self.bus);
    }

    /// 256x240 palette indices with emphasis in bits 6-8.
    pub fn framebuffer(&self) -> &[u16] {
        &self.bus.ppu.fb
    }

    /// Colour-subcarrier phase of the finished frame (`Ppu::video_phase`), for NTSC filters.
    pub fn video_phase(&self) -> u8 {
        self.bus.ppu.video_phase()
    }

    /// Pad `port` 0-3 (3 and 4 are read only through a Four Score).
    pub fn set_buttons(&mut self, port: usize, b: Buttons) {
        self.bus.pads.buttons[port & 3] = b;
    }

    /// Attach (true) or detach a Four Score.
    pub fn set_four_score(&mut self, on: bool) {
        self.bus.pads.four_score = on;
    }

    /// Plug a Zapper into port 2 (`None` puts the pad back).
    pub fn set_zapper(&mut self, z: Option<crate::input::Zapper>) {
        self.bus.pads.zapper = z;
    }

    /// Plug in Game Genie codes (empty: none). They outlive resets and state loads.
    pub fn set_cheats(&mut self, cheats: &[crate::Cheat]) {
        self.bus.cheats = cheats.to_vec();
    }

    pub fn drain_audio(&mut self, out: &mut Vec<[i16; 2]>) {
        out.append(&mut self.bus.apu.samples);
    }

    pub fn audio_rate(&self) -> u32 {
        self.bus.apu.sample_rate()
    }

    /// Battery RAM, if the board has any.
    pub fn save_data(&self) -> Option<Vec<u8>> {
        let b = self.bus.mapper.board();
        if b.battery && !b.prg_ram.is_empty() {
            Some(b.prg_ram.clone())
        } else {
            None
        }
    }

    pub fn load_save(&mut self, data: &[u8]) {
        let b = self.bus.mapper.board_mut();
        let n = data.len().min(b.prg_ram.len());
        b.prg_ram[..n].copy_from_slice(&data[..n]);
        b.dirty = false;
        self.bus.mapper.save_loaded();
    }

    /// True once after battery RAM changed.
    pub fn save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.bus.mapper.board_mut().dirty)
    }

    /// The current instruction as a nestest.log-format line.
    pub fn trace_line(&self) -> String {
        let (sl, dot) = self.bus.ppu_position();
        trace::trace_line(&self.bus, &self.cpu, sl, dot, self.bus.cycles)
    }

    /// Side-effect-free CPU-space read.
    pub fn peek(&self, addr: u16) -> u8 {
        CpuBus::peek(&self.bus, addr)
    }
}
