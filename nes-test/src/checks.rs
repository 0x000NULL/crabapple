//! Pass/fail strategies for test ROMs, and the shared "run one manifest entry" routine.
//!
//! Blargg protocol (the readme of every blargg test since 2009): $6001-$6003 hold the signature
//! DE B0 61 once the test has started; $6000 is the status ($80 running, $81 "press reset in at
//! least 100 ms", anything below $80 is the final result, 0 = passed); a NUL-terminated message
//! starts at $6004.

use crate::golden::{Check, GoldenFile, RomEntry};
use crate::input_script::InputScript;
use crate::{audio_active, cpu_state_line, fb_hash};
use anyhow::{anyhow, Result};
use nes_core::{Nes, StopReason};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub frames: u32,
    pub hash: u64,
    pub cpu_state: String,
    pub check: CheckResult,
    pub golden_ok: Option<bool>,
    pub audio_frames: u32,
    pub audio_ok: Option<bool>,
}

impl RunOutcome {
    pub fn passed(&self) -> bool {
        self.check.passed() && self.golden_ok != Some(false) && self.audio_ok != Some(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    NotChecked,
    Pass(String),
    Fail(String),
}

impl CheckResult {
    pub fn passed(&self) -> bool {
        !matches!(self, CheckResult::Fail(_))
    }
}

/// Blargg status as currently visible in PRG-RAM, if the signature is present.
pub fn blargg_status(nes: &Nes) -> Option<u8> {
    if nes.peek(0x6001) == 0xDE && nes.peek(0x6002) == 0xB0 && nes.peek(0x6003) == 0x61 {
        Some(nes.peek(0x6000))
    } else {
        None
    }
}

pub fn blargg_text(nes: &Nes) -> String {
    let mut s = Vec::new();
    for a in 0x6004u16..0x7FFF {
        let b = nes.peek(a);
        if b == 0 {
            break;
        }
        s.push(b);
    }
    String::from_utf8_lossy(&s).trim().to_string()
}

/// Resolve a manifest path: absolute, relative to `NES_TESTS_DIR`, or relative to the repo root.
pub fn resolve_rom_path(p: &str) -> Result<PathBuf> {
    let path = Path::new(p);
    if path.is_absolute() && path.exists() {
        return Ok(path.to_path_buf());
    }
    if let Some(dir) = crate::tests_dir() {
        let c = dir.join(path);
        if c.exists() {
            return Ok(c);
        }
    }
    let c = crate::repo_root().join(path);
    if c.exists() {
        return Ok(c);
    }
    Err(anyhow!("ROM not found: {p} (NES_TESTS_DIR={:?})", crate::tests_dir()))
}

/// Run up to `frames` frames applying `script`, then evaluate `check`. Blargg-protocol ROMs stop
/// as soon as they report a final status.
pub fn run_and_check(nes: &mut Nes, frames: u32, script: &InputScript, check: Check, expect: Option<&str>) -> Result<RunOutcome> {
    run_and_check_capture(nes, frames, script, check, expect, None)
}

/// `run_and_check`, appending every audio sample to `capture` when given.
pub fn run_and_check_capture(
    nes: &mut Nes,
    frames: u32,
    script: &InputScript,
    check: Check,
    expect: Option<&str>,
    mut capture: Option<&mut Vec<[i16; 2]>>,
) -> Result<RunOutcome> {
    let mut audio_frames = 0;
    let mut audio = Vec::new();
    let mut reset_at: Option<u32> = None;
    let mut reset_done = false;
    let mut done_at = None;
    let mut ran = 0;
    for f in 0..frames {
        if !script.is_empty() {
            let b = script.buttons_at(f)?;
            nes.set_buttons(0, b[0]);
            nes.set_buttons(1, b[1]);
            if let Some(z) = script.zapper_at(f) {
                nes.set_zapper(Some(z));
            }
            if script.reset_at(f) {
                nes.reset();
            }
        }
        if reset_at == Some(f) {
            if std::env::var_os("NES_DEBUG_RESET").is_some() {
                eprintln!("reset at frame {f}: {}", cpu_state_line(nes));
            }
            nes.reset();
            reset_at = None;
            reset_done = true;
        }
        let stop = nes.run_frame();
        ran = f + 1;
        audio.clear();
        nes.drain_audio(&mut audio);
        if audio_active(&audio) {
            audio_frames += 1;
        }
        if let Some(c) = capture.as_deref_mut() {
            c.extend_from_slice(&audio);
        }
        if check == Check::Nestest {
            return Err(anyhow!("nestest is checked with --check nestest through nestest::run, not frames"));
        }
        if matches!(check, Check::Auto | Check::Blargg) {
            if reset_done && blargg_status(nes) != Some(0x81) {
                reset_done = false;
            }
            match blargg_status(nes) {
                Some(0x80) => {}
                Some(0x81) => {
                    // One press per request: re-arm only after the status has moved off $81.
                    if reset_at.is_none() && !reset_done {
                        // "at least 100 ms": six frames.
                        reset_at = Some(f + 7);
                    }
                }
                Some(_) => {
                    done_at = Some(f);
                    break;
                }
                None => {}
            }
        }
        if stop == StopReason::Jammed && check != Check::None {
            break;
        }
    }
    let result = match check {
        Check::None | Check::Nestest => CheckResult::NotChecked,
        Check::BlarggOld => match nes.peek(0x00F8) {
            1 => CheckResult::Pass("$F8 = 1".into()),
            c => CheckResult::Fail(format!("result code {c} ($F8) after {ran} frames")),
        },
        Check::Auto | Check::Blargg => match (blargg_status(nes), done_at) {
            (Some(0), Some(_)) => {
                let text = blargg_text(nes);
                match expect {
                    Some(e) if !text.contains(e) => CheckResult::Fail(format!("passed but text lacks {e:?}: {text}")),
                    _ => CheckResult::Pass(text),
                }
            }
            (Some(s), Some(_)) => CheckResult::Fail(format!("status ${s:02X}: {}", blargg_text(nes))),
            (Some(s), None) => CheckResult::Fail(format!("no result after {ran} frames (status ${s:02X}): {}", blargg_text(nes))),
            (None, _) if check == Check::Blargg => CheckResult::Fail(format!("no blargg signature at $6001 after {ran} frames")),
            (None, _) => CheckResult::NotChecked,
        },
    };
    Ok(RunOutcome {
        frames: ran,
        hash: fb_hash(nes.framebuffer()),
        cpu_state: cpu_state_line(nes),
        check: result,
        golden_ok: None,
        audio_frames,
        audio_ok: None,
    })
}

/// Run one manifest entry end to end.
pub fn run_entry(file: &GoldenFile, e: &RomEntry) -> Result<RunOutcome> {
    let path = resolve_rom_path(&e.path)?;
    if e.check == Check::Nestest {
        let r = crate::nestest::run(&path, None)?;
        let check = if r.mismatch.is_none() && r.result_ok { CheckResult::Pass(r.summary()) } else { CheckResult::Fail(r.summary()) };
        return Ok(RunOutcome { frames: 0, hash: 0, cpu_state: String::new(), check, golden_ok: None, audio_frames: 0, audio_ok: None });
    }
    let region = match e.region.as_deref() {
        None => None,
        Some("ntsc") => Some(nes_core::Region::Ntsc),
        Some("pal") => Some(nes_core::Region::Pal),
        Some("dendy") => Some(nes_core::Region::Dendy),
        Some(r) => return Err(anyhow!("unknown region {r:?}")),
    };
    let mut rom = crate::load_rom(&path)?;
    if let Some(sub) = e.submapper {
        crate::force_submapper(&mut rom, sub);
    }
    let mut nes = Nes::new(&rom, nes_core::Options { region }).map_err(|e| anyhow!("{e}"))?;
    let mut steps = e.input.clone();
    if let Some(f) = &e.input_file {
        steps.extend(InputScript::load(&crate::repo_root().join(f))?.into_steps());
    }
    let script = InputScript::from_steps(steps);
    let mut out = run_and_check(&mut nes, file.frames_for(e), &script, e.check, e.expect.as_deref())?;
    if let Some(g) = &e.golden {
        let want = u64::from_str_radix(g.trim_start_matches("0x"), 16).map_err(|_| anyhow!("bad golden {g:?}"))?;
        out.golden_ok = Some(want == out.hash);
    }
    if let Some(min) = e.audio_frames_min {
        out.audio_ok = Some(out.audio_frames >= min);
    }
    Ok(out)
}
