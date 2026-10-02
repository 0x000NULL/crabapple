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
}

/// The bus's own registers, for savestates (the components it owns are saved separately).
#[cfg(feature = "savestate")]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct BusRegs {
    ram: Vec<u8>,
    open_bus: u8,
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

    /// One read cycle without the DMA check.
    fn cycle_read(&mut self, addr: u16) -> u8 {
        self.begin_cycle(true);
        let v = self.read_raw(addr);
        self.end_cycle(true);
        v
    }

    fn cycle_write(&mut self, addr: u16, v: u8) {
        self.begin_cycle(false);
        self.write_raw(addr, v);
        self.end_cycle(false);
    }

    fn read_raw(&mut self, addr: u16) -> u8 {
        let v = match addr {
            0x0000..=0x1FFF => self.ram[addr as usize & 0x7FF],
            0x2000..=0x3FFF => self.ppu.read_reg(addr, self.mapper.as_mut()),
            0x4015 => {
                // $4015 is internal to the 2A03: it does not drive the external data bus, so bit 5
                // reads as open bus and the bus value is not updated.
                let s = self.apu.read_status();
                return s | (self.open_bus & 0x20);
            }
            0x4016 | 0x4017 => {
                let p = (addr - 0x4016) as usize;
                let clock = self.pad_read_cycle[p].wrapping_add(1) != self.cycles;
                self.pad_read_cycle[p] = self.cycles;
                let bit = self.pads.read(p, clock);
                bit | (self.open_bus & 0xE0)
            }
            0x4000..=0x401F => self.open_bus,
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
    /// later idle cycles. DMC needs one cycle after the halt (its dummy cycle) and then reads its
    /// byte on a get cycle. OAM alternates get (read) and put (write $2004) cycles, 256 times.
    /// A DMC fetch during OAM DMA takes a get cycle from it; OAM then realigns.
    fn run_dma(&mut self, pending_addr: u16) {
        self.dma_ran = true;
        let mut oam = self.oam_dma.take().map(|p| ((p as u16) << 8, 0u16, None::<u8>));
        // Halt cycle.
        self.cycle_read(pending_addr);
        let mut dmc_dummy_done = false;
        loop {
            let dmc = self.apu.dmc.dma_request;
            if !dmc && oam.is_none() {
                break;
            }
            let get = self.cycles & 1 == 1;
            if dmc && dmc_dummy_done && get {
                let a = self.apu.dmc.addr;
                let v = self.cycle_read(a);
                self.apu.dmc.dma_complete(v);
                dmc_dummy_done = false;
                continue;
            }
            if dmc {
                dmc_dummy_done = true;
            }
            match oam.as_mut() {
                Some((base, i, latch)) => {
                    if get {
                        let v = self.cycle_read(*base | *i);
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
        if self.oam_dma.is_some() || self.apu.dmc.dma_request {
            self.run_dma(addr);
        }
        self.cycle_read(addr)
    }

    #[inline]
    fn write(&mut self, addr: u16, v: u8) {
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
