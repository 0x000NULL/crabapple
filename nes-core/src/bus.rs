//! The CPU's address space and the master clock.
//!
//! Every `read`/`write` is one CPU cycle. The cycle is split around the access (see `timing.rs`):
//! the master clock advances to the access point, the PPU is caught up, the access happens, then
//! the clock advances to the end of the cycle and the PPU, APU and mapper catch up again. So a
//! PPU register access lands between two specific dots, and the CPU samples /NMI and /IRQ after
//! the whole cycle.
//!
//! DMA (nesdev wiki "DMA"): OAM DMA and (from M4) DMC DMA halt the CPU on its next read cycle.
//! The halted cycles repeat the CPU's pending read as dummy reads, which is what makes DMC DMA
//! corrupt $4016/$2007 reads.

use crate::apu::Apu;
use crate::cart::Region;
use crate::cheats::Cheat;
use crate::cpu::CpuBus;
use crate::input::Controllers;
use crate::mappers::Mapper;
use crate::ppu::Ppu;
use crate::timing::Timing;

pub struct Bus {
    pub ram: [u8; 0x800],
    pub ppu: Ppu,
    pub apu: Apu,
    pub mapper: Box<dyn Mapper>,
    pub pads: Controllers,
    /// The CPU data bus's last value (what unmapped reads return).
    pub open_bus: u8,
    /// The 2A03's internal data bus: updated by every CPU read and write, but not by the DMA
    /// units' reads; a $4015 read updates only this one (AccuracyCoin "Internal Data Bus").
    pub internal_bus: u8,
    /// CPU cycles since power-on.
    pub cycles: u64,
    pub master: u64,
    pub ppu_master: u64,
    pub timing: Timing,
    oam_dma: Option<u8>,
    /// Last value written to $4016 and the value the OUT pins currently drive.
    out4016: u8,
    out_applied: u8,
    /// A DMA ran since the CPU last asked (`CpuBus::take_dma`).
    dma_ran: bool,
    /// CPU cycle of the last read of $4016 / $4017.
    pad_read_cycle: [u64; 2],
    /// Debug: log writes to $6000-$7FFF? (unused by default)
    pub region: Region,
    /// Cheats: Game Genie codes on the cartridge bus, held RAM and WRAM bytes (not part of
    /// savestates).
    pub cheats: Vec<Cheat>,
}

/// The bus's own registers, for savestates (the components it owns are saved separately).
#[cfg(feature = "savestate")]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct BusRegs {
    ram: Vec<u8>,
    open_bus: u8,
    internal_bus: u8,
    cycles: u64,
    master: u64,
    ppu_master: u64,
    oam_dma: Option<u8>,
    pad_read_cycle: [u64; 2],
    out4016: u8,
    out_applied: u8,
}

impl Bus {
    #[cfg(feature = "savestate")]
    pub(crate) fn regs(&self) -> BusRegs {
        BusRegs {
            ram: self.ram.to_vec(),
            open_bus: self.open_bus,
            internal_bus: self.internal_bus,
            cycles: self.cycles,
            master: self.master,
            ppu_master: self.ppu_master,
            oam_dma: self.oam_dma,
            pad_read_cycle: self.pad_read_cycle,
            out4016: self.out4016,
            out_applied: self.out_applied,
        }
    }

    #[cfg(feature = "savestate")]
    pub(crate) fn set_regs(&mut self, r: BusRegs) {
        self.ram.copy_from_slice(&r.ram[..0x800]);
        self.open_bus = r.open_bus;
        self.internal_bus = r.internal_bus;
        self.cycles = r.cycles;
        self.master = r.master;
        self.ppu_master = r.ppu_master;
        self.oam_dma = r.oam_dma;
        self.pad_read_cycle = r.pad_read_cycle;
        self.out4016 = r.out4016;
        self.out_applied = r.out_applied;
        self.dma_ran = false;
    }

    pub fn new(mapper: Box<dyn Mapper>, region: Region) -> Self {
        Bus {
            ram: [0; 0x800],
            ppu: Ppu::new(region),
            apu: Apu::new(region),
            mapper,
            pads: Controllers::default(),
            open_bus: 0,
            internal_bus: 0,
            cycles: 0,
            master: 0,
            ppu_master: 0,
            timing: Timing::for_region(region),
            oam_dma: None,
            pad_read_cycle: [u64::MAX - 1; 2],
            dma_ran: false,
            out4016: 0,
            out_applied: 0,
            region,
            cheats: Vec::new(),
        }
    }

