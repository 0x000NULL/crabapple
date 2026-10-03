//! Crabapple, the desktop player for nes-core: minifb window, cpal audio, gilrs gamepads, and the
//! GUI of the Fruit Basket emulators (library, pause overlay, save states, settings, bench) on the
//! shared `fruit-basket` crates.
//!
//! Layout: `app` (screens and the game session), `ui` (basket-ui: window-resolution rendering),
//! `window` (minifb, input snapshot, letterbox fast path), `input` (NES button masks for two
//! players), `glue` (nes-core behind the generic traits), `pixels` (the colour table),
//! `debug_ui` (hotkeys, register dump, screenshots, title bar), `config` (CLI + constants).
//!
//! `--headless --frames N [--dump-screen out.png] rom.nes` runs without a window through the
//! same harness code as `nes-test` (exit code 0 pass, 1 fail, 2 error); `--bench N` measures
//! the core's speed.
//!
//! Default keys: Z=A X=B RShift=Select Enter=Start arrows=D-pad (player 2: G=A F=B 1=Select
//! 2=Start WASD); Tab (held) fast-forward; Esc/P pause menu; N frame-step; F4 reset; F5 write
//! save; F1/F3 save/load state; F2 save states; F10 dump registers; F11 screenshot; F12 bench.
//! Gamepad defaults: South=A East=B Start Select D-pad (the left stick is always a D-pad too);
//! the first pad connected is player 1, the second player 2. Keys and pad buttons are rebindable
//! in Settings.

mod app;
mod brand;
mod cheatdb;
mod cheats;
mod config;
mod debug_ui;
mod glue;
mod input;
mod ntsc;
mod overlay;
mod pinned;
mod pixels;
mod recent;
mod record;
mod render_tests;
mod rewind;
mod screens;
mod settings;
mod window;

// the generic half of the frontend (fruit-basket), under the module names Strawberry uses
use basket_app::{audio, icon, library, pacing, prefs, saves, slots};
use basket_ui as ui;

use anyhow::{bail, Result};
use clap::Parser;
use config::Cli;
use nes_core::Nes;
use nes_test::checks::{run_and_check, CheckResult};
use nes_test::golden::Check;
use nes_test::input_script::InputScript;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = if cli.headless {
        headless(&cli)
    } else if let Some(n) = cli.bench {
        match &cli.rom {
            Some(rom) => nes_test::build_nes(rom, None).and_then(|mut nes| bench(&mut nes, n)).map(|_| true),
            None => Err(anyhow::anyhow!("--bench needs a ROM")),
        }
    } else {
        run(&cli).map(|_| true)
    };
    match result {
        Ok(true) => ExitCode::from(0),
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `--headless`: run the ROM for `--frames`, print the frame hash and the test-ROM verdict,
/// optionally write the last frame. Returns whether the ROM passed (or was not a test ROM).
fn headless(cli: &Cli) -> Result<bool> {
    let Some(rom) = &cli.rom else { bail!("--headless needs a ROM") };
    let mut nes = nes_test::build_nes(rom, None)?;
    let out = run_and_check(&mut nes, cli.frames, &InputScript::default(), Check::Auto, None)?;
    println!("frames={} fb_hash={:016x}", out.frames, out.hash);
    if let Some(p) = &cli.dump_screen {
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

/// Headless speed measurement; the output format is consumed by performance tracking.
fn bench(nes: &mut Nes, frames: u32) -> Result<()> {
    let t0 = Instant::now();
    for _ in 0..frames {
        nes.run_frame();
        nes.bus.apu.samples.clear();
    }
    let dt = t0.elapsed().as_secs_f64();
    println!("{frames} frames in {dt:.2}s = {:.1} fps (hash {:016x})", frames as f64 / dt, nes_test::fb_hash(nes.framebuffer()));
    Ok(())
}

fn run(cli: &Cli) -> Result<()> {
    let mut app = app::App::new(cli)?;
    let (w, h) = app.initial_window_size();
    let title = match &app.session {
        Some(s) => format!("{} [{}]", s.game, s.code),
        None => config::APP_NAME.to_string(),
    };
    if app.session.is_none() {
        println!("library: {} folder(s)", app.library.folders().len());
    }
    let mut video = if cli.fullscreen {
        window::Video::new_fullscreen(&title, w, h)?
    } else {
        window::Video::new(&title, w, h)?
    };
    video.set_brand_icon(app::App::cache_dir().as_deref());
    app.apply_video(&mut video);
    let (vw, vh) = video.size();
    println!("window: {vw}x{vh}{}", if cli.fullscreen { " (fullscreen)" } else { "" });
    let mut pads = basket_app::pads::Gamepads::new(app.settings.ports());

    while video.is_open() && !app.quit {
        let polls = pads.poll_ports(&[&app.padmap; 4]);
        let input = video.gather_input([&app.keymap, &app.keymap_p2], &polls, Instant::now());
        app.update(&input, &video)?;
        if app.quit {
            break;
        }
        if app.settings_dirty {
            app.apply_settings(&mut video);
            pads.set_ports(app.settings.ports());
        }
        app.render(&mut video)?;
        app.pace();
    }
    let size = video.size();
    app.shutdown(size);
    Ok(())
}
