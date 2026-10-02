//! CPU unit tests on a flat 64 KiB RAM bus with a cycle log. The exhaustive per-opcode check is
//! the SingleStepTests 65x02 suite, driven from nes-test/tests/singlestep.rs.

use super::*;

pub(crate) struct FlatBus {
    pub mem: Vec<u8>,
    pub log: Vec<(u16, u8, bool)>,
    pub nmi: bool,
    pub irq: bool,
    /// Assert IRQ from this cycle number on.
    pub irq_at: Option<usize>,
}

impl FlatBus {
    pub fn new() -> Self {
        FlatBus { mem: vec![0; 0x10000], log: Vec::new(), nmi: false, irq: false, irq_at: None }
    }
    fn tick(&mut self) {
        if let Some(c) = self.irq_at {
            if self.log.len() >= c {
                self.irq = true;
            }
        }
    }
}

impl CpuBus for FlatBus {
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.mem[addr as usize];
        self.log.push((addr, v, false));
        self.tick();
        v
    }
    fn write(&mut self, addr: u16, v: u8) {
        self.mem[addr as usize] = v;
        self.log.push((addr, v, true));
        self.tick();
    }
    fn peek(&self, addr: u16) -> u8 {
        self.mem[addr as usize]
    }
    fn nmi_line(&self) -> bool {
        self.nmi
    }
    fn irq_line(&self) -> bool {
        self.irq
    }
}

fn boot(prog: &[u8]) -> (Cpu, FlatBus) {
    let mut bus = FlatBus::new();
    bus.mem[0x8000..0x8000 + prog.len()].copy_from_slice(prog);
    bus.mem[0xFFFC] = 0x00;
    bus.mem[0xFFFD] = 0x80;
    bus.mem[0xFFFE] = 0x00;
    bus.mem[0xFFFF] = 0x90; // IRQ handler at $9000
    bus.mem[0xFFFA] = 0x00;
    bus.mem[0xFFFB] = 0xA0; // NMI handler at $A000
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x8000);
    assert_eq!(cpu.s, 0xFD);
    assert_eq!(bus.log.len(), 7);
    bus.log.clear();
    (cpu, bus)
}

#[test]
fn rmw_dummy_write_and_page_cross_read() {
    // LDX #$FF; LDA $10FF,X (crosses: dummy read $10FE); INC $0200 (read, write old, write new)
    let (mut cpu, mut bus) = boot(&[0xA2, 0xFF, 0xBD, 0xFF, 0x10, 0xEE, 0x00, 0x02]);
    bus.mem[0x11FE] = 0x42;
    bus.mem[0x0200] = 0x07;
    cpu.step(&mut bus);
    bus.log.clear();
    cpu.step(&mut bus);
    assert_eq!(cpu.a, 0x42);
    assert_eq!(bus.log.iter().map(|l| l.0).collect::<Vec<_>>(), vec![0x8002, 0x8003, 0x8004, 0x10FE, 0x11FE]);
    bus.log.clear();
    cpu.step(&mut bus);
    assert_eq!(bus.log[3..], [(0x0200, 0x07, false), (0x0200, 0x07, true), (0x0200, 0x08, true)]);
}

#[test]
fn cli_delays_irq_by_one_instruction() {
    // CLI; NOP; NOP with IRQ asserted throughout: the NOP after CLI runs, then the IRQ is taken.
    let (mut cpu, mut bus) = boot(&[0x58, 0xEA, 0xEA]);
    bus.irq = true;
    cpu.step(&mut bus); // CLI
    cpu.step(&mut bus); // NOP still executes
    assert_eq!(cpu.pc, 0x8002);
    cpu.step(&mut bus); // IRQ sequence
    assert_eq!(cpu.pc, 0x9000);
    assert_eq!(bus.mem[0x01FB] & B, 0, "hardware IRQ pushes B clear");
}

#[test]
fn nmi_edge_and_hijacks_brk() {
    let (mut cpu, mut bus) = boot(&[0x00, 0x00, 0xEA]);
    bus.log.clear();
    // Raise NMI during the BRK's push cycles: vector becomes NMI, B is still pushed set.
    bus.irq_at = None;
    cpu.step(&mut bus); // fetch BRK and run sequence; assert NMI after 2 cycles via a manual run
    // That BRK already ran without NMI: handler is IRQ.
    assert_eq!(cpu.pc, 0x9000);

    let (mut cpu, mut bus) = boot(&[0x00, 0x00, 0xEA]);
    bus.nmi = true; // edge before BRK's second cycle
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0xA000, "NMI hijacks BRK");
    assert_ne!(bus.mem[0x01FB] & B, 0, "status pushed by BRK keeps B");
    // A held line is not a new edge.
    cpu.step(&mut bus);
    assert_ne!(cpu.pc, 0xA000);
}

#[test]
fn taken_branch_without_cross_delays_irq() {
    // BNE +0 (taken, same page) with IRQ arriving on its last cycle: the next instruction runs first.
    let (mut cpu, mut bus) = boot(&[0xA2, 0x01, 0xD0, 0x00, 0xEA, 0xEA]);
    cpu.step(&mut bus); // LDX #1 (Z clear)
    bus.log.clear();
    bus.irq_at = Some(2); // asserted after the operand fetch
    cpu.p &= !I;
    cpu.step(&mut bus); // BNE
    assert_eq!(cpu.pc, 0x8004);
    cpu.step(&mut bus); // NOP runs before the IRQ
    assert_eq!(cpu.pc, 0x8005);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x9000);
}