    #[inline]
    fn run_ppu(&mut self) {
        // The PPU runs one master clock behind the CPU (its phase alignment at power-on).
        let target = self.master.saturating_sub(1);
        while self.ppu_master + self.timing.ppu_div <= target {
            self.ppu.tick(self.mapper.as_mut());
            self.ppu_master += self.timing.ppu_div;
        }
    }

    #[inline]
    fn begin_cycle(&mut self, read: bool) {
        self.master += if read { self.timing.read_phase } else { self.timing.write_phase };
        self.run_ppu();
        self.sync_out();
    }

    /// The 2A03's OUT pins (controller strobe) are not driven by the $4016 write itself. They
    /// latch the register at the start of every even CPU cycle (one APU-cycle phase), so a
    /// one-cycle pulse reaches the pads only when it straddles that point (AccuracyCoin
    /// "Controller Strobing" 3-4: a DEC $4016 strobes on one alignment and not the other).
    #[inline]
    fn sync_out(&mut self) {
        if self.cycles & 1 == 0 && self.out_applied != self.out4016 {
            self.out_applied = self.out4016;
            self.pads.write_strobe(self.out4016);
        }
    }

    #[inline]
    fn end_cycle(&mut self, read: bool) {
        let phase = if read { self.timing.read_phase } else { self.timing.write_phase };
        self.master += self.timing.cpu_div - phase;
        self.run_ppu();
        self.mapper.cpu_clock();
        self.apu.expansion = self.mapper.audio();
        self.apu.tick();
        self.cycles += 1;
    }

    /// One CPU read cycle without the DMA check (it also runs the halt cycles that repeat the
    /// CPU's read).
    fn cycle_read(&mut self, addr: u16) -> u8 {
        self.begin_cycle(true);
        let v = self.read_raw(addr);
        self.internal_bus = v;
        self.end_cycle(true);
        v
    }

    /// A DMA unit's read: it drives the external data bus only. The 2A03 decodes its own
    /// registers from bits 15-5 of the 6502's address (`cpu_addr`, the halted read) and bits 4-0
    /// of the DMA address, so while the 6502 sits in $4000-$401F the DMA read also activates
    /// register $4000 | (addr & $1F) (wiki "DMA"; AccuracyCoin "DMC DMA Bus Conflicts", "APU
    /// Register Activation"): $4015 runs its read side effects, and $4016/$4017 clock the pad and
    /// drive bits 0-4 over the memory byte.
    fn dma_read(&mut self, addr: u16, cpu_addr: u16) -> u8 {
        self.begin_cycle(true);
        let cpu_in = cpu_addr & 0xFFE0 == 0x4000;
        let dma_in = addr & 0xFFE0 == 0x4000;
        let v = if !cpu_in {
            // Registers inactive: a DMA aimed at $4000-$401F only sees open bus.
            if dma_in {
                self.open_bus
            } else {
                self.read_raw(addr)
            }
        } else {
            let m = if dma_in { self.open_bus } else { self.read_raw(addr) };
            match 0x4000 | (addr & 0x1F) {
                // The DMA unit gets the status; the external bus keeps the memory byte.
                0x4015 => self.apu.read_status() | (m & 0x20),
                r @ (0x4016 | 0x4017) => {
                    self.open_bus = m;
                    self.read_raw(r)
                }
                _ => m,
            }
        };
        self.end_cycle(true);
        v
    }

    fn cycle_write(&mut self, addr: u16, v: u8) {
        self.begin_cycle(false);
        self.internal_bus = v;
        self.write_raw(addr, v);
        self.end_cycle(false);
    }

