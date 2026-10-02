//! Opcode execution. Each addressing mode performs the exact bus cycles of the real 6502,
//! including dummy reads (indexed page-cross, implied operand fetch, stack peeks) and the dummy
//! write of read-modify-write instructions.

use super::{CpuBus, Cpu, B, C, D, I, N, U, V, Z};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Imm,
    Zp,
    Zpx,
    Zpy,
    Abs,
    Absx,
    Absy,
    Indx,
    Indy,
}

/// Whether an indexed mode always performs the extra (dummy) cycle, or only on a page cross.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

impl Cpu {
    /// Resolve the effective address. Every cycle up to (not including) the final data access.
    fn ea(&mut self, bus: &mut impl CpuBus, mode: Mode, acc: Access) -> u16 {
        match mode {
            Mode::Imm => {
                let a = self.pc;
                self.pc = self.pc.wrapping_add(1);
                a
            }
            Mode::Zp => self.fetch(bus) as u16,
            Mode::Zpx | Mode::Zpy => {
                let base = self.fetch(bus);
                self.rd(bus, base as u16);
                let idx = if mode == Mode::Zpx { self.x } else { self.y };
                base.wrapping_add(idx) as u16
            }
            Mode::Abs => {
                let lo = self.fetch(bus) as u16;
                let hi = self.fetch(bus) as u16;
                hi << 8 | lo
            }
            Mode::Absx | Mode::Absy => {
                let lo = self.fetch(bus) as u16;
                let hi = self.fetch(bus) as u16;
                let idx = if mode == Mode::Absx { self.x } else { self.y };
                self.indexed(bus, hi << 8 | lo, idx, acc)
            }
            Mode::Indx => {
                let p = self.fetch(bus);
                self.rd(bus, p as u16);
                let p = p.wrapping_add(self.x);
                let lo = self.rd(bus, p as u16) as u16;
                let hi = self.rd(bus, p.wrapping_add(1) as u16) as u16;
                hi << 8 | lo
            }
            Mode::Indy => {
                let p = self.fetch(bus);
                let lo = self.rd(bus, p as u16) as u16;
                let hi = self.rd(bus, p.wrapping_add(1) as u16) as u16;
                self.indexed(bus, hi << 8 | lo, self.y, acc)
            }
        }
    }

    /// base + idx, with the dummy read at the un-carried address.
    #[inline]
    fn indexed(&mut self, bus: &mut impl CpuBus, base: u16, idx: u8, acc: Access) -> u16 {
        let ea = base.wrapping_add(idx as u16);
        let crossed = (base ^ ea) & 0xFF00 != 0;
        if crossed || acc == Access::Write {
            self.rd(bus, (base & 0xFF00) | (ea & 0x00FF));
        }
        ea
    }

    #[inline]
    fn read_op(&mut self, bus: &mut impl CpuBus, mode: Mode) -> u8 {
        let a = self.ea(bus, mode, Access::Read);
        self.rd(bus, a)
    }

    #[inline]
    fn write_op(&mut self, bus: &mut impl CpuBus, mode: Mode, v: u8) {
        let a = self.ea(bus, mode, Access::Write);
        self.wr(bus, a, v);
    }

    /// Read-modify-write: read, write the old value back (dummy), write the new value.
    #[inline]
    fn rmw(&mut self, bus: &mut impl CpuBus, mode: Mode, f: fn(&mut Cpu, u8) -> u8) -> u8 {
        let a = self.ea(bus, mode, Access::Write);
        let v = self.rd(bus, a);
        self.wr(bus, a, v);
        let r = f(self, v);
        self.wr(bus, a, r);
        r
    }

    /// Implied / accumulator instructions: the second cycle re-reads the next opcode byte.
    #[inline]
    fn implied(&mut self, bus: &mut impl CpuBus) {
        self.rd(bus, self.pc);
    }

    // ---- ALU --------------------------------------------------------------------------------

    fn adc(&mut self, v: u8) {
        let sum = self.a as u16 + v as u16 + (self.p & C) as u16;
        let r = sum as u8;
        self.flag(C, sum > 0xFF);
        self.flag(V, (!(self.a ^ v) & (self.a ^ r) & 0x80) != 0);
        self.a = r;
        self.set_nz(r);
    }

