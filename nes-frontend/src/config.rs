//! Command line and fixed tuning constants.

use clap::Parser;
use nes_core::Region;
use std::path::PathBuf;
use std::time::Duration;

/// The product name: window title, settings header, docs.
pub const APP_NAME: &str = "Crabapple";

/// Screen dimensions.
pub const SCREEN_W: usize = nes_core::SCREEN_W;
pub const SCREEN_H: usize = nes_core::SCREEN_H;
pub const SCREEN: crate::ui::Screen = crate::ui::Screen { w: SCREEN_W as u32, h: SCREEN_H as u32 };
/// Lines hidden at the top and at the bottom when the overscan is cropped.
pub const OVERSCAN: usize = 8;

/// Emulated frame rate of a region (NTSC 60.0988 Hz, PAL and Dendy 50.007 Hz).
pub fn fps(region: Region) -> f64 {
    nes_core::timing::Timing::for_region(region).fps(region)
}

/// One emulated frame of wall time.
pub fn frame_period(region: Region) -> Duration {
    Duration::from_secs_f64(1.0 / fps(region))
}

/// Audio ring buffer capacity (0.25 s); audio-clocked pacing keeps it near 0.05 s.
pub const AUDIO_BUFFERING: crate::audio::Buffering = crate::audio::Buffering { ring_secs: 0.25, target_secs: 0.05 };
/// Maximum relative speed adjustment applied by audio-clocked pacing (+-2%).
pub const AUDIO_PACE_MAX_ADJUST: f64 = 0.02;

/// Title bar refresh interval.
pub const TITLE_REFRESH: Duration = Duration::from_millis(500);
/// Minimum interval between window presents while fast-forwarding.
pub const FAST_FORWARD_PRESENT: Duration = Duration::from_millis(16);

#[derive(Parser, Debug, Clone)]
#[command(name = "crabapple", about = "Crabapple, an NES emulator", version)]
pub struct Cli {
    /// ROM file: a .nes, or a .zip containing one. Without it the library opens.
    pub rom: Option<PathBuf>,
    /// Fixed picture scale (256x240 * N) and a window that fits it exactly; default: the
    /// 1280x800 design size with the largest whole-number picture that fits.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=10))]
    pub scale: Option<u32>,
    /// Start the ROM from save-state slot N (1-8); an empty or unreadable slot boots normally.
    #[arg(long, value_name = "N", requires = "rom", value_parser = clap::value_parser!(u8).range(1..=8))]
    pub slot: Option<u8>,
    /// Start the ROM from power-on, without the resume point, whatever Settings › Resume says.
    /// The resume point is kept; quitting this run replaces it as usual.
    #[arg(long, requires = "rom")]
    pub no_resume: bool,
    /// Borderless window covering the display, for this run only (nothing is saved).
    #[arg(long, conflicts_with = "scale")]
    pub fullscreen: bool,
    /// The pause menu's QUIT exits the program (code 0) instead of returning to the library.
    #[arg(long)]
    pub exit_on_quit: bool,
    /// Extra library folder (repeatable). The folder of a ROM given on the command line is
    /// always included.
    #[arg(long, value_name = "DIR")]
    pub library: Vec<PathBuf>,
    /// Do not open an audio device; pacing uses the wall clock only.
    #[arg(long)]
    pub no_audio: bool,
    /// Open the audio device but output silence (pacing still follows the audio clock).
    #[arg(long)]
    pub mute: bool,
    /// Run N frames headless, print fps and the framebuffer hash, then exit.
    #[arg(long, value_name = "N")]
    pub bench: Option<u32>,
    /// Disable frame pacing: run as fast as the host allows.
    #[arg(long)]
    pub fullspeed: bool,
    /// Quit after N emulated frames (automated smoke tests).
    #[arg(long, hide = true, value_name = "N")]
    pub exit_after: Option<u64>,
    /// Run without a window: N frames (`--frames`), then print the frame hash and the test-ROM
    /// result (the harness protocol of `nes-test`).
    #[arg(long)]
    pub headless: bool,
    /// Frames to run headless.
    #[arg(long, default_value_t = 600)]
    pub frames: u32,
    /// Headless: write the final frame as PNG.
    #[arg(long, value_name = "PNG")]
    pub dump_screen: Option<PathBuf>,
    /// Write the buttons of the game session as an input script (`nes-test --input`) on quit.
    #[arg(long, value_name = "TOML")]
    pub record_input: Option<PathBuf>,
}

