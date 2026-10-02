//! The 2A03's 6502 core (no decimal mode), cycle by cycle.
//!
//! Contract with the bus: every call to [`CpuBus::read`] or [`CpuBus::write`] is exactly one CPU
//! cycle, including the dummy reads and writes the real chip performs. The bus advances the PPU,
//! APU and mapper inside those calls and performs DMA stalls inside `read`. Nothing else in the
//! system clocks time.
//!
//! Interrupts (nesdev wiki "CPU interrupts"): after every cycle the CPU samples the NMI edge
//! detector and the IRQ level (masked by I as it is at that moment). The decision to take an
//! interrupt after an instruction uses the samples taken at the end of its second-to-last cycle,
//! which is what produces the one-instruction delay after CLI/SEI/PLP and the branch quirk. An NMI
//! that arrives before the vector fetch of a BRK or IRQ sequence hijacks it.

mod ops;
pub mod trace;

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

pub const C: u8 = 0x01;
pub const Z: u8 = 0x02;
pub const I: u8 = 0x04;
pub const D: u8 = 0x08;
pub const B: u8 = 0x10;
pub const U: u8 = 0x20;
pub const V: u8 = 0x40;
pub const N: u8 = 0x80;

pub const NMI_VECTOR: u16 = 0xFFFA;
pub const RESET_VECTOR: u16 = 0xFFFC;
pub const IRQ_VECTOR: u16 = 0xFFFE;

/// What the CPU sees of the rest of the machine.
pub trait CpuBus {
    /// One read cycle (may first stall for DMA).
    fn read(&mut self, addr: u16) -> u8;
    /// One write cycle.
    fn write(&mut self, addr: u16, v: u8);
    /// Side-effect-free read for tracing and debugging.
    fn peek(&self, addr: u16) -> u8;
    /// /NMI asserted (active) right now.
    fn nmi_line(&self) -> bool {
        false
    }
    /// /IRQ asserted (active) right now.
    fn irq_line(&self) -> bool {
        false
    }
    /// A DMA stalled the CPU since the last call (cleared by the call).
    fn take_dma(&mut self) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    /// Executed a KIL/JAM opcode; only reset recovers.
    pub jammed: bool,
    pub instr_count: u64,
    // Interrupt sampling (see the module comment).
    prev_nmi_line: bool,
    need_nmi: bool,
    prev_need_nmi: bool,
    run_irq: bool,
    prev_run_irq: bool,
    /// Decided at the end of the last instruction: run an interrupt sequence next.
    pending_int: bool,
    /// Set by the reset line; the next `step` runs the reset sequence.
    pending_reset: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    /// Power-on state. Call [`Cpu::reset`] (or let the first `step` do it) to fetch the vector.
    pub fn new() -> Self {
        Cpu {
            a: 0,
            x: 0,
            y: 0,
            s: 0,
            p: I | U,
            pc: 0,
            jammed: false,
            instr_count: 0,
            prev_nmi_line: false,
            need_nmi: false,
            prev_need_nmi: false,
            run_irq: false,
            prev_run_irq: false,
            pending_int: false,
            pending_reset: true,
        }
    }

    /// A CPU that starts executing at `pc` immediately (no reset sequence): for test vectors.
    pub fn at(pc: u16) -> Self {
        Cpu { pc, pending_reset: false, ..Cpu::new() }
    }

    /// Request a reset; the sequence (7 cycles) runs on the next `step`.
    pub fn request_reset(&mut self) {
        self.pending_reset = true;
    }

    /// Run one instruction, one interrupt sequence, or one reset sequence.
    pub fn step(&mut self, bus: &mut impl CpuBus) {
        if self.pending_reset {
            self.pending_reset = false;
            self.reset_sequence(bus);
            return;
        }
        if self.jammed {
            // The bus keeps cycling on a jammed 6502 (it re-reads $FFFF); keep time moving.
            self.rd(bus, 0xFFFF);
            return;
        }
        if self.pending_int {
            self.pending_int = false;
            self.interrupt_sequence(bus, false);
            return;
        }
        let op = self.fetch(bus);
        self.execute(op, bus);
        self.instr_count += 1;
        self.pending_int = self.prev_need_nmi || self.prev_run_irq;
    }