    fn read_raw(&mut self, addr: u16) -> u8 {
        let v = match addr {
            0x0000..=0x1FFF if !self.cheats.is_empty() => Cheat::apply(&self.cheats, addr, self.ram[addr as usize & 0x7FF]),
            0x0000..=0x1FFF => self.ram[addr as usize & 0x7FF],
            0x2000..=0x3FFF => self.ppu.read_reg(addr, self.mapper.as_mut()),
            0x4015 => {
                // $4015 is internal to the 2A03: it does not drive the external data bus, so bit 5
                // is the internal bus's and the external bus value is not updated.
                let s = self.apu.read_status();
                return s | (self.internal_bus & 0x20);
            }
            0x4017 if self.pads.zapper.is_some() => {
                let z = self.pads.zapper.unwrap();
                let light = self.zapper_light(z);
                (if light { 0 } else { 0x08 }) | (if z.trigger { 0x10 } else { 0 }) | (self.open_bus & 0xE0)
            }
            0x4016 | 0x4017 => {
                let p = (addr - 0x4016) as usize;
                let clock = self.pad_read_cycle[p].wrapping_add(1) != self.cycles;
                self.pad_read_cycle[p] = self.cycles;
                let bit = self.pads.read(p, clock);
                bit | (self.open_bus & 0xE0)
            }
            0x4000..=0x401F => self.open_bus,
            0x6000.. if !self.cheats.is_empty() => {
                let cart = self.mapper.cpu_read(addr).unwrap_or(self.open_bus);
                Cheat::apply(&self.cheats, addr, cart)
            }
            _ => self.mapper.cpu_read(addr).unwrap_or(self.open_bus),
        };
        self.open_bus = v;
        v
    }

    fn write_raw(&mut self, addr: u16, v: u8) {
        self.open_bus = v;
        match addr {
            0x0000..=0x1FFF => self.ram[addr as usize & 0x7FF] = v,
            0x2000..=0x3FFF => {
                self.mapper.ppu_reg_write(addr & 7, v);
                self.ppu.write_reg(addr, v, self.mapper.as_mut())
            }
            0x4014 => self.oam_dma = Some(v),
            0x4016 => self.out4016 = v,
            0x4000..=0x4017 => self.apu.write(addr, v),
            0x4018..=0x401F => {}
            _ => self.mapper.cpu_write(addr, v),
        }
    }

    /// DMA engine (nesdev wiki "DMA"), entered from a CPU read cycle when OAM or DMC DMA is
    /// pending. The first cycle is the halt: it repeats the CPU's read of `pending_addr`, as do any
    /// later idle cycles. A DMC request goes halt, dummy, (alignment), then reads its byte on a get
    /// cycle; one that arrives while OAM DMA is already running takes its halt and dummy cycles
    /// alongside OAM's work. OAM alternates get (read) and put (write $2004) cycles, 256 times;
    /// a DMC fetch takes a get cycle from it and OAM then realigns. So a DMC fetch costs OAM DMA 2
    /// cycles, 1 if it halts on the second-to-last put, and 3 past the end on the last put.
    fn run_dma(&mut self, pending_addr: u16) {
        self.dma_ran = true;
        let mut oam = self.oam_dma.take().map(|p| ((p as u16) << 8, 0u16, None::<u8>));
        // DMC progress: 0 = not halted yet, 1 = halt cycle done, 2 = dummy cycle done.
        let mut dmc_stage = if self.apu.dmc.dma_request { 1u8 } else { 0 };
        // Halt cycle.
        self.cycle_read(pending_addr);
        loop {
            let dmc = self.apu.dmc.dma_request;
            if !dmc && oam.is_none() {
                break;
            }
            let get = self.cycles & 1 == 1;
            if dmc && dmc_stage == 2 && get {
                let a = self.apu.dmc.addr;
                let v = self.dma_read(a, pending_addr);
                self.apu.dmc.clock = self.cycles;
                self.apu.dmc.dma_complete(v);
                dmc_stage = 0;
                continue;
            }
            if dmc && dmc_stage < 2 {
                dmc_stage += 1;
            }
            match oam.as_mut() {
                Some((base, i, latch)) => {
                    if get {
                        let v = self.dma_read(*base | *i, pending_addr);
                        *latch = Some(v);
                    } else if let Some(v) = latch.take() {
                        self.cycle_write(0x2004, v);
                        *i += 1;
                        if *i == 256 {
                            oam = None;
                        }
                    } else {
                        // Alignment: OAM can only start (or resume) on a get cycle.
                        self.cycle_read(pending_addr);
                    }
                }
                None => {
                    self.cycle_read(pending_addr);
                }
            }
        }
    }