impl Cli {
    /// The command-line ROM picks up where the last session quit (per Settings › Resume): not
    /// when it starts from a slot, nor with `--no-resume`.
    pub fn offers_resume(&self) -> bool {
        self.slot.is_none() && !self.no_resume
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_period_matches_the_ntsc_rate() {
        let ntsc = fps(Region::Ntsc);
        assert!((ntsc - 60.0988).abs() < 1e-3, "{ntsc}");
        let p = frame_period(Region::Ntsc);
        assert!((p.as_secs_f64() - 1.0 / ntsc).abs() < 1e-9);
        assert!((fps(Region::Pal) - 50.007).abs() < 1e-2, "{}", fps(Region::Pal));
    }

    #[test]
    fn slot_flag_needs_a_rom_and_a_slot_in_range() {
        let cli = Cli::try_parse_from(["crabapple", "--slot", "3", "game.nes"]).unwrap();
        assert_eq!(cli.slot, Some(3));
        assert_eq!(Cli::try_parse_from(["crabapple", "game.nes"]).unwrap().slot, None);
        for bad in ["0", "9", "x"] {
            assert!(Cli::try_parse_from(["crabapple", "--slot", bad, "game.nes"]).is_err(), "--slot {bad}");
        }
        assert!(Cli::try_parse_from(["crabapple", "--slot", "2"]).is_err());
    }

    #[test]
    fn no_resume_needs_a_rom_and_turns_the_resume_offer_off() {
        assert!(Cli::try_parse_from(["crabapple", "game.nes"]).unwrap().offers_resume());
        let cli = Cli::try_parse_from(["crabapple", "game.nes", "--no-resume"]).unwrap();
        assert!(cli.no_resume && !cli.offers_resume());
        assert!(!Cli::try_parse_from(["crabapple", "--slot", "2", "game.nes"]).unwrap().offers_resume());
        let cli = Cli::try_parse_from(["crabapple", "game.nes", "--no-resume", "--fullscreen", "--exit-on-quit"]).unwrap();
        assert!(cli.fullscreen && cli.exit_on_quit && !cli.offers_resume());
        assert!(Cli::try_parse_from(["crabapple", "--no-resume"]).is_err());
    }

    #[test]
    fn couch_flags_parse() {
        let cli = Cli::try_parse_from(["crabapple", "game.nes", "--fullscreen", "--exit-on-quit", "--slot", "1"]).unwrap();
        assert!(cli.fullscreen && cli.exit_on_quit);
        let cli = Cli::try_parse_from(["crabapple", "game.nes"]).unwrap();
        assert!(!cli.fullscreen && !cli.exit_on_quit);
        assert!(Cli::try_parse_from(["crabapple", "game.nes", "--fullscreen", "--scale", "3"]).is_err());
    }

    #[test]
    fn headless_command_line_parses() {
        let c = Cli::parse_from(["crabapple", "--headless", "--frames", "60", "--dump-screen", "out.png", "rom.nes"]);
        assert!(c.headless);
        assert_eq!(c.frames, 60);
        assert_eq!(c.dump_screen, Some(PathBuf::from("out.png")));
        assert_eq!(c.rom, Some(PathBuf::from("rom.nes")));
        let c = Cli::parse_from(["crabapple", "--bench", "1200", "--no-audio", "rom.nes"]);
        assert_eq!((c.bench, c.no_audio, c.headless), (Some(1200), true, false));
    }
}