    // ---- cycle primitives -------------------------------------------------------------------

    #[inline]
    fn sample(&mut self, bus: &impl CpuBus) {
        self.prev_need_nmi = self.need_nmi;
        let nmi = bus.nmi_line();
        if nmi && !self.prev_nmi_line {
            self.need_nmi = true;
        }
        self.prev_nmi_line = nmi;
        self.prev_run_irq = self.run_irq;
        self.run_irq = bus.irq_line() && self.p & I == 0;
    }

    #[inline]
    pub(crate) fn rd(&mut self, bus: &mut impl CpuBus, addr: u16) -> u8 {
        let v = bus.read(addr);
        self.sample(bus);
        v
    }

    #[inline]
    pub(crate) fn wr(&mut self, bus: &mut impl CpuBus, addr: u16, v: u8) {
        bus.write(addr, v);
        self.sample(bus);
    }

    #[inline]
    pub(crate) fn fetch(&mut self, bus: &mut impl CpuBus) -> u8 {
        let v = self.rd(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    #[inline]
    pub(crate) fn push(&mut self, bus: &mut impl CpuBus, v: u8) {
        self.wr(bus, 0x100 | self.s as u16, v);
        self.s = self.s.wrapping_sub(1);
    }

    #[inline]
    pub(crate) fn pull(&mut self, bus: &mut impl CpuBus) -> u8 {
        self.s = self.s.wrapping_add(1);
        self.rd(bus, 0x100 | self.s as u16)
    }

    #[inline]
    pub(crate) fn set_nz(&mut self, v: u8) {
        self.p = (self.p & !(N | Z)) | (v & N) | if v == 0 { Z } else { 0 };
    }

    #[inline]
    pub(crate) fn flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f
        } else {
            self.p &= !f
        }
    }

    // ---- sequences --------------------------------------------------------------------------

    fn reset_sequence(&mut self, bus: &mut impl CpuBus) {
        // Same shape as an interrupt, but the three stack cycles are reads (writes suppressed).
        self.rd(bus, self.pc);
        self.rd(bus, self.pc);
        for _ in 0..3 {
            self.rd(bus, 0x100 | self.s as u16);
            self.s = self.s.wrapping_sub(1);
        }
        self.p |= I;
        let lo = self.rd(bus, RESET_VECTOR) as u16;
        let hi = self.rd(bus, RESET_VECTOR + 1) as u16;
        self.pc = hi << 8 | lo;
        self.jammed = false;
        self.need_nmi = false;
        self.prev_need_nmi = false;
        self.pending_int = false;
    }

    /// Hardware interrupt (`brk == false`) or BRK (opcode already fetched). The vector is chosen
    /// after the status push, so an NMI that has been detected by then hijacks an IRQ or BRK.
    pub(crate) fn interrupt_sequence(&mut self, bus: &mut impl CpuBus, brk: bool) {
        if brk {
            self.fetch(bus); // padding byte
        } else {
            self.rd(bus, self.pc);
            self.rd(bus, self.pc);
        }
        self.push(bus, (self.pc >> 8) as u8);
        self.push(bus, self.pc as u8);
        let vector = if self.need_nmi {
            self.need_nmi = false;
            NMI_VECTOR
        } else {
            IRQ_VECTOR
        };
        self.push(bus, self.p | U | if brk { B } else { 0 });
        self.p |= I;
        let lo = self.rd(bus, vector) as u16;
        let hi = self.rd(bus, vector + 1) as u16;
        self.pc = hi << 8 | lo;
        // The first instruction of the handler always runs before another interrupt is taken.
        self.prev_need_nmi = false;
        self.prev_run_irq = false;
    }

    /// For the branch quirk: snapshot / restore the poll result.
    #[inline]
    pub(crate) fn poll_state(&self) -> (bool, bool) {
        (self.prev_need_nmi, self.prev_run_irq)
    }

    #[inline]
    pub(crate) fn restore_poll(&mut self, s: (bool, bool)) {
        self.prev_need_nmi = s.0;
        self.prev_run_irq = s.1;
    }
}

#[cfg(test)]
mod tests;