    /// The Zapper sees light when the aim point is bright and the beam passed it within the last
    /// few lines of this frame.
    fn zapper_light(&self, z: crate::input::Zapper) -> bool {
        if !(0..256).contains(&z.x) || !(0..240).contains(&z.y) {
            return false;
        }
        let line = self.ppu.scanline;
        let passed = line > z.y || (line == z.y && self.ppu.dot as i32 > z.x + 1);
        if !passed || line > z.y + crate::input::ZAPPER_DECAY_LINES || line >= 240 + crate::input::ZAPPER_DECAY_LINES {
            return false;
        }
        crate::input::zapper_bright(self.ppu.fb[z.y as usize * 256 + z.x as usize])
    }

    /// Side-effect-free read.
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[addr as usize & 0x7FF],
            0x2000..=0x3FFF => self.ppu.peek_reg(addr),
            0x4015 => self.apu.peek_status(),
            0x4016 | 0x4017 => self.pads.peek((addr - 0x4016) as usize) | (self.open_bus & 0xE0),
            0x4000..=0x401F => self.open_bus,
            _ => self.mapper.cpu_peek(addr).unwrap_or(self.open_bus),
        }
    }

    /// PPU position as of the end of the last CPU cycle (for traces): includes the dots the PPU
    /// has not yet been caught up on.
    pub fn ppu_position(&self) -> (i32, u32) {
        let pending = (self.master - self.ppu_master) / self.timing.ppu_div;
        let mut line = self.ppu.scanline;
        let mut dot = self.ppu.dot + pending as u32;
        while dot > 340 {
            dot -= 341;
            line += 1;
        }
        let pre = if self.region == Region::Ntsc { 261 } else { 311 };
        if line > pre {
            line -= pre + 1;
        }
        (line, dot)
    }
}

impl CpuBus for Bus {
    #[inline]
    fn read(&mut self, addr: u16) -> u8 {
        if self.apu.dmc.dma_abort {
            // An aborted DMC DMA: one halt cycle repeating this read.
            self.apu.dmc.dma_abort = false;
            self.dma_ran = true;
            self.cycle_read(addr);
        }
        if self.oam_dma.is_some() || self.apu.dmc.dma_request {
            self.run_dma(addr);
        }
        self.cycle_read(addr)
    }

    #[inline]
    fn write(&mut self, addr: u16, v: u8) {
        // A halt that meets a write cycle is delayed, and an aborted DMA then doesn't happen.
        self.apu.dmc.dma_abort = false;
        self.cycle_write(addr, v);
    }

    fn peek(&self, addr: u16) -> u8 {
        Bus::peek(self, addr)
    }

    #[inline]
    fn nmi_line(&self) -> bool {
        self.ppu.nmi_out
    }

    #[inline]
    fn irq_line(&self) -> bool {
        self.apu.irq() || self.mapper.irq()
    }

    fn take_dma(&mut self) -> bool {
        std::mem::take(&mut self.dma_ran)
    }
}

#[cfg(test)]
mod tests {
    use crate::cpu::CpuBus;
    use crate::input::Zapper;

    fn nes() -> crate::Nes {
        let mut img = b"NES\x1A\x01\x01\x00\x00\0\0\0\0\0\0\0\0".to_vec();
        img.extend(std::iter::repeat(0xEA).take(0x4000));
        img.extend(std::iter::repeat(0).take(0x2000));
        crate::Nes::new(&img, Default::default()).unwrap()
    }

    #[test]
    fn zapper_light_and_trigger() {
        let mut n = nes();
        n.set_zapper(Some(Zapper { x: 100, y: 50, trigger: true }));
        n.bus.ppu.fb[50 * 256 + 100] = 0x30; // white
        n.bus.ppu.scanline = 49;
        assert_eq!(n.bus.read(0x4017) & 0x18, 0x18, "beam not there yet: no light, trigger held");
        n.bus.ppu.scanline = 55;
        assert_eq!(n.bus.read(0x4017) & 0x18, 0x10, "light seen");
        n.bus.ppu.scanline = 80;
        assert_eq!(n.bus.read(0x4017) & 0x08, 0x08, "photodiode decayed");
        n.bus.ppu.scanline = 55;
        n.bus.ppu.fb[50 * 256 + 100] = 0x0F; // black
        assert_eq!(n.bus.read(0x4017) & 0x08, 0x08, "dark pixel");
    }
}
