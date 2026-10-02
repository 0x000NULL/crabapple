//! Disassembly and nestest.log-format trace lines (Nintendulator layout):
//!
//! `C000  4C F5 C5  JMP $C5F5                       A:00 X:00 Y:00 P:24 SP:FD PPU:  0, 21 CYC:7`
//!
//! Unofficial opcodes are marked with `*` in the column before the mnemonic, as nestest.log does.
//! Operand annotations (`= 5A`, `@ 0200`) use side-effect-free peeks.

use super::{Cpu, CpuBus};

#[derive(Clone, Copy, PartialEq, Eq)]
enum M {
    Imp,
    Acc,
    Imm,
    Zp,
    Zpx,
    Zpy,
    Abs,
    Absx,
    Absy,
    Ind,
    Indx,
    Indy,
    Rel,
}

/// (mnemonic, mode, official)
fn decode(op: u8) -> (&'static str, M, bool) {
    use M::*;
    let t = |m: &'static str, mode: M| (m, mode, true);
    let u = |m: &'static str, mode: M| (m, mode, false);
    match op {
        0x00 => t("BRK", Imp),
        0x01 => t("ORA", Indx),
        0x05 => t("ORA", Zp),
        0x06 => t("ASL", Zp),
        0x08 => t("PHP", Imp),
        0x09 => t("ORA", Imm),
        0x0A => t("ASL", Acc),
        0x0D => t("ORA", Abs),
        0x0E => t("ASL", Abs),
        0x10 => t("BPL", Rel),
        0x11 => t("ORA", Indy),
        0x15 => t("ORA", Zpx),
        0x16 => t("ASL", Zpx),
        0x18 => t("CLC", Imp),
        0x19 => t("ORA", Absy),
        0x1D => t("ORA", Absx),
        0x1E => t("ASL", Absx),
        0x20 => t("JSR", Abs),
        0x21 => t("AND", Indx),
        0x24 => t("BIT", Zp),
        0x25 => t("AND", Zp),
        0x26 => t("ROL", Zp),
        0x28 => t("PLP", Imp),
        0x29 => t("AND", Imm),
        0x2A => t("ROL", Acc),
        0x2C => t("BIT", Abs),
        0x2D => t("AND", Abs),
        0x2E => t("ROL", Abs),
        0x30 => t("BMI", Rel),
        0x31 => t("AND", Indy),
        0x35 => t("AND", Zpx),
        0x36 => t("ROL", Zpx),
        0x38 => t("SEC", Imp),
        0x39 => t("AND", Absy),
        0x3D => t("AND", Absx),
        0x3E => t("ROL", Absx),
        0x40 => t("RTI", Imp),
        0x41 => t("EOR", Indx),
        0x45 => t("EOR", Zp),
        0x46 => t("LSR", Zp),
        0x48 => t("PHA", Imp),
        0x49 => t("EOR", Imm),
        0x4A => t("LSR", Acc),
        0x4C => t("JMP", Abs),
        0x4D => t("EOR", Abs),
        0x4E => t("LSR", Abs),
        0x50 => t("BVC", Rel),
        0x51 => t("EOR", Indy),
        0x55 => t("EOR", Zpx),
        0x56 => t("LSR", Zpx),
        0x58 => t("CLI", Imp),
        0x59 => t("EOR", Absy),
        0x5D => t("EOR", Absx),
        0x5E => t("LSR", Absx),
        0x60 => t("RTS", Imp),
        0x61 => t("ADC", Indx),
        0x65 => t("ADC", Zp),
        0x66 => t("ROR", Zp),
        0x68 => t("PLA", Imp),
        0x69 => t("ADC", Imm),
        0x6A => t("ROR", Acc),
        0x6C => t("JMP", Ind),
        0x6D => t("ADC", Abs),
        0x6E => t("ROR", Abs),
        0x70 => t("BVS", Rel),
        0x71 => t("ADC", Indy),
        0x75 => t("ADC", Zpx),
        0x76 => t("ROR", Zpx),
        0x78 => t("SEI", Imp),
        0x79 => t("ADC", Absy),
        0x7D => t("ADC", Absx),
        0x7E => t("ROR", Absx),
        0x81 => t("STA", Indx),
        0x84 => t("STY", Zp),
        0x85 => t("STA", Zp),
        0x86 => t("STX", Zp),
        0x88 => t("DEY", Imp),
        0x8A => t("TXA", Imp),
        0x8C => t("STY", Abs),
        0x8D => t("STA", Abs),
        0x8E => t("STX", Abs),
        0x90 => t("BCC", Rel),
        0x91 => t("STA", Indy),
        0x94 => t("STY", Zpx),
        0x95 => t("STA", Zpx),
        0x96 => t("STX", Zpy),
        0x98 => t("TYA", Imp),
        0x99 => t("STA", Absy),
        0x9A => t("TXS", Imp),
        0x9D => t("STA", Absx),
        0xA0 => t("LDY", Imm),
        0xA1 => t("LDA", Indx),
        0xA2 => t("LDX", Imm),
        0xA4 => t("LDY", Zp),
        0xA5 => t("LDA", Zp),
        0xA6 => t("LDX", Zp),
        0xA8 => t("TAY", Imp),
        0xA9 => t("LDA", Imm),
        0xAA => t("TAX", Imp),
        0xAC => t("LDY", Abs),
        0xAD => t("LDA", Abs),
        0xAE => t("LDX", Abs),
        0xB0 => t("BCS", Rel),
        0xB1 => t("LDA", Indy),
        0xB4 => t("LDY", Zpx),
        0xB5 => t("LDA", Zpx),
        0xB6 => t("LDX", Zpy),
        0xB8 => t("CLV", Imp),
        0xB9 => t("LDA", Absy),
        0xBA => t("TSX", Imp),
        0xBC => t("LDY", Absx),
        0xBD => t("LDA", Absx),
        0xBE => t("LDX", Absy),
        0xC0 => t("CPY", Imm),
        0xC1 => t("CMP", Indx),
        0xC4 => t("CPY", Zp),
        0xC5 => t("CMP", Zp),
        0xC6 => t("DEC", Zp),
        0xC8 => t("INY", Imp),
        0xC9 => t("CMP", Imm),
        0xCA => t("DEX", Imp),
        0xCC => t("CPY", Abs),
        0xCD => t("CMP", Abs),
        0xCE => t("DEC", Abs),
        0xD0 => t("BNE", Rel),
        0xD1 => t("CMP", Indy),
        0xD5 => t("CMP", Zpx),
        0xD6 => t("DEC", Zpx),
        0xD8 => t("CLD", Imp),
        0xD9 => t("CMP", Absy),
        0xDD => t("CMP", Absx),
        0xDE => t("DEC", Absx),
        0xE0 => t("CPX", Imm),
        0xE1 => t("SBC", Indx),
        0xE4 => t("CPX", Zp),
        0xE5 => t("SBC", Zp),
        0xE6 => t("INC", Zp),
        0xE8 => t("INX", Imp),
        0xE9 => t("SBC", Imm),
        0xEA => t("NOP", Imp),
        0xEC => t("CPX", Abs),
        0xED => t("SBC", Abs),
        0xEE => t("INC", Abs),
        0xF0 => t("BEQ", Rel),
        0xF1 => t("SBC", Indy),
        0xF5 => t("SBC", Zpx),
        0xF6 => t("INC", Zpx),
        0xF8 => t("SED", Imp),
        0xF9 => t("SBC", Absy),
        0xFD => t("SBC", Absx),
        0xFE => t("INC", Absx),
        // unofficial
        0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => u("NOP", Imp),
        0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => u("NOP", Imm),
        0x04 | 0x44 | 0x64 => u("NOP", Zp),
        0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => u("NOP", Zpx),
        0x0C => u("NOP", Abs),
        0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => u("NOP", Absx),
        0xEB => u("SBC", Imm),
        0xA7 => u("LAX", Zp),
        0xB7 => u("LAX", Zpy),
        0xAF => u("LAX", Abs),
        0xBF => u("LAX", Absy),
        0xA3 => u("LAX", Indx),
        0xB3 => u("LAX", Indy),
        0x87 => u("SAX", Zp),
        0x97 => u("SAX", Zpy),
        0x8F => u("SAX", Abs),
        0x83 => u("SAX", Indx),
        0x0B | 0x2B => u("ANC", Imm),
        0x4B => u("ALR", Imm),
        0x6B => u("ARR", Imm),
        0xCB => u("AXS", Imm),
        0xBB => u("LAS", Absy),
        0x8B => u("XAA", Imm),
        0xAB => u("LXA", Imm),
        0x9F => u("AHX", Absy),
        0x93 => u("AHX", Indy),
        0x9B => u("TAS", Absy),
        0x9C => u("SHY", Absx),
        0x9E => u("SHX", Absy),
        0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xB2 | 0xD2 | 0xF2 => u("KIL", Imp),
        _ => {
            // The seven-mode RMW combos.
            let name = match op >> 5 {
                0 => "SLO",
                1 => "RLA",
                2 => "SRE",
                3 => "RRA",
                6 => "DCP",
                _ => "ISB",
            };
            let mode = match op & 0x1F {
                0x03 => Indx,
                0x07 => Zp,
                0x0F => Abs,
                0x13 => Indy,
                0x17 => Zpx,
                0x1B => Absy,
                _ => Absx,
            };
            u(name, mode)
        }
    }
}