    fn sbc(&mut self, v: u8) {
        self.adc(!v);
    }

    fn cmp(&mut self, reg: u8, v: u8) {
        let r = reg.wrapping_sub(v);
        self.flag(C, reg >= v);
        self.set_nz(r);
    }

    fn bit(&mut self, v: u8) {
        self.flag(Z, self.a & v == 0);
        self.p = (self.p & !(N | V)) | (v & (N | V));
    }

    fn asl(&mut self, v: u8) -> u8 {
        self.flag(C, v & 0x80 != 0);
        let r = v << 1;
        self.set_nz(r);
        r
    }

    fn lsr(&mut self, v: u8) -> u8 {
        self.flag(C, v & 1 != 0);
        let r = v >> 1;
        self.set_nz(r);
        r
    }

    fn rol(&mut self, v: u8) -> u8 {
        let c = self.p & C;
        self.flag(C, v & 0x80 != 0);
        let r = v << 1 | c;
        self.set_nz(r);
        r
    }

    fn ror(&mut self, v: u8) -> u8 {
        let c = self.p & C;
        self.flag(C, v & 1 != 0);
        let r = v >> 1 | c << 7;
        self.set_nz(r);
        r
    }

    fn inc(&mut self, v: u8) -> u8 {
        let r = v.wrapping_add(1);
        self.set_nz(r);
        r
    }

    fn dec(&mut self, v: u8) -> u8 {
        let r = v.wrapping_sub(1);
        self.set_nz(r);
        r
    }

    // Unofficial RMW combos: shift/inc/dec memory, then an ALU op with A.
    fn slo(&mut self, v: u8) -> u8 {
        let r = self.asl(v);
        self.a |= r;
        self.set_nz(self.a);
        r
    }
    fn rla(&mut self, v: u8) -> u8 {
        let r = self.rol(v);
        self.a &= r;
        self.set_nz(self.a);
        r
    }
    fn sre(&mut self, v: u8) -> u8 {
        let r = self.lsr(v);
        self.a ^= r;
        self.set_nz(self.a);
        r
    }
    fn rra(&mut self, v: u8) -> u8 {
        let r = self.ror(v);
        self.adc(r);
        r
    }
    fn dcp(&mut self, v: u8) -> u8 {
        let r = v.wrapping_sub(1);
        self.cmp(self.a, r);
        r
    }
    fn isc(&mut self, v: u8) -> u8 {
        let r = v.wrapping_add(1);
        self.sbc(r);
        r
    }

    // ---- control flow -----------------------------------------------------------------------

    fn branch(&mut self, bus: &mut impl CpuBus, cond: bool) {
        let off = self.fetch(bus) as i8;
        if !cond {
            return;
        }
        // Interrupts were polled before the operand fetch; a taken branch that does not cross a
        // page does not poll again on its extra cycle.
        // A page-crossing branch polls again before its last cycle; an interrupt seen by either
        // poll is taken, even if the line has dropped by the second (AccuracyCoin "Interrupt
        // Flag Latency" E).
        let polled = self.poll_state();
        self.rd(bus, self.pc);
        let target = self.pc.wrapping_add(off as u16);
        if (target ^ self.pc) & 0xFF00 != 0 {
            self.rd(bus, (self.pc & 0xFF00) | (target & 0x00FF));
            let last = self.poll_state();
            self.restore_poll((last.0 || polled.0, last.1 || polled.1));
        } else {
            self.restore_poll(polled);
        }
        self.pc = target;
    }

    /// SHA/SHX/SHY/TAS: store `v & (H+1)`, where H is the high byte of the base address. On a page
    /// cross the high byte of the address is replaced by the stored value. If a DMA stalls the CPU
    /// on the cycle before the write, H is no longer on the internal bus and the plain register
    /// value is stored (AccuracyCoin "SH*" error 7).
    fn unstable_store(&mut self, bus: &mut impl CpuBus, base: u16, idx: u8, v: u8) {
        let ea = base.wrapping_add(idx as u16);
        bus.take_dma();
        self.rd(bus, (base & 0xFF00) | (ea & 0x00FF));
        if bus.take_dma() {
            self.wr(bus, ea, v);
            return;
        }
        let hi = (base >> 8) as u8;
        let val = v & hi.wrapping_add(1);
        let addr = if (base ^ ea) & 0xFF00 != 0 { (val as u16) << 8 | (ea & 0xFF) } else { ea };
        self.wr(bus, addr, val);
    }

