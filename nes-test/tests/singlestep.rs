//! SingleStepTests 65x02 `nes6502` vectors: for every opcode, 10,000 random single-instruction
//! cases with the exact bus cycle list. Each case checks final registers, memory, and every
//! cycle's address, value and direction.
//!
//! Runs when `$NES_TESTS_DIR/65x02/nes6502/v1` exists (`scripts/fetch-tests.ps1 -SingleStep`).
//! By default the first 1,000 cases per opcode run; `NES_SST_FULL=1` runs all 10,000.
//! The 12 KIL opcodes are skipped: the vectors model them as stopping the clock.
//! $AB (LXA) is skipped: it is unstable on hardware and the vectors assume magic $EE, while the
//! M1 gate (blargg instr_test-v5) requires $FF. See `nes_core::cpu` ops.rs LXA_MAGIC.

use nes_core::cpu::{Cpu, CpuBus};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct State {
    pc: u16,
    s: u8,
    a: u8,
    x: u8,
    y: u8,
    p: u8,
    ram: Vec<(u16, u8)>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    initial: State,
    #[serde(rename = "final")]
    fin: State,
    cycles: Vec<(u16, u8, String)>,
}

struct Ram {
    mem: HashMap<u16, u8>,
    log: Vec<(u16, u8, bool)>,
}

impl CpuBus for Ram {
    fn read(&mut self, addr: u16) -> u8 {
        let v = *self.mem.get(&addr).unwrap_or(&0);
        self.log.push((addr, v, false));
        v
    }
    fn write(&mut self, addr: u16, v: u8) {
        self.mem.insert(addr, v);
        self.log.push((addr, v, true));
    }
    fn peek(&self, addr: u16) -> u8 {
        *self.mem.get(&addr).unwrap_or(&0)
    }
}

const KIL: [u8; 12] = [0x02, 0x12, 0x22, 0x32, 0x42, 0x52, 0x62, 0x72, 0x92, 0xB2, 0xD2, 0xF2];

fn run_case(c: &Case) -> Result<(), String> {
    let i = &c.initial;
    let mut cpu = Cpu::at(i.pc);
    cpu.a = i.a;
    cpu.x = i.x;
    cpu.y = i.y;
    cpu.s = i.s;
    cpu.p = i.p;
    let mut bus = Ram { mem: i.ram.iter().copied().collect(), log: Vec::new() };
    cpu.step(&mut bus);
    let f = &c.fin;
    let got = (cpu.pc, cpu.s, cpu.a, cpu.x, cpu.y, cpu.p);
    let want = (f.pc, f.s, f.a, f.x, f.y, f.p);
    if got != want {
        return Err(format!("regs (pc,s,a,x,y,p) got {got:02X?} want {want:02X?}"));
    }
    for &(addr, v) in &f.ram {
        let m = bus.peek(addr);
        if m != v {
            return Err(format!("ram[{addr:04X}] = {m:02X}, want {v:02X}"));
        }
    }
    let want_cycles: Vec<(u16, u8, bool)> = c.cycles.iter().map(|(a, v, k)| (*a, *v, k == "write")).collect();
    if bus.log != want_cycles {
        return Err(format!("cycles\n   got {:04X?}\n  want {:04X?}", bus.log, want_cycles));
    }
    Ok(())
}

#[test]
fn singlestep_nes6502() {
    let Some(dir) = nes_test::tests_dir().map(|d| d.join("65x02").join("nes6502").join("v1")) else {
        eprintln!("skipped: NES_TESTS_DIR not set");
        return;
    };
    if !dir.exists() {
        eprintln!("skipped: {} missing (scripts/fetch-tests.ps1 -SingleStep)", dir.display());
        return;
    }
    let full = std::env::var("NES_SST_FULL").map_or(false, |v| v == "1");
    let limit = if full { usize::MAX } else { 1000 };
    let only: Option<u8> = std::env::var("NES_SST_OP").ok().and_then(|s| u8::from_str_radix(&s, 16).ok());
    let mut failed_ops = Vec::new();
    let mut total = 0;
    for op in 0..=255u8 {
        if KIL.contains(&op) || op == 0xAB || only.map_or(false, |o| o != op) {
            continue;
        }
        let path = dir.join(format!("{op:02x}.json"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let cases: Vec<Case> = serde_json::from_str(&text).unwrap();
        let mut fails = 0;
        let mut first = None;
        for c in cases.iter().take(limit) {
            total += 1;
            if let Err(e) = run_case(c) {
                fails += 1;
                first.get_or_insert_with(|| format!("{}: {e}", c.name));
            }
        }
        if fails > 0 {
            failed_ops.push(format!("${op:02X}: {fails} failed, first: {}", first.unwrap()));
        }
    }
    assert!(failed_ops.is_empty(), "{} opcodes failed ({total} cases run):\n{}", failed_ops.len(), failed_ops.join("\n"));
}
