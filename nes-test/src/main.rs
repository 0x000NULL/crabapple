//! `nes-test`: run a ROM headless and report. Exit codes: 0 pass, 1 fail, 2 error.

use anyhow::{anyhow, Result};
use clap::Parser;
use nes_core::Region;
use nes_test::checks::{run_and_check_capture, CheckResult};
use nes_test::golden::{stanza, Check};
use nes_test::input_script::InputScript;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(name = "nes-test", about = "Crabapple headless harness")]
struct Args {
    /// ROM (.nes or .zip)
    rom: PathBuf,
    /// Frames to run (an upper bound for blargg-protocol ROMs)
    #[arg(long, default_value_t = 600)]
    frames: u32,
    /// auto | blargg | blargg-old | nestest | none
    #[arg(long, default_value = "auto")]
    check: Check,
    /// Expected frame hash (hex)
    #[arg(long)]
    golden: Option<String>,
    /// Write the final frame as PNG
    #[arg(long)]
    png: Option<PathBuf>,
    /// Write a nestest.log-format trace of every instruction
    #[arg(long)]
    trace: Option<PathBuf>,
    /// Stop the trace after this many lines
    #[arg(long, default_value_t = 2_000_000)]
    trace_max: usize,
    /// Start tracing at this frame (earlier frames run untraced, with the input script)
    #[arg(long, default_value_t = 0)]
    trace_from: u32,
    /// nestest reference log (default: nestest.log beside the ROM)
    #[arg(long)]
    log: Option<PathBuf>,
    /// Input script (TOML)
    #[arg(long)]
    input: Option<PathBuf>,
    /// Expected substring of the blargg message
    #[arg(long)]
    expect: Option<String>,
    /// ntsc | pal | dendy (default: from the header)
    #[arg(long)]
    region: Option<String>,
    /// Write captured audio as WAV
    #[arg(long)]
    pcm: Option<PathBuf>,
    /// Print a golden.toml stanza for this run
    #[arg(long)]
    record: bool,
    /// Hex dump of CPU address space at the end, e.g. 0400..04FF
    #[arg(long)]
    dump_mem: Option<String>,
}

fn parse_region(s: &str) -> Result<Region> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "ntsc" => Region::Ntsc,
        "pal" => Region::Pal,
        "dendy" => Region::Dendy,
        _ => return Err(anyhow!("unknown region {s:?}")),
    })
}

fn run(a: Args) -> Result<bool> {
    if a.check == Check::Nestest {
        let r = nes_test::nestest::run(&a.rom, a.log.as_deref())?;
        println!("nestest: {}", r.summary());
        let ok = r.mismatch.is_none() && r.result_ok;
        println!("check: {}", if ok { "PASS" } else { "FAIL" });
        return Ok(ok);
    }
    let region = a.region.as_deref().map(parse_region).transpose()?;
    let mut nes = nes_test::build_nes(&a.rom, region)?;
    let h = nes.bus.mapper.board().header.clone();
    if let Some(h) = h {
        println!("mapper={} submapper={} prg={}K chr={}K mirroring={:?} battery={} crc32={:08x} region={:?}", h.mapper, h.submapper, h.prg_rom / 1024, h.chr_rom / 1024, h.mirroring, h.battery, nes.crc32, nes.region);
    }

    let script = match &a.input {
        Some(p) => InputScript::load(p)?,
        None => InputScript::default(),
    };

    if let Some(path) = &a.trace {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
        let start = nes.bus.ppu.frame;
        let mut n = 0;
        for frame in 0..a.frames {
            if !script.is_empty() {
                let b = script.buttons_at(frame)?;
                nes.set_buttons(0, b[0]);
                nes.set_buttons(1, b[1]);
                if let Some(z) = script.zapper_at(frame) {
                    nes.set_zapper(Some(z));
                }
                if script.reset_at(frame) {
                    nes.reset();
                }
            }
            while nes.bus.ppu.frame < start + frame as u64 + 1 {
                if frame >= a.trace_from && n < a.trace_max {
                    writeln!(f, "{}", nes.trace_line())?;
                    n += 1;
                }
                nes.step();
            }
        }
        println!("trace: {n} lines -> {}", path.display());
    }

    let frames = if a.trace.is_some() { 0 } else { a.frames };
    let mut pcm = Vec::new();
    let cap = if a.pcm.is_some() { Some(&mut pcm) } else { None };
    let mut out = run_and_check_capture(&mut nes, frames, &script, a.check, a.expect.as_deref(), cap)?;
    println!("frames={}", out.frames);
    println!("fb_hash={:016x}", out.hash);
    println!("cpu: {}", out.cpu_state);
    if let Some(p) = &a.png {
        nes_test::write_png(p, nes.framebuffer())?;
        println!("png: {}", p.display());
    }
    if let Some(p) = &a.pcm {
        nes_test::write_wav(p, &pcm, nes.audio_rate())?;
        println!("pcm: {} samples -> {}", pcm.len(), p.display());
    }
    if let Some(g) = &a.golden {
        let want = u64::from_str_radix(g.trim_start_matches("0x"), 16)?;
        out.golden_ok = Some(want == out.hash);
        println!("golden: {}", if want == out.hash { "MATCH" } else { "MISMATCH" });
    }
    match &out.check {
        CheckResult::NotChecked => {}
        CheckResult::Pass(m) => println!("check: PASS ({m})"),
        CheckResult::Fail(m) => println!("check: FAIL ({m})"),
    }
    if let Some(r) = &a.dump_mem {
        let (lo, hi) = r.split_once("..").ok_or_else(|| anyhow!("--dump-mem LO..HI"))?;
        let lo = u16::from_str_radix(lo.trim_start_matches("0x"), 16)?;
        let hi = u16::from_str_radix(hi.trim_start_matches("0x"), 16)?;
        let mut a16 = lo & !0xF;
        while a16 <= hi {
            let row: Vec<String> = (0..16).map(|i| format!("{:02X}", nes.peek(a16.wrapping_add(i)))).collect();
            println!("mem {a16:04X}: {}", row.join(" "));
            match a16.checked_add(16) {
                Some(n) => a16 = n,
                None => break,
            }
        }
    }
    if a.record {
        print!("{}", stanza(&a.rom.to_string_lossy().replace('\\', "/"), a.check, out.frames, out.hash));
    }
    Ok(out.passed())
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(true) => ExitCode::from(0),
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}
