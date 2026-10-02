//! `crabapple`: the player. The windowed frontend arrives in M3; `--headless` runs a ROM for N
//! frames and dumps the screen, through the same harness code as `nes-test`.

use anyhow::{bail, Result};
use clap::Parser;
use nes_test::checks::{run_and_check, CheckResult};
use nes_test::golden::Check;
use nes_test::input_script::InputScript;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(name = "crabapple", version, about = "Crabapple, an NES emulator")]
struct Args {
    /// ROM (.nes or .zip)
    rom: PathBuf,
    /// Run without a window
    #[arg(long)]
    headless: bool,
    /// Frames to run headless
    #[arg(long, default_value_t = 600)]
    frames: u32,
    /// Write the final frame as PNG
    #[arg(long)]
    dump_screen: Option<PathBuf>,
}

fn run(a: Args) -> Result<bool> {
    if !a.headless {
        bail!("the windowed player arrives in milestone M3; use --headless");
    }
    let mut nes = nes_test::build_nes(&a.rom, None)?;
    let out = run_and_check(&mut nes, a.frames, &InputScript::default(), Check::Auto, None)?;
    println!("frames={} fb_hash={:016x}", out.frames, out.hash);
    if let Some(p) = &a.dump_screen {
        nes_test::write_png(p, nes.framebuffer())?;
        println!("screen: {}", p.display());
    }
    match &out.check {
        CheckResult::Pass(m) => println!("blargg: PASS ({m})"),
        CheckResult::Fail(m) => println!("blargg: FAIL ({m})"),
        CheckResult::NotChecked => {}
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