fn len(m: M) -> u16 {
    match m {
        M::Imp | M::Acc => 1,
        M::Abs | M::Absx | M::Absy | M::Ind => 3,
        _ => 2,
    }
}

/// Disassemble the instruction at `pc` in nestest.log style. Returns (bytes column, text).
pub fn disasm(bus: &impl CpuBus, cpu: &Cpu, pc: u16) -> (String, String) {
    let op = bus.peek(pc);
    let (name, mode, official) = decode(op);
    let n = len(mode);
    let b1 = bus.peek(pc.wrapping_add(1));
    let b2 = bus.peek(pc.wrapping_add(2));
    let bytes = match n {
        1 => format!("{op:02X}"),
        2 => format!("{op:02X} {b1:02X}"),
        _ => format!("{op:02X} {b1:02X} {b2:02X}"),
    };
    let abs = (b2 as u16) << 8 | b1 as u16;
    let rd = |a: u16| bus.peek(a);
    let jump = name == "JMP" || name == "JSR";
    let operand = match mode {
        M::Imp => String::new(),
        M::Acc => "A".into(),
        M::Imm => format!("#${b1:02X}"),
        M::Zp => format!("${b1:02X} = {:02X}", rd(b1 as u16)),
        M::Zpx => {
            let a = b1.wrapping_add(cpu.x);
            format!("${b1:02X},X @ {a:02X} = {:02X}", rd(a as u16))
        }
        M::Zpy => {
            let a = b1.wrapping_add(cpu.y);
            format!("${b1:02X},Y @ {a:02X} = {:02X}", rd(a as u16))
        }
        M::Abs if jump => format!("${abs:04X}"),
        M::Abs => format!("${abs:04X} = {:02X}", rd(abs)),
        M::Absx => {
            let a = abs.wrapping_add(cpu.x as u16);
            format!("${abs:04X},X @ {a:04X} = {:02X}", rd(a))
        }
        M::Absy => {
            let a = abs.wrapping_add(cpu.y as u16);
            format!("${abs:04X},Y @ {a:04X} = {:02X}", rd(a))
        }
        M::Ind => {
            let lo = rd(abs) as u16;
            let hi = rd((abs & 0xFF00) | (abs.wrapping_add(1) & 0xFF)) as u16;
            format!("(${abs:04X}) = {:04X}", hi << 8 | lo)
        }
        M::Indx => {
            let p = b1.wrapping_add(cpu.x);
            let a = (rd(p.wrapping_add(1) as u16) as u16) << 8 | rd(p as u16) as u16;
            format!("(${b1:02X},X) @ {p:02X} = {a:04X} = {:02X}", rd(a))
        }
        M::Indy => {
            let base = (rd(b1.wrapping_add(1) as u16) as u16) << 8 | rd(b1 as u16) as u16;
            let a = base.wrapping_add(cpu.y as u16);
            format!("(${b1:02X}),Y = {base:04X} @ {a:04X} = {:02X}", rd(a))
        }
        M::Rel => {
            let t = pc.wrapping_add(2).wrapping_add(b1 as i8 as u16);
            format!("${t:04X}")
        }
    };
    let mark = if official { ' ' } else { '*' };
    let text = if operand.is_empty() { format!("{mark}{name}") } else { format!("{mark}{name} {operand}") };
    (bytes, text)
}

/// A full nestest.log-format line for the instruction about to execute.
pub fn trace_line(bus: &impl CpuBus, cpu: &Cpu, scanline: i32, dot: u32, cycles: u64) -> String {
    let (bytes, text) = disasm(bus, cpu, cpu.pc);
    format!(
        "{:04X}  {:<9}{:<33}A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} PPU:{:>3},{:>3} CYC:{}",
        cpu.pc, bytes, text, cpu.a, cpu.x, cpu.y, cpu.p, cpu.s, scanline, dot, cycles
    )
}

/// The columns compared against nestest.log: PC, instruction bytes, A X Y P SP, PPU and CYC. The
/// disassembly text is for the reader; its annotations differ between loggers.
pub fn trace_key(line: &str) -> Option<String> {
    let pc = line.get(0..4)?;
    let bytes = line.get(6..15)?.trim_end();
    let regs = &line[line.find("A:")?..];
    Some(format!("{pc} {bytes} {regs}"))
}