    fn abs_base(&mut self, bus: &mut impl CpuBus) -> u16 {
        let lo = self.fetch(bus) as u16;
        let hi = self.fetch(bus) as u16;
        hi << 8 | lo
    }

    fn indy_base(&mut self, bus: &mut impl CpuBus) -> u16 {
        let p = self.fetch(bus);
        let lo = self.rd(bus, p as u16) as u16;
        let hi = self.rd(bus, p.wrapping_add(1) as u16) as u16;
        hi << 8 | lo
    }

    pub(crate) fn execute(&mut self, op: u8, bus: &mut impl CpuBus) {
        use Mode::*;
        match op {
            // ---- loads / stores ----
            0xA9 | 0xA5 | 0xB5 | 0xAD | 0xBD | 0xB9 | 0xA1 | 0xB1 => {
                self.a = self.read_op(bus, read_mode(op));
                self.set_nz(self.a);
            }
            0xA2 => {
                self.x = self.read_op(bus, Imm);
                self.set_nz(self.x)
            }
            0xA6 => {
                self.x = self.read_op(bus, Zp);
                self.set_nz(self.x)
            }
            0xB6 => {
                self.x = self.read_op(bus, Zpy);
                self.set_nz(self.x)
            }
            0xAE => {
                self.x = self.read_op(bus, Abs);
                self.set_nz(self.x)
            }
            0xBE => {
                self.x = self.read_op(bus, Absy);
                self.set_nz(self.x)
            }
            0xA0 => {
                self.y = self.read_op(bus, Imm);
                self.set_nz(self.y)
            }
            0xA4 => {
                self.y = self.read_op(bus, Zp);
                self.set_nz(self.y)
            }
            0xB4 => {
                self.y = self.read_op(bus, Zpx);
                self.set_nz(self.y)
            }
            0xAC => {
                self.y = self.read_op(bus, Abs);
                self.set_nz(self.y)
            }
            0xBC => {
                self.y = self.read_op(bus, Absx);
                self.set_nz(self.y)
            }
            0x85 | 0x95 | 0x8D | 0x9D | 0x99 | 0x81 | 0x91 => self.write_op(bus, read_mode(op), self.a),
            0x86 => self.write_op(bus, Zp, self.x),
            0x96 => self.write_op(bus, Zpy, self.x),
            0x8E => self.write_op(bus, Abs, self.x),
            0x84 => self.write_op(bus, Zp, self.y),
            0x94 => self.write_op(bus, Zpx, self.y),
            0x8C => self.write_op(bus, Abs, self.y),

            // ---- ALU (the standard 8-mode group: op & 0x1F selects the mode) ----
            0x09 | 0x05 | 0x15 | 0x0D | 0x1D | 0x19 | 0x01 | 0x11 => {
                self.a |= self.read_op(bus, read_mode(op));
                self.set_nz(self.a)
            }
            0x29 | 0x25 | 0x35 | 0x2D | 0x3D | 0x39 | 0x21 | 0x31 => {
                self.a &= self.read_op(bus, read_mode(op));
                self.set_nz(self.a)
            }
            0x49 | 0x45 | 0x55 | 0x4D | 0x5D | 0x59 | 0x41 | 0x51 => {
                self.a ^= self.read_op(bus, read_mode(op));
                self.set_nz(self.a)
            }
            0x69 | 0x65 | 0x75 | 0x6D | 0x7D | 0x79 | 0x61 | 0x71 => {
                let v = self.read_op(bus, read_mode(op));
                self.adc(v)
            }
            0xE9 | 0xEB | 0xE5 | 0xF5 | 0xED | 0xFD | 0xF9 | 0xE1 | 0xF1 => {
                let v = self.read_op(bus, read_mode(op));
                self.sbc(v)
            }
            0xC9 | 0xC5 | 0xD5 | 0xCD | 0xDD | 0xD9 | 0xC1 | 0xD1 => {
                let v = self.read_op(bus, read_mode(op));
                self.cmp(self.a, v)
            }
            0xE0 | 0xE4 | 0xEC => {
                let m = match op {
                    0xE0 => Imm,
                    0xE4 => Zp,
                    _ => Abs,
                };
                let v = self.read_op(bus, m);
                self.cmp(self.x, v)
            }
            0xC0 | 0xC4 | 0xCC => {
                let m = match op {
                    0xC0 => Imm,
                    0xC4 => Zp,
                    _ => Abs,
                };
                let v = self.read_op(bus, m);
                self.cmp(self.y, v)
            }
            0x24 => {
                let v = self.read_op(bus, Zp);
                self.bit(v)
            }
            0x2C => {
                let v = self.read_op(bus, Abs);
                self.bit(v)
            }

            // ---- shifts / inc / dec ----
            0x0A => {
                self.implied(bus);
                self.a = self.asl(self.a)
            }
            0x4A => {
                self.implied(bus);
                self.a = self.lsr(self.a)
            }
            0x2A => {
                self.implied(bus);
                self.a = self.rol(self.a)
            }
            0x6A => {
                self.implied(bus);
                self.a = self.ror(self.a)
            }
            0x06 | 0x16 | 0x0E | 0x1E => {
                self.rmw(bus, rmw_mode(op), Cpu::asl);
            }
            0x46 | 0x56 | 0x4E | 0x5E => {
                self.rmw(bus, rmw_mode(op), Cpu::lsr);
            }
            0x26 | 0x36 | 0x2E | 0x3E => {
                self.rmw(bus, rmw_mode(op), Cpu::rol);
            }
            0x66 | 0x76 | 0x6E | 0x7E => {
                self.rmw(bus, rmw_mode(op), Cpu::ror);
            }
            0xE6 | 0xF6 | 0xEE | 0xFE => {
                self.rmw(bus, rmw_mode(op), Cpu::inc);
            }
            0xC6 | 0xD6 | 0xCE | 0xDE => {
                self.rmw(bus, rmw_mode(op), Cpu::dec);
            }

            // ---- register ops ----
            0xAA => {
                self.implied(bus);
                self.x = self.a;
                self.set_nz(self.x)
            }
            0xA8 => {
                self.implied(bus);
                self.y = self.a;
                self.set_nz(self.y)
            }
            0x8A => {
                self.implied(bus);
                self.a = self.x;
                self.set_nz(self.a)
            }
            0x98 => {
                self.implied(bus);
                self.a = self.y;
                self.set_nz(self.a)
            }
            0xBA => {
                self.implied(bus);
                self.x = self.s;
                self.set_nz(self.x)
            }
            0x9A => {
                self.implied(bus);
                self.s = self.x
            }
            0xE8 => {
                self.implied(bus);
                self.x = self.x.wrapping_add(1);
                self.set_nz(self.x)
            }
            0xC8 => {
                self.implied(bus);
                self.y = self.y.wrapping_add(1);
                self.set_nz(self.y)
            }
            0xCA => {
                self.implied(bus);
                self.x = self.x.wrapping_sub(1);
                self.set_nz(self.x)
            }
            0x88 => {
                self.implied(bus);
                self.y = self.y.wrapping_sub(1);
                self.set_nz(self.y)
            }

            // ---- flags ----
            0x18 => {
                self.implied(bus);
                self.p &= !C
            }
            0x38 => {
                self.implied(bus);
                self.p |= C
            }
            0x58 => {
                self.implied(bus);
                self.p &= !I
            }
            0x78 => {
                self.implied(bus);
                self.p |= I
            }
            0xB8 => {
                self.implied(bus);
                self.p &= !V
            }
            0xD8 => {
                self.implied(bus);
                self.p &= !D
            }
            0xF8 => {
                self.implied(bus);
                self.p |= D
            }

            // ---- stack ----
            0x48 => {
                self.implied(bus);
                self.push(bus, self.a)
            }
            0x08 => {
                self.implied(bus);
                self.push(bus, self.p | B | U)
            }
            0x68 => {
                self.implied(bus);
                self.rd(bus, 0x100 | self.s as u16);
                self.a = self.pull(bus);
                self.set_nz(self.a)
            }
            0x28 => {
                self.implied(bus);
                self.rd(bus, 0x100 | self.s as u16);
                let v = self.pull(bus);
                self.p = (v & !B) | U
            }

            // ---- jumps / calls ----
            0x4C => {
                self.pc = self.abs_base(bus);
            }
            0x6C => {
                let ptr = self.abs_base(bus);
                let lo = self.rd(bus, ptr) as u16;
                // The pointer's high byte is fetched without carrying into the page.
                let hi = self.rd(bus, (ptr & 0xFF00) | (ptr.wrapping_add(1) & 0x00FF)) as u16;
                self.pc = hi << 8 | lo;
            }
            0x20 => {
                let lo = self.fetch(bus) as u16;
                self.rd(bus, 0x100 | self.s as u16);
                self.push(bus, (self.pc >> 8) as u8);
                self.push(bus, self.pc as u8);
                let hi = self.rd(bus, self.pc) as u16;
                self.pc = hi << 8 | lo;
            }
            0x60 => {
                self.implied(bus);
                self.rd(bus, 0x100 | self.s as u16);
                let lo = self.pull(bus) as u16;
                let hi = self.pull(bus) as u16;
                self.pc = hi << 8 | lo;
                self.fetch(bus);
            }
            0x40 => {
                self.implied(bus);
                self.rd(bus, 0x100 | self.s as u16);
                let p = self.pull(bus);
                self.p = (p & !B) | U;
                let lo = self.pull(bus) as u16;
                let hi = self.pull(bus) as u16;
                self.pc = hi << 8 | lo;
            }
            0x00 => self.interrupt_sequence(bus, true),

            // ---- branches ----
            0x10 => self.branch(bus, self.p & N == 0),
            0x30 => self.branch(bus, self.p & N != 0),
            0x50 => self.branch(bus, self.p & V == 0),
            0x70 => self.branch(bus, self.p & V != 0),
            0x90 => self.branch(bus, self.p & C == 0),
            0xB0 => self.branch(bus, self.p & C != 0),
            0xD0 => self.branch(bus, self.p & Z == 0),
            0xF0 => self.branch(bus, self.p & Z != 0),

            // ---- NOPs (official and unofficial) ----
            0xEA | 0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => self.implied(bus),
            0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => {
                self.read_op(bus, Imm);
            }
            0x04 | 0x44 | 0x64 => {
                self.read_op(bus, Zp);
            }
            0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => {
                self.read_op(bus, Zpx);
            }
            0x0C => {
                self.read_op(bus, Abs);
            }
            0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => {
                self.read_op(bus, Absx);
            }

            // ---- unofficial: stable ----
            0xA7 | 0xB7 | 0xAF | 0xBF | 0xA3 | 0xB3 => {
                let m = match op {
                    0xA7 => Zp,
                    0xB7 => Zpy,
                    0xAF => Abs,
                    0xBF => Absy,
                    0xA3 => Indx,
                    _ => Indy,
                };
                let v = self.read_op(bus, m);
                self.a = v;
                self.x = v;
                self.set_nz(v)
            }
            0x87 => self.write_op(bus, Zp, self.a & self.x),
            0x97 => self.write_op(bus, Zpy, self.a & self.x),
            0x8F => self.write_op(bus, Abs, self.a & self.x),
            0x83 => self.write_op(bus, Indx, self.a & self.x),
            0x07 | 0x17 | 0x0F | 0x1F | 0x1B | 0x03 | 0x13 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::slo);
            }
            0x27 | 0x37 | 0x2F | 0x3F | 0x3B | 0x23 | 0x33 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::rla);
            }
            0x47 | 0x57 | 0x4F | 0x5F | 0x5B | 0x43 | 0x53 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::sre);
            }
            0x67 | 0x77 | 0x6F | 0x7F | 0x7B | 0x63 | 0x73 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::rra);
            }
            0xC7 | 0xD7 | 0xCF | 0xDF | 0xDB | 0xC3 | 0xD3 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::dcp);
            }
            0xE7 | 0xF7 | 0xEF | 0xFF | 0xFB | 0xE3 | 0xF3 => {
                self.rmw(bus, rmw_mode_unofficial(op), Cpu::isc);
            }
            0x0B | 0x2B => {
                self.a &= self.read_op(bus, Imm);
                self.set_nz(self.a);
                self.flag(C, self.a & 0x80 != 0)
            }
            0x4B => {
                self.a &= self.read_op(bus, Imm);
                self.a = self.lsr(self.a)
            }
            0x6B => {
                self.a &= self.read_op(bus, Imm);
                self.a = self.a >> 1 | (self.p & C) << 7;
                self.set_nz(self.a);
                self.flag(C, self.a & 0x40 != 0);
                self.flag(V, ((self.a >> 6) ^ (self.a >> 5)) & 1 != 0)
            }
            0xCB => {
                let v = self.read_op(bus, Imm);
                let ax = self.a & self.x;
                self.flag(C, ax >= v);
                self.x = ax.wrapping_sub(v);
                self.set_nz(self.x)
            }
            0xBB => {
                let v = self.read_op(bus, Absy) & self.s;
                self.a = v;
                self.x = v;
                self.s = v;
                self.set_nz(v)
            }

            // ---- unofficial: unstable (behaviour of most consoles, as the 65x02 tests pin it) ----
            0x8B => {
                // ANE/XAA: A = (A | magic) & X & imm.
                let v = self.read_op(bus, Imm);
                self.a = (self.a | ANE_MAGIC) & self.x & v;
                self.set_nz(self.a)
            }
            0xAB => {
                // LXA: A = X = (A | magic) & imm.
                let v = self.read_op(bus, Imm);
                let r = (self.a | LXA_MAGIC) & v;
                self.a = r;
                self.x = r;
                self.set_nz(r)
            }
            0x9F => {
                let base = self.abs_base(bus);
                self.unstable_store(bus, base, self.y, self.a & self.x)
            }
            0x93 => {
                let base = self.indy_base(bus);
                self.unstable_store(bus, base, self.y, self.a & self.x)
            }
            0x9B => {
                let base = self.abs_base(bus);
                self.s = self.a & self.x;
                self.unstable_store(bus, base, self.y, self.s)
            }
            0x9C => {
                let base = self.abs_base(bus);
                self.unstable_store(bus, base, self.x, self.y)
            }
            0x9E => {
                let base = self.abs_base(bus);
                self.unstable_store(bus, base, self.y, self.x)
            }

            // ---- KIL / JAM ----
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xB2 | 0xD2 | 0xF2 => {
                self.rd(bus, self.pc);
                self.jammed = true;
            }
        }
    }
}

/// ANE/LXA "magic" constants. Both opcodes are unstable on hardware: the constant depends on the
/// chip and its temperature. ANE uses $EE, which the 65x02 nes6502 vectors pin. LXA uses $FF, the
/// value blargg's instr_test-v5 (03-immediate, "ATX #n") requires; the 65x02 vectors assume $EE
/// for LXA too, so nes-test/tests/singlestep.rs excludes $AB (see docs/COMPAT.md).
pub(crate) const ANE_MAGIC: u8 = 0xEE;
pub(crate) const LXA_MAGIC: u8 = 0xFF;

/// Mode for the standard ALU/load/store group (`aaabbbcc` with cc = 01, plus the c=0/2 loads).
fn read_mode(op: u8) -> Mode {
    match op & 0x1F {
        0x09 | 0x0B => Mode::Imm,
        0x05 => Mode::Zp,
        0x15 => Mode::Zpx,
        0x0D => Mode::Abs,
        0x1D => Mode::Absx,
        0x19 => Mode::Absy,
        0x01 => Mode::Indx,
        0x11 => Mode::Indy,
        _ => unreachable!("read_mode({op:02X})"),
    }
}

fn rmw_mode(op: u8) -> Mode {
    match op & 0x1F {
        0x06 => Mode::Zp,
        0x16 => Mode::Zpx,
        0x0E => Mode::Abs,
        0x1E => Mode::Absx,
        _ => unreachable!("rmw_mode({op:02X})"),
    }
}

fn rmw_mode_unofficial(op: u8) -> Mode {
    match op & 0x1F {
        0x07 => Mode::Zp,
        0x17 => Mode::Zpx,
        0x0F => Mode::Abs,
        0x1F => Mode::Absx,
        0x1B => Mode::Absy,
        0x03 => Mode::Indx,
        0x13 => Mode::Indy,
        _ => unreachable!("rmw_mode_unofficial({op:02X})"),
    }
}
