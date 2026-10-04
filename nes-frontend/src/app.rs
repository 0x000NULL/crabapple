//! Application state machine: which screen is up, the running game session, and the per-frame
//! update/render split that `main.rs` drives.
//!
//! Screens (Strawberry's `docs/gui/SCREENS.md`): Library (01), Game with its pixel pause overlay
//! (02), Save states (03), Settings (04), Bench (D). Only the Game screen (unpaused) and the
//! Bench (running) advance the emulator.

use crate::audio::AudioOut;
use crate::config::{self, Cli, AUDIO_PACE_MAX_ADJUST, FAST_FORWARD_PRESENT, TITLE_REFRESH};
use crate::debug_ui::{self, Hotkey, HotkeyMap, TitleInfo};
use crate::glue::{Machine, NES_SLOTS};
use crate::library::Library;
use crate::cheats::CheatList;
use crate::overlay::pause::{CheatRow, Outcome, PauseMenu};
use crate::overlay::Overlay;
use crate::pacing::{paced_period, FpsCounter, Pacer};
use crate::rewind::Rewind;
use crate::saves::SaveManager;
use crate::screens::bench::{BenchCtx, BenchOutcome, BenchScreen};
use crate::screens::library::{LibraryOutcome, LibraryScreen};
use crate::screens::settings::{SettingsCtx, SettingsOutcome, SettingsScreen};
use crate::screens::states::{StatesCtx, StatesOutcome, StatesScreen};
use crate::settings::{AudioMode, PictureSize, ResumeMode, Settings};
use crate::slots::{self, SlotSet};
use crate::ui::fmt::frames_to_secs;
use crate::ui::input::{Action, KeyMap, PadMap, UiInput};
use crate::ui::{self, Canvas, Fonts, NIGHT};
use crate::window::{Filter, Video};
use anyhow::Result;
use nes_core::{Buttons, Nes, StopReason};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Library,
    Game,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Library,
    Game,
    SaveStates { back: Back },
    Settings { back: Back },
    Bench,
}

pub const TOAST_TIME: Duration = Duration::from_millis(1500);
/// Frames between rewind states (rewinding plays back at this many times real speed).
pub const REWIND_EVERY: u64 = 2;

/// The title a ROM file gives the game: the library's display name of its file name.
pub fn game_title(rom: &Path) -> String {
    let file = rom.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match crate::library::names::from_file_name(&file) {
        Some(n) => n.title,
        None => rom.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "NES".into()),
    }
}

/// A loaded game and everything that runs it.
pub struct Session {
    pub nes: Nes,
    pub rom: PathBuf,
    pub game: String,
    pub code: String,
    /// The library's save id (`battery` / `none`).
    pub save: String,
    pub saves: SaveManager,
    pub slots: SlotSet,
    pub audio: Option<AudioOut>,
    pub pacer: Pacer,
    pub fps: FpsCounter,
    /// The emulated frame rate of the game's region.
    pub rate: f64,
    pub paused: bool,
    pub fast: bool,
    was_fast: bool,
    /// Frames emulated in this session (also the autosave clock).
    pub frames: u64,
    samples: Vec<[i16; 2]>,
    last_present: Instant,
    last_title: Instant,
    pub started: Instant,
    pub menu: Option<PauseMenu>,
    pub toast: Option<(String, Instant)>,
    /// Scratch frame the overlay draws into (never the core's own framebuffer).
    scratch: Vec<u16>,
    /// Host time of the last `step()` and the wall time between the last two steps (Bench).
    pub host_ms: f64,
    pub paced_ms: f64,
    last_step: Option<Instant>,
    /// Frames between `.sav` writes (Settings › Saves).
    pub autosave_frames: u64,
    /// The CPU hit a KIL opcode (reported once).
    pub jammed: bool,
    /// The last seconds of play (Settings › Rewind), and whether the last frame went backwards.
    pub rewind: Rewind,
    rewinding: bool,
    /// A Four Score is plugged in (re-applied every frame, since a state load replaces it).
    pub four_score: bool,
    /// `--record-input`, and the two ports' buttons for the next frame.
    pub recorder: Option<crate::record::Recorder>,
    last_masks: [u8; 2],
    /// The live input (pads, Four Score pads, Zapper), re-applied after every state load.
    input: (u16, u16),
    zapper: Option<nes_core::Zapper>,
    /// Frames run ahead of the real one and shown in its place (Settings › Run-ahead, 0-2).
    pub run_ahead: u8,
    /// The game's Game Genie codes, and whether they changed since the pause menu opened.
    pub cheats: CheatList,
    cheats_changed: bool,
    /// The bundled database's cheats for this game (the pause menu's CHEAT LIST).
    pub db_cheats: Vec<crate::cheatdb::DbCheat>,
    /// RESUME / START OVER is showing over this picture (the place the last session quit).
    pub resume_prompt: Option<Vec<u16>>,
}

impl Session {
    pub fn new(rom: &Path, audio_mode: AudioMode, device: Option<&str>, volume: u8) -> Result<Self> {
        let mut nes = nes_test::build_nes(rom, None)?;
        let game = game_title(rom);
        let code = crate::glue::code_of(nes.crc32);
        let battery = nes.save_data().is_some();
        let save = crate::glue::save_kind(battery).to_string();
        println!("rom: {game} [{code}] {:?}, {}", nes.region, crate::glue::save_name(&save));
        crate::pixels::set_region(nes.region);
        let saves = SaveManager::new(nes_test::save_path_for(rom));
        match saves.load(&mut Machine(&mut nes)) {
            Ok(true) => println!("loaded save {}", saves.path().display()),
            Ok(false) => {}
            Err(e) => eprintln!("warning: {e:#}"),
        }
        let slots = crate::glue::scan_slots(rom);
        let cheats = CheatList::load(rom);
        nes.set_cheats(&cheats.active());
        let db_cheats = crate::cheatdb::lookup(nes.crc32, rom);
        let audio = if audio_mode == AudioMode::Off {
            None
        } else {
            match AudioOut::open_on(nes.audio_rate() as f64, audio_mode == AudioMode::Muted, device, config::AUDIO_BUFFERING) {
                Ok(a) => {
                    a.set_gain(crate::audio::volume_gain(volume));
                    Some(a)
                }
                Err(e) => {
                    eprintln!("warning: audio unavailable ({e:#}); running without sound");
                    None
                }
            }
        };
        let now = Instant::now();
        let rate = nes.bus.timing.fps(nes.region);
        Ok(Session {
            nes,
            rom: rom.to_path_buf(),
            game,
            code,
            save,
            saves,
            slots,
            audio,
            pacer: Pacer::new(),
            fps: FpsCounter::new(),
            rate,
            paused: false,
            fast: false,
            was_fast: false,
            frames: 0,
            samples: Vec::with_capacity(4096),
            last_present: now,
            last_title: now,
            started: now,
            menu: None,
            toast: None,
            scratch: vec![0u16; config::SCREEN_W * config::SCREEN_H],
            host_ms: 0.0,
            paced_ms: 0.0,
            last_step: None,
            autosave_frames: 60,
            jammed: false,
            rewind: Rewind::new(0),
            rewinding: false,
            four_score: false,
            recorder: None,
            last_masks: [0; 2],
            input: (0, 0),
            zapper: None,
            run_ahead: 0,
            cheats,
            cheats_changed: false,
            db_cheats,
            resume_prompt: None,
        })
    }

    /// Run one emulated frame and feed audio/saves; `fast` drops audio.
    pub fn step(&mut self) {
        let t0 = Instant::now();
        if let Some(last) = self.last_step {
            self.paced_ms = t0.duration_since(last).as_secs_f64() * 1000.0;
        }
        self.last_step = Some(t0);
        if self.rewinding {
            self.rewinding = false;
            self.resync();
        }
        if let Some(r) = &mut self.recorder {
            r.frame(self.frames, self.last_masks);
        }
        let stop = self.nes.run_frame();
        if self.rewind.enabled() && self.frames.is_multiple_of(REWIND_EVERY) {
            self.rewind.push(self.nes.save_state());
        }
        self.host_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.frames += 1;
        if stop == StopReason::Jammed && !self.jammed {
            self.jammed = true;
            self.show_toast("CPU JAMMED");
        }
        self.nes.drain_audio(&mut self.samples);
        if let Some(a) = &mut self.audio {
            if !self.fast {
                a.set_src_rate(self.nes.audio_rate() as f64);
                a.push(&self.samples);
            }
        }
        self.samples.clear();
        self.saves.poll(&mut Machine(&mut self.nes));
        if self.frames.is_multiple_of(self.autosave_frames.max(1)) {
            self.flush_save();
        }
        self.run_ahead_frames();
        self.fps.tick();
    }

    /// Run-ahead: from the real frame just played, run `run_ahead` more with the same input,
    /// keep their picture and throw away their sound, then load the real frame back. The
    /// game reacts to a press `run_ahead` frames sooner on screen; recording, rewind and
    /// saves only ever see real frames. `load_state` keeps the live frame buffer.
    fn run_ahead_frames(&mut self) {
        if self.run_ahead == 0 || self.fast || self.jammed {
            return;
        }
        let real = self.nes.save_state();
        for _ in 0..self.run_ahead {
            self.nes.run_frame();
        }
        self.nes.drain_audio(&mut self.samples);
        self.samples.clear();
        if self.nes.load_state(&real).is_ok() {
            self.reapply_input();
        }
    }

    /// A state load brings back the input of the moment it was saved: put the live one back.
    fn reapply_input(&mut self) {
        let (mask, extra) = self.input;
        self.set_buttons(mask, extra);
        self.nes.set_zapper(self.zapper);
    }

    pub fn flush_save(&mut self) {
        match self.saves.flush(&mut Machine(&mut self.nes)) {
            Ok(true) => println!("save written: {}", self.saves.path().display()),
            Ok(false) => {}
            Err(e) => eprintln!("save failed: {e:#}"),
        }
    }

    /// Audio queue reset after a state load or a fast-forward edge.
    pub fn resync(&mut self) {
        if let Some(a) = &mut self.audio {
            a.flush();
        }
        self.pacer.reset();
        self.fps.reset();
    }

    pub fn set_fast(&mut self, fast: bool) {
        self.fast = fast && !self.paused;
        if self.fast != self.was_fast {
            self.resync();
            self.was_fast = self.fast;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            if !paused {
                self.pacer.reset();
                self.fps.reset();
            }
        }
    }

    /// Play one frame backwards: load the newest rewind state and run a frame from it (the
    /// picture is not part of a state), without sound. False when there is nothing left.
    pub fn rewind_step(&mut self) -> bool {
        if !self.rewinding {
            // the newest state is this frame (or the one before): start one further back
            self.rewind.pop();
        }
        let Some(state) = self.rewind.pop() else { return false };
        if self.nes.load_state(&state).is_err() {
            self.rewind.clear();
            return false;
        }
        if let Some(r) = &mut self.recorder {
            r.diverged(self.frames, "rewound");
        }
        self.rewinding = true;
        self.jammed = false;
        self.reapply_input();
        self.nes.run_frame();
        self.nes.drain_audio(&mut self.samples);
        self.samples.clear();
        self.fps.tick();
        true
    }

    /// Seconds of rewind to keep (0 = off).
    pub fn set_rewind_seconds(&mut self, secs: u32) {
        self.rewind.set_capacity((secs as f64 * self.rate / REWIND_EVERY as f64).round() as usize);
    }

    /// The players' buttons: player 1 in the low byte of `mask`, player 2 in the high one
    /// (`Video::gather_input`); players 3 and 4 likewise in `extra` (read only through a Four
    /// Score).
    pub fn set_buttons(&mut self, mask: u16, extra: u16) {
        self.nes.set_buttons(0, Buttons(mask as u8));
        self.nes.set_buttons(1, Buttons((mask >> 8) as u8));
        self.last_masks = [mask as u8, (mask >> 8) as u8];
        self.input = (mask, extra);
        self.nes.set_buttons(2, Buttons(extra as u8));
        self.nes.set_buttons(3, Buttons((extra >> 8) as u8));
        // a state load brings back whatever was plugged in when it was saved
        self.nes.set_four_score(self.four_score);
    }

    /// Plug the Zapper into port 2 (`None`: player 2's pad).
    pub fn set_zapper(&mut self, z: Option<nes_core::Zapper>) {
        self.zapper = z;
        self.nes.set_zapper(z);
    }

    /// Press the console's reset button.
    pub fn reset(&mut self) {
        self.flush_save();
        if let Some(r) = &mut self.recorder {
            r.reset(self.frames);
        }
        self.nes.reset();
        self.jammed = false;
        self.resync();
    }

    /// Play time as the design counts it: frames rendered by the machine.
    pub fn play_secs(&self) -> u64 {
        frames_to_secs(self.nes.bus.ppu.frame, self.rate)
    }

    /// The cheat list as the pause menu shows it.
    pub fn cheat_rows(&self) -> Vec<CheatRow> {
        self.cheats
            .entries
            .iter()
            .map(|e| CheatRow { label: e.label().to_string(), code: e.code.clone(), on: e.on, bad: e.parsed().is_none() })
            .collect()
    }

    /// The database's cheats as the CHEAT LIST shows them: on when the game's codes have it on.
    pub fn browse_rows(&self) -> Vec<CheatRow> {
        self.db_cheats
            .iter()
            .map(|d| {
                let on = self.cheats.entries.iter().any(|e| e.on && same_code(&e.code, &d.code));
                CheatRow { label: d.name.clone(), code: d.code.clone(), on, bad: false }
            })
            .collect()
    }

    /// CHEAT LIST's A: switch database cheat `i` on or off, adding it to the game's codes the
    /// first time.
    pub fn browse_toggle(&mut self, i: usize) {
        let Some(d) = self.db_cheats.get(i) else { return };
        match self.cheats.entries.iter().position(|e| same_code(&e.code, &d.code)) {
            Some(k) => self.cheats.toggle(k),
            None => {
                let (code, name) = (d.code.clone(), d.name.clone());
                self.cheats.add(&code, &name);
            }
        }
    }

    /// Plug in the codes switched on and write the file.
    pub fn cheats_edited(&mut self) -> Result<()> {
        self.nes.set_cheats(&self.cheats.active());
        self.cheats_changed = true;
        self.cheats.save()
    }

    /// "2 CHEATS ON" (or OFF) once the menu closes, when the codes changed.
    fn cheats_summary(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.cheats_changed) {
            return None;
        }
        Some(match self.cheats.active().len() {
            0 => "CHEATS OFF".to_string(),
            1 => "1 CHEAT ON".to_string(),
            n => format!("{n} CHEATS ON"),
        })
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        let text = text.into();
        println!("{text}");
        self.toast = Some((text, Instant::now()));
    }

    /// Save the machine into `slot`; reports through the pause bar or a toast.
    pub fn save_slot(&mut self, slot: u8) -> Result<()> {
        let play = self.play_secs();
        let meta = NES_SLOTS.save(&Machine(&mut self.nes), &self.rom, slot, play)?;
        self.slots.set(meta);
        Ok(())
    }

    /// `--slot N`: load `slot` into the freshly booted machine. A failed load leaves the boot
    /// untouched (the core swaps in the decoded state only on success), so play goes on from it.
    pub fn load_start_slot(&mut self, slot: u8) -> bool {
        match self.load_slot(slot) {
            Ok(()) => {
                println!("loaded slot {slot}");
                true
            }
            Err(e) => {
                eprintln!("error: slot {slot}: {e}; starting from a fresh boot");
                false
            }
        }
    }

    pub fn load_slot(&mut self, slot: u8) -> Result<(), slots::SlotError> {
        let meta = NES_SLOTS.load(&mut Machine(&mut self.nes), &self.rom, slot)?;
        self.slots.set(meta);
        self.state_loaded();
        Ok(())
    }

    fn state_loaded(&mut self) {
        if let Some(r) = &mut self.recorder {
            r.diverged(self.frames, "a save state was loaded");
        }
        self.jammed = false;
        self.reapply_input();
        self.resync();
    }

    /// Keep the place on quitting (`RESUME_SLOT`, never one of the eight).
    pub fn save_resume(&mut self) -> Result<()> {
        let play = self.play_secs();
        NES_SLOTS.save(&Machine(&mut self.nes), &self.rom, crate::glue::RESUME_SLOT, play)?;
        Ok(())
    }

    /// The picture of a loadable resume state, if there is one.
    pub fn resume_picture(&self) -> Option<Vec<u16>> {
        match NES_SLOTS.read_meta(&self.rom, crate::glue::RESUME_SLOT) {
            Ok(m) if m.broken.is_none() => Some(m.frame_full),
            Ok(m) => {
                eprintln!("resume: {}", m.broken.unwrap_or_default());
                None
            }
            Err(_) => None,
        }
    }

    /// Go back to where the last session quit.
    pub fn load_resume(&mut self) -> Result<(), slots::SlotError> {
        NES_SLOTS.load(&mut Machine(&mut self.nes), &self.rom, crate::glue::RESUME_SLOT)?;
        self.state_loaded();
        Ok(())
    }

    /// At the start of a game: resume straight away, or show the prompt, when there is a place
    /// to resume.
    pub fn offer_resume(&mut self, mode: ResumeMode) {
        if mode == ResumeMode::Off {
            return;
        }
        let Some(picture) = self.resume_picture() else { return };
        if mode == ResumeMode::Always {
            self.answer_resume(true);
        } else {
            self.set_paused(true);
            self.resume_prompt = Some(picture);
        }
    }

    /// The prompt's answer: resume (true) or start over; play starts either way.
    pub fn answer_resume(&mut self, resume: bool) {
        self.resume_prompt = None;
        self.set_paused(false);
        if resume {
            match self.load_resume() {
                Ok(()) => self.show_toast("RESUMED"),
                Err(e) => {
                    eprintln!("resume: {e}");
                    self.show_toast("COULDN'T RESUME");
                }
            }
        }
    }

    pub fn title(&self) -> String {
        debug_ui::format_title(&TitleInfo {
            game: &self.game,
            code: &self.code,
            fps: self.fps.fps,
            paused: self.paused,
            fast_forward: self.fast,
            audio: self.audio.as_ref().map(|a| (a.device_rate(), a.underruns())),
        })
    }

    /// The frame to present: the live framebuffer, or a copy with the overlay drawn on it.
    fn frame_to_present(&mut self, now: Instant) -> &[u16] {
        if let Some((_, t)) = self.toast {
            if now.duration_since(t) >= TOAST_TIME {
                self.toast = None;
            }
        }
        if self.menu.is_none() && self.toast.is_none() && self.resume_prompt.is_none() {
            return self.nes.framebuffer();
        }
        match &self.resume_prompt {
            Some(p) if p.len() == self.scratch.len() => self.scratch.copy_from_slice(p),
            _ => self.scratch.copy_from_slice(self.nes.framebuffer()),
        }
        let mut o = Overlay::new(&mut self.scratch);
        if self.resume_prompt.is_some() {
            o.dim();
            crate::overlay::resume::draw(&mut o);
        } else if let Some(menu) = &self.menu {
            o.dim();
            let infos = crate::overlay::pause::slot_infos(&self.slots);
            menu.draw(&mut o, &infos, now);
        } else if let Some((text, _)) = &self.toast {
            o.toast(text);
        }
        &self.scratch[..]
    }
}

/// Two cheat codes are the same one, whatever their case, spacing or dashes.
fn same_code(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    norm(a) == norm(b)
}

/// After a cheat-list change: plug the codes in, write the file, refresh the menu's rows.
fn cheats_edited(s: &mut Session, menu: &mut PauseMenu, now: Instant) {
    if let Err(e) = s.cheats_edited() {
        eprintln!("cheats: {e:#}");
        menu.show_message("CHEATS NOT SAVED", now);
    }
    menu.cheats = s.cheat_rows();
    menu.browse = s.browse_rows();
}

/// Run-time options: the command line plus what the settings file resolved to.
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub fullspeed: bool,
    pub exit_after: Option<u64>,
    /// Fixed picture scale (`--scale N` or Settings › Picture size); None = largest that fits.
    pub scale: Option<u32>,
    /// `--scale N` was given: the window opens at exactly the picture's size.
    pub exact_window: bool,
    /// `--record-input FILE`: record the next game session's buttons.
    pub record_input: Option<PathBuf>,
    /// `--fullscreen`: borderless at the display size for this run (the window size isn't saved).
    pub fullscreen: bool,
    /// `--exit-on-quit`: the pause menu's QUIT ends the program instead of opening the library.
    pub exit_on_quit: bool,
}

pub struct App {
    pub screen: Screen,
    pub session: Option<Session>,
    /// Player 1's and player 2's keyboards, and the layout every gamepad shares.
    pub keymap: KeyMap,
    pub keymap_p2: KeyMap,
    pub padmap: PadMap,
    pub hotkeys: HotkeyMap,
    pub opts: RunOptions,
    pub canvas: Canvas,
    pub quit: bool,
    /// Current slot (1..=8): what in-game F1/F3 act on; the last slot used in any menu.
    pub slot_cursor: u8,
    pub bench: BenchScreen,
    pub library: Library,
    library_screen: LibraryScreen,
    /// The games played most recently (the library's RECENT tab).
    recent: crate::recent::Recent,
    /// The window title names the game; in the library it is set once.
    title_is_library: bool,
    pub settings: Settings,
    settings_path: Option<PathBuf>,
    settings_screen: SettingsScreen,
    audio_devices: Vec<String>,
    /// Settings changed: re-apply to the video/audio/session on the next loop iteration.
    pub settings_dirty: bool,
    /// Fast-forward speed limit as a multiple of real time (None = as fast as the host allows).
    pub ff_limit: Option<u32>,
    /// The save-states screen while it is open, and (without a session) the game it shows.
    states: Option<StatesScreen>,
    states_rom: Option<(PathBuf, String, SlotSet)>,
    /// Frame step requested while paused (N).
    step: bool,
    pad_pause: crate::input::PadPause,
}

/// The folder name under the user's config and cache dirs.
pub const APP_DIR: &str = "crabapple";

impl App {
    pub fn new(cli: &Cli) -> Result<Self> {
        let settings_path = Settings::default_path();
        let mut settings = settings_path.as_deref().map(Settings::load).unwrap_or_default();
        settings.apply_cli(cli);
        let scale = match (cli.scale, settings.picture) {
            (Some(n), _) => Some(n),
            (None, PictureSize::Fixed(n)) => Some(n),
            (None, PictureSize::Largest) => None,
        };
        let opts = RunOptions { fullspeed: cli.fullspeed, exit_after: cli.exit_after, scale, exact_window: cli.scale.is_some(), record_input: cli.record_input.clone(), fullscreen: cli.fullscreen, exit_on_quit: cli.exit_on_quit };
        let keymap = settings.to_keymap();
        let keymap_p2 = settings.to_keymap_p2();
        let padmap = settings.to_padmap();
        let hotkeys = settings.to_hotkeys();
        let ff_limit = settings.ff_limit.factor();
        let folders = Self::library_folders(&settings, cli.rom.as_deref());
        let library = Library::new(folders, Self::cache_dir(), std::sync::Arc::new(crate::glue::NesPlatform));
        let mut app = App {
            screen: Screen::Library,
            session: None,
            keymap,
            keymap_p2,
            padmap,
            hotkeys,
            opts,
            canvas: Canvas::new(ui::tokens::layout::DESIGN_W, ui::tokens::layout::DESIGN_H, Fonts::new()),
            quit: false,
            slot_cursor: 1,
            bench: BenchScreen::new(),
            library,
            library_screen: LibraryScreen::new(),
            recent: crate::recent::Recent::load(Self::cache_dir().map(|d| d.join("recent.toml"))),
            title_is_library: false,
            settings,
            settings_path,
            settings_screen: SettingsScreen::new(),
            audio_devices: AudioOut::list_devices(),
            settings_dirty: false,
            ff_limit,
            states: None,
            states_rom: None,
            step: false,
            pad_pause: crate::input::PadPause::default(),
        };
        app.library_screen.set_tab(app.settings.library_tab);
        app.library_screen.set_favourites(&app.settings.favourites);
        app.library_screen.set_recent(&app.recent.paths());
        if let Some(rom) = &cli.rom {
            app.start_game(rom, cli.offers_resume())?;
            app.library_screen.select(rom);
            if let Some(n) = cli.slot {
                app.slot_cursor = n;
                if let Some(s) = app.session.as_mut() {
                    s.load_start_slot(n);
                }
            }
        }
        Ok(app)
    }

    /// `<cache dir>/crabapple`: the library index, title captures and the window icon.
    pub fn cache_dir() -> Option<PathBuf> {
        dirs::cache_dir().map(|d| d.join(APP_DIR))
    }

    /// Settings folders, then the command-line ROM's folder, else `./Games` when it exists.
    fn library_folders(settings: &Settings, rom: Option<&Path>) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = settings.library_folders.clone();
        if let Some(parent) = rom.and_then(|r| r.parent()) {
            let p = if parent.as_os_str().is_empty() { PathBuf::from(".") } else { parent.to_path_buf() };
            if !folders.contains(&p) {
                folders.push(p);
            }
        }
        if folders.is_empty() {
            let games = PathBuf::from("Games");
            if games.is_dir() {
                folders.push(games);
            }
        }
        folders
    }

    fn update_library(&mut self, input: &UiInput) -> Result<()> {
        self.library.poll();
        match self.library_screen.update(input, &self.library) {
            LibraryOutcome::None => {}
            LibraryOutcome::Quit => self.quit = true,
            LibraryOutcome::Play(p) => {
                if let Err(e) = self.start_game(&p, true) {
                    eprintln!("cannot start {}: {e:#}", p.display());
                }
            }
            LibraryOutcome::ResumeLatest(p) => match self.start_game(&p, false) {
                Ok(()) => {
                    let latest = self.session.as_ref().and_then(|s| s.slots.latest().map(|m| m.slot));
                    if let (Some(n), Some(s)) = (latest, self.session.as_mut()) {
                        self.slot_cursor = n;
                        match s.load_slot(n) {
                            Ok(()) => println!("resumed slot {n}"),
                            Err(e) => eprintln!("state load failed: {e}"),
                        }
                    }
                }
                Err(e) => eprintln!("cannot start {}: {e:#}", p.display()),
            },
            LibraryOutcome::OpenStates(p) => self.open_states(Back::Library, Some(&p)),
            LibraryOutcome::ToggleFavourite(p) => {
                let favs = &mut self.settings.favourites;
                match favs.iter().position(|f| *f == p) {
                    Some(i) => {
                        favs.remove(i);
                    }
                    None => favs.push(p),
                }
                self.library_screen.set_favourites(&self.settings.favourites);
                self.save_settings();
            }
            LibraryOutcome::TabChanged(t) => {
                self.settings.library_tab = t;
                self.save_settings();
            }
            LibraryOutcome::OpenFolder(p) => Self::open_folder(&p),
            LibraryOutcome::OpenSettings => {
                self.open_settings(Back::Library);
                // folders are added on the System spread
                self.settings_screen.show_spread(1);
            }
        }
        Ok(())
    }

    /// Show a folder in the desktop's file manager (explorer / open / xdg-open).
    fn open_folder(p: &Path) {
        if !p.is_dir() {
            eprintln!("open folder: {} does not exist", p.display());
            return;
        }
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(e) = std::process::Command::new(program).arg(p).spawn() {
            eprintln!("open folder: {e}");
        }
    }

    /// Boot `rom` and switch to the Game screen. `offer_resume`: a plain start (not one that
    /// loads a slot straight away) picks up where the last session quit, per Settings › Resume.
    pub fn start_game(&mut self, rom: &Path, offer_resume: bool) -> Result<()> {
        let mut s = Session::new(rom, self.settings.audio, self.settings.audio_device.as_deref(), self.settings.volume)?;
        s.autosave_frames = self.settings.autosave_frames;
        s.four_score = self.settings.four_score;
        s.run_ahead = self.settings.run_ahead;
        if !s.cheats.active().is_empty() {
            s.cheats_changed = true;
            if let Some(t) = s.cheats_summary() {
                s.show_toast(t);
            }
        }
        if let Some(p) = self.opts.record_input.take() {
            if s.nes.save_data().is_some_and(|d| d.iter().any(|&b| b != 0)) {
                eprintln!("record-input: this game has a battery save; the harness replays from blank RAM");
            }
            s.recorder = Some(crate::record::Recorder::new(p));
        }
        s.set_rewind_seconds(self.settings.rewind_seconds);
        self.recent.touch(rom, crate::slots::now_secs());
        self.library_screen.set_recent(&self.recent.paths());
        if offer_resume {
            s.offer_resume(self.settings.resume);
        }
        self.title_is_library = false;
        self.slot_cursor = s.slots.latest().map(|m| m.slot).unwrap_or(1);
        self.session = Some(s);
        self.screen = Screen::Game;
        Ok(())
    }

    /// Flush saves and drop the session (QUIT in the pause menu); back to the library.
    pub fn end_game(&mut self) {
        if let Some(mut s) = self.session.take() {
            self.finish_session(&mut s);
            self.library_screen.select(&s.rom);
            self.library_screen.refresh_slots();
        }
        self.title_is_library = false;
        self.screen = Screen::Library;
    }

    /// A session ends (QUIT, or the window closing): keep the place for Resume, write the
    /// battery save, count the play time.
    fn finish_session(&mut self, s: &mut Session) {
        // a session still at the prompt has not played: keep the place it would resume
        if self.settings.resume != ResumeMode::Off && s.frames > 0 && s.resume_prompt.is_none() {
            if let Err(e) = s.save_resume() {
                eprintln!("resume state: {e:#}");
            }
        }
        s.flush_save();
        self.library.record_played(&s.rom, frames_to_secs(s.frames, s.rate));
    }

    /// Initial window size: `--scale N` means exactly the picture at N, else the design size.
    pub fn initial_window_size(&self) -> (usize, usize) {
        match (self.opts.exact_window, self.opts.scale, self.settings.window) {
            (true, Some(s), _) => {
                let (w, h) = self.settings.shape().size_at(s);
                (w as usize, h as usize)
            }
            (_, _, Some((w, h))) if w >= 320 && h >= 240 => (w as usize, h as usize),
            _ => (ui::tokens::layout::DESIGN_W as usize, ui::tokens::layout::DESIGN_H as usize),
        }
    }

    /// Give the window the picture settings (filter, overscan, pixel shape).
    pub fn apply_video(&self, video: &mut Video) {
        video.filter = match self.settings.filter {
            crate::settings::Filter::None => Filter::None,
            crate::settings::Filter::Scanlines => Filter::Scanlines,
            crate::settings::Filter::FrameBlend => Filter::FrameBlend,
            crate::settings::Filter::Ntsc => Filter::Ntsc,
        };
        video.shape = self.settings.shape();
    }

    /// Push the current settings into the video, audio and session; persist them.
    pub fn apply_settings(&mut self, video: &mut Video) {
        self.settings_dirty = false;
        self.opts.scale = match self.settings.picture {
            PictureSize::Fixed(n) => Some(n),
            PictureSize::Largest => None,
        };
        self.apply_video(video);
        self.ff_limit = self.settings.ff_limit.factor();
        if let Some(s) = self.session.as_mut() {
            s.autosave_frames = self.settings.autosave_frames;
            s.four_score = self.settings.four_score;
            s.run_ahead = self.settings.run_ahead;
            s.set_rewind_seconds(self.settings.rewind_seconds);
            let gain = crate::audio::volume_gain(self.settings.volume);
            match self.settings.audio {
                AudioMode::Off => {
                    s.audio = None;
                }
                mode => {
                    let want_device = self.settings.audio_device.clone();
                    let reopen = s.audio.is_none() || s.audio.as_ref().map(|a| a.device_name() != want_device.as_deref().unwrap_or("")).unwrap_or(false) && want_device.is_some();
                    if reopen {
                        match AudioOut::open_on(s.nes.audio_rate() as f64, mode == AudioMode::Muted, want_device.as_deref(), config::AUDIO_BUFFERING) {
                            Ok(a) => s.audio = Some(a),
                            Err(e) => eprintln!("warning: audio unavailable ({e:#})"),
                        }
                        s.resync();
                    }
                    if let Some(a) = s.audio.as_mut() {
                        a.set_muted(mode == AudioMode::Muted);
                        a.set_gain(gain);
                    }
                }
            }
        }
        self.keymap = self.settings.to_keymap();
        self.keymap_p2 = self.settings.to_keymap_p2();
        self.padmap = self.settings.to_padmap();
        self.hotkeys = self.settings.to_hotkeys();
        let rom = self.session.as_ref().map(|s| s.rom.clone());
        let folders = Self::library_folders(&self.settings, rom.as_deref());
        if folders != self.library.folders() {
            self.library = Library::new(folders, Self::cache_dir(), std::sync::Arc::new(crate::glue::NesPlatform));
            self.library_screen = LibraryScreen::new();
        }
        self.save_settings();
    }

    fn save_settings(&self) {
        if let Some(p) = &self.settings_path {
            if let Err(e) = self.settings.save(p) {
                eprintln!("warning: settings not saved: {e:#}");
            }
        }
    }

    /// Open the settings manual from the game or the library.
    pub fn open_settings(&mut self, back: Back) {
        if let Some(s) = self.session.as_mut() {
            s.menu = None;
            s.set_paused(true);
        }
        self.settings_screen.reset();
        let dir = self.session.as_ref().and_then(|s| s.rom.parent().map(|p| p.to_path_buf()));
        self.settings_screen.set_game_dir(dir);
        self.screen = Screen::Settings { back };
    }

    fn update_settings(&mut self, input: &UiInput, back: Back) {
        let outcome = {
            let mut ctx = SettingsCtx {
                settings: &mut self.settings,
                keymaps: [&mut self.keymap, &mut self.keymap_p2],
                padmap: &mut self.padmap,
                hotkeys: &mut self.hotkeys,
                audio_devices: &self.audio_devices,
                rebinding: false,
            };
            self.settings_screen.update(input, &mut ctx)
        };
        match outcome {
            SettingsOutcome::None => {}
            SettingsOutcome::Changed => {
                self.settings.from_keymap(&self.keymap);
                self.settings.from_keymap_p2(&self.keymap_p2);
                self.settings.from_padmap(&self.padmap);
                self.settings.from_hotkeys(&self.hotkeys);
                self.settings_dirty = true;
            }
            SettingsOutcome::Back => {
                self.settings_screen.reset();
                self.go_back(back);
            }
            SettingsOutcome::OpenFolder(p) => Self::open_folder(&p),
        }
    }

    /// Picture scale for the game on a `w` x `h` window.
    pub fn picture_scale(&self, w: u32, h: u32) -> u32 {
        let fit = self.settings.shape().fit_scale(w, h);
        match self.opts.scale {
            Some(s) => s.min(fit).max(1),
            None => fit,
        }
    }

    /// One iteration: react to input, advance the emulator if it is running.
    pub fn update(&mut self, input: &UiInput, video: &Video) -> Result<()> {
        self.step = false;
        match self.screen {
            Screen::Game => self.update_game(input, video)?,
            Screen::Library => self.update_library(input)?,
            Screen::SaveStates { back } => self.update_states(input, back)?,
            Screen::Settings { back } => self.update_settings(input, back),
            Screen::Bench => self.update_bench(input, video)?,
        }
        Ok(())
    }

    /// Open the save-states screen for the running game (or for `rom` from the library).
    pub fn open_states(&mut self, back: Back, rom: Option<&Path>) {
        if let Some(s) = self.session.as_mut() {
            s.menu = None;
            s.set_paused(true);
            self.states_rom = None;
        } else if let Some(rom) = rom {
            self.states_rom = Some((rom.to_path_buf(), game_title(rom), NES_SLOTS.scan(rom)));
        } else {
            return;
        }
        self.states = Some(StatesScreen::new(self.slot_cursor));
        self.screen = Screen::SaveStates { back };
    }

    fn update_states(&mut self, input: &UiInput, back: Back) -> Result<()> {
        let Some(mut screen) = self.states.take() else {
            self.go_back(back);
            return Ok(());
        };
        let outcome = {
            let (slots, game, running) = match (&self.session, &self.states_rom) {
                (Some(s), _) => (&s.slots, s.game.as_str(), true),
                (None, Some((_, name, slots))) => (slots, name.as_str(), false),
                (None, None) => {
                    self.go_back(back);
                    return Ok(());
                }
            };
            let ctx = StatesCtx { slots, game, running };
            let mut o = screen.update(input, &ctx);
            if o == StatesOutcome::None && !screen.dialog_open() && input.pressed(minifb::Key::Escape) {
                o = StatesOutcome::Back;
            }
            o
        };
        self.slot_cursor = screen.selected().clamp(1, 8);
        let mut keep = true;
        match outcome {
            StatesOutcome::None => {}
            StatesOutcome::Back => {
                keep = false;
                self.go_back(back);
            }
            StatesOutcome::Load(n) => {
                self.slot_cursor = n;
                if self.session.is_none() {
                    if let Some((rom, _, _)) = self.states_rom.take() {
                        self.start_game(&rom, false)?;
                    }
                }
                if let Some(s) = self.session.as_mut() {
                    match s.load_slot(n) {
                        Ok(()) => {
                            println!("state loaded from slot {n}");
                            s.set_paused(false);
                            keep = false;
                            self.screen = Screen::Game;
                        }
                        Err(e) => eprintln!("state load failed: {e}"),
                    }
                }
            }
            StatesOutcome::SaveOver(n) => {
                self.slot_cursor = n;
                if let Some(s) = self.session.as_mut() {
                    match s.save_slot(n) {
                        Ok(()) => println!("state saved to slot {n}"),
                        Err(e) => eprintln!("state save failed: {e:#}"),
                    }
                }
            }
            StatesOutcome::Delete(n) => {
                let rom = self.session.as_ref().map(|s| s.rom.clone()).or_else(|| self.states_rom.as_ref().map(|(r, _, _)| r.clone()));
                if let Some(rom) = rom {
                    match slots::delete(&rom, n) {
                        Ok(()) => {
                            println!("deleted slot {n}");
                            if let Some(s) = self.session.as_mut() {
                                s.slots.clear(n);
                            }
                            if let Some((_, _, set)) = self.states_rom.as_mut() {
                                set.clear(n);
                            }
                        }
                        Err(e) => eprintln!("{e:#}"),
                    }
                }
            }
        }
        if keep {
            self.states = Some(screen);
        } else {
            self.states = None;
        }
        Ok(())
    }

    /// Switch to the Bench; the channel mutes apply only from here.
    pub fn open_bench(&mut self) {
        if let Some(s) = self.session.as_mut() {
            s.menu = None;
            s.set_paused(true);
            s.nes.bus.apu.mute = self.bench.channel_mute;
            self.screen = Screen::Bench;
        }
    }

    pub fn close_bench(&mut self) {
        if let Some(s) = self.session.as_mut() {
            s.set_paused(false);
        }
        self.screen = Screen::Game;
    }

    fn update_bench(&mut self, input: &UiInput, video: &Video) -> Result<()> {
        let hotkeys = self.hotkeys.pressed(input);
        let slot = self.slot_cursor;
        if hotkeys.contains(&Hotkey::Bench) {
            self.close_bench();
            return Ok(());
        }
        if self.bench.update(input) == BenchOutcome::MutesChanged {
            if let Some(s) = self.session.as_mut() {
                s.nes.bus.apu.mute = self.bench.channel_mute;
            }
        }
        let Some(s) = self.session.as_mut() else { return Ok(()) };
        for hk in hotkeys {
            match hk {
                Hotkey::Pause => {
                    let p = !s.paused;
                    s.set_paused(p);
                }
                Hotkey::FrameStep => self.step = true,
                Hotkey::DumpIo => debug_ui::dump_io(&s.nes),
                Hotkey::Reset => s.reset(),
                Hotkey::SaveState => match s.save_slot(slot) {
                    Ok(()) => println!("state saved to slot {slot}"),
                    Err(e) => eprintln!("state save failed: {e:#}"),
                },
                Hotkey::LoadState => match s.load_slot(slot) {
                    Ok(()) => println!("state loaded from slot {slot}"),
                    Err(e) => eprintln!("state load failed: {e}"),
                },
                Hotkey::Screenshot => match debug_ui::screenshot(&s.nes, &s.rom) {
                    Ok(p) => println!("screenshot: {}", p.display()),
                    Err(e) => eprintln!("screenshot failed: {e:#}"),
                },
                _ => {}
            }
        }
        s.set_fast(video.is_key_down(self.hotkeys.fast_forward));
        s.set_buttons(input.game_mask, video.extra_mask);
        if !s.paused || self.step {
            s.step();
        }
        Ok(())
    }

    fn go_back(&mut self, back: Back) {
        self.screen = match back {
            Back::Game if self.session.is_some() => {
                if let Some(s) = self.session.as_mut() {
                    s.set_paused(false);
                }
                Screen::Game
            }
            _ => Screen::Library,
        };
    }

    fn update_game(&mut self, input: &UiInput, video: &Video) -> Result<()> {
        let mut hotkeys: Vec<Hotkey> = self.hotkeys.pressed(input);
        let now = Instant::now();
        // the controller route to the pause menu: Guide, or SELECT+START held 1 s
        if self.pad_pause.update(&input.pad_buttons, input.game_mask as u8, now) && !hotkeys.contains(&Hotkey::Pause) {
            hotkeys.push(Hotkey::Pause);
        }
        let slot = self.slot_cursor;
        let Some(s) = self.session.as_mut() else { return Ok(()) };

        // --- resume prompt: A (or Enter) resumes, B (or Esc) starts over ------------------------
        if s.resume_prompt.is_some() {
            if input.action(Action::Confirm) || input.action(Action::Start) {
                s.answer_resume(true);
            } else if input.action(Action::Back) || hotkeys.contains(&Hotkey::Pause) {
                s.answer_resume(false);
            }
            return Ok(());
        }

        // --- pause menu ----------------------------------------------------------------------
        if let Some(mut menu) = s.menu.take() {
            if menu.typing() {
                hotkeys.clear();
            }
            let mut keep = true;
            if hotkeys.contains(&Hotkey::Pause) {
                keep = false;
            }
            if hotkeys.contains(&Hotkey::Bench) {
                s.menu = Some(menu);
                self.open_bench();
                return Ok(());
            }
            if hotkeys.contains(&Hotkey::SaveStates) {
                s.menu = Some(menu);
                self.open_states(Back::Game, None);
                return Ok(());
            }
            if hotkeys.contains(&Hotkey::FrameStep) {
                self.step = true;
            }
            let infos = crate::overlay::pause::slot_infos(&s.slots);
            match menu.handle(input, &infos, now) {
                Outcome::None => {}
                Outcome::Resume => keep = false,
                Outcome::SaveSlot(n) => {
                    self.slot_cursor = n;
                    match s.save_slot(n) {
                        Ok(()) => menu.show_message(format!("SAVED TO SLOT {n}"), now),
                        Err(e) => {
                            eprintln!("state save failed: {e:#}");
                            menu.show_message(format!("SAVE FAILED: {e}"), now);
                        }
                    }
                }
                Outcome::LoadSlot(n) => {
                    self.slot_cursor = n;
                    match s.load_slot(n) {
                        Ok(()) => {
                            println!("state loaded from slot {n}");
                            keep = false;
                        }
                        Err(e) => {
                            eprintln!("state load failed: {e}");
                            menu.show_message(format!("LOAD FAILED: {e}"), now);
                        }
                    }
                }
                Outcome::Reset => {
                    s.reset();
                    s.show_toast("RESET");
                    keep = false;
                }
                Outcome::Settings => {
                    s.menu = Some(menu);
                    self.open_settings(Back::Game);
                    return Ok(());
                }
                Outcome::Bench => {
                    self.open_bench();
                    return Ok(());
                }
                Outcome::ToggleCheat(i) => {
                    s.cheats.toggle(i);
                    cheats_edited(s, &mut menu, now);
                }
                Outcome::DeleteCheat(i) => {
                    s.cheats.remove(i);
                    cheats_edited(s, &mut menu, now);
                }
                Outcome::BrowseCheat(i) => {
                    s.browse_toggle(i);
                    cheats_edited(s, &mut menu, now);
                }
                Outcome::AddCheat(code, name) => {
                    s.cheats.add(&code, &name);
                    cheats_edited(s, &mut menu, now);
                    menu.cheat_added();
                }
                Outcome::Quit => {
                    self.end_game();
                    if self.opts.exit_on_quit {
                        self.quit = true;
                    }
                    return Ok(());
                }
            }
            if keep {
                s.menu = Some(menu);
            } else {
                s.set_paused(false);
                if let Some(t) = s.cheats_summary() {
                    s.show_toast(t);
                }
            }
            if self.step {
                s.step();
            }
            return Ok(());
        }

        // --- hotkeys while playing -------------------------------------------------------------
        for hk in hotkeys {
            match hk {
                Hotkey::Pause => {
                    s.set_paused(true);
                    let mut menu = PauseMenu::new(slot);
                    menu.cheats = s.cheat_rows();
                    menu.browse = s.browse_rows();
                    s.menu = Some(menu);
                }
                Hotkey::FrameStep => self.step = s.paused,
                Hotkey::DumpIo => debug_ui::dump_io(&s.nes),
                Hotkey::Screenshot => match debug_ui::screenshot(&s.nes, &s.rom) {
                    Ok(p) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        s.show_toast(format!("SCREENSHOT {name}"));
                    }
                    Err(e) => eprintln!("screenshot failed: {e:#}"),
                },
                Hotkey::SaveNow => match s.saves.force_write(&mut Machine(&mut s.nes)) {
                    Ok(true) => s.show_toast(".SAV WRITTEN"),
                    Ok(false) => s.show_toast("NO BATTERY SAVE"),
                    Err(e) => eprintln!("save failed: {e:#}"),
                },
                Hotkey::SaveState => match s.save_slot(slot) {
                    Ok(()) => s.show_toast(format!("SAVED TO SLOT {slot}")),
                    Err(e) => eprintln!("state save failed: {e:#}"),
                },
                Hotkey::LoadState => match s.load_slot(slot) {
                    Ok(()) => s.show_toast(format!("LOADED SLOT {slot}")),
                    Err(e) => {
                        eprintln!("state load failed: {e}");
                        s.show_toast(format!("LOAD FAILED: {e}"));
                    }
                },
                Hotkey::Reset => {
                    s.reset();
                    s.show_toast("RESET");
                }
                Hotkey::Bench => {
                    self.open_bench();
                    return Ok(());
                }
                Hotkey::SaveStates => {
                    self.open_states(Back::Game, None);
                    return Ok(());
                }
                // held, not pressed: read below
                Hotkey::Rewind => {}
            }
        }
        let rewinding = !s.paused && self.hotkeys.key_for(Hotkey::Rewind).is_some_and(|k| video.is_key_down(k));
        s.set_fast(video.is_key_down(self.hotkeys.fast_forward) && !rewinding);
        s.set_buttons(input.game_mask, video.extra_mask);
        s.set_zapper(if self.settings.zapper { video.zapper() } else { None });
        if rewinding {
            s.rewind_step();
        } else if !s.paused || self.step {
            s.step();
            if self.opts.exit_after.is_some_and(|n| s.frames >= n) {
                self.quit = true;
            }
        }
        Ok(())
    }

    /// Draw the current screen and present it.
    pub fn render(&mut self, video: &mut Video) -> Result<()> {
        let (w, h) = video.size();
        video.set_crosshair(self.settings.zapper && self.screen == Screen::Game && self.session.as_ref().is_some_and(|s| s.menu.is_none()));
        match self.screen {
            Screen::Game => {
                let scale = self.picture_scale(w as u32, h as u32);
                let Some(s) = self.session.as_mut() else { return Ok(()) };
                let now = Instant::now();
                if !s.fast || s.last_present.elapsed() >= FAST_FORWARD_PRESENT {
                    video.video_phase = s.nes.video_phase();
                    let fb = s.frame_to_present(now);
                    video.present_game(fb, scale, NIGHT.bg)?;
                    s.last_present = Instant::now();
                } else {
                    video.poll();
                }
                if s.last_title.elapsed() >= TITLE_REFRESH {
                    video.set_title(&s.title());
                    s.last_title = Instant::now();
                }
            }
            Screen::SaveStates { .. } => {
                self.canvas.resize(w as u32, h as u32);
                let (slots, game, running) = match (&self.session, &self.states_rom) {
                    (Some(s), _) => (&s.slots, s.game.as_str(), true),
                    (None, Some((_, name, slots))) => (slots, name.as_str(), false),
                    (None, None) => return Ok(()),
                };
                let ctx = StatesCtx { slots, game, running };
                if let Some(screen) = self.states.as_mut() {
                    screen.render(&mut self.canvas, &ctx);
                }
                video.present_canvas(&self.canvas)?;
            }
            Screen::Settings { .. } => {
                self.canvas.resize(w as u32, h as u32);
                let ctx = SettingsCtx {
                    settings: &mut self.settings,
                    keymaps: [&mut self.keymap, &mut self.keymap_p2],
                    padmap: &mut self.padmap,
                    hotkeys: &mut self.hotkeys,
                    audio_devices: &self.audio_devices,
                    rebinding: false,
                };
                self.settings_screen.render(&mut self.canvas, &ctx);
                video.present_canvas(&self.canvas)?;
            }
            Screen::Library => {
                self.canvas.resize(w as u32, h as u32);
                self.library.poll();
                self.library_screen.render(&mut self.canvas, &self.library);
                video.present_canvas(&self.canvas)?;
                if !self.title_is_library {
                    video.set_title(config::APP_NAME);
                    self.title_is_library = true;
                }
            }
            Screen::Bench => {
                let Some(s) = self.session.as_mut() else { return Ok(()) };
                self.canvas.resize(w as u32, h as u32);
                let ctx = BenchCtx {
                    nes: &s.nes,
                    code: &s.code,
                    save: &s.save,
                    rate: s.rate,
                    host_ms: s.host_ms,
                    paced_ms: s.paced_ms,
                    audio_underruns: s.audio.as_ref().map(|a| a.underruns()),
                    running: !s.paused,
                };
                self.bench.render(&mut self.canvas, &ctx);
                video.present_canvas(&self.canvas)?;
                if s.last_title.elapsed() >= TITLE_REFRESH {
                    video.set_title(&s.title());
                    s.last_title = Instant::now();
                }
            }
        }
        Ok(())
    }

    /// Sleep until the next frame is due.
    pub fn pace(&mut self) {
        match (self.screen, self.session.as_mut()) {
            (Screen::Game | Screen::Bench, Some(s)) if !s.paused => {
                if self.opts.fullspeed {
                    return;
                }
                let base_period = config::frame_period(s.nes.region);
                if s.fast {
                    match self.ff_limit {
                        Some(n) if n > 1 => s.pacer.wait(base_period / n),
                        _ => {}
                    }
                    return;
                }
                let period = match (&s.audio, self.settings.pacing) {
                    (Some(a), crate::settings::Pacing::AudioClocked) => paced_period(base_period, a.fill(), a.target_fill(), AUDIO_PACE_MAX_ADJUST),
                    _ => base_period,
                };
                s.pacer.wait(period);
            }
            (_, s) => {
                if let Some(s) = s {
                    s.pacer.reset();
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }

    /// Final save flush, remembered window size and the exit statistics line.
    pub fn shutdown(&mut self, window: (usize, usize)) {
        if !self.opts.exact_window && !self.opts.fullscreen {
            self.settings.window = Some((window.0 as u32, window.1 as u32));
            self.save_settings();
        }
        if let Some(mut s) = self.session.take() {
            self.finish_session(&mut s);
            let audio_stats = match &s.audio {
                Some(a) => format!("audio underruns {}, dropped frames {}", a.underruns(), a.dropped()),
                None => "no audio".to_string(),
            };
            let wall = s.started.elapsed().as_secs_f64();
            println!(
                "exit after {} frames in {wall:.2}s (avg {:.2} fps); late frames {}; sleep margin {:?}; {audio_stats}",
                s.frames,
                s.frames as f64 / wall.max(1e-9),
                s.pacer.late_frames,
                s.pacer.margin()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_file_name() {
        assert_eq!(game_title(Path::new("C:/Games/Super Mario Bros. (World).nes")), "Super Mario Bros.");
        assert_eq!(game_title(Path::new("nestest.nes")), "nestest");
    }

    #[test]
    fn start_slot_loads_a_saved_state_and_an_empty_one_keeps_the_boot() {
        let dir = std::env::temp_dir().join(format!("crabapple-slot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Loop (USA).nes");
        std::fs::write(&rom, crate::glue::tests::test_rom(false)).unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        assert!(!s.load_start_slot(4), "empty slot");
        assert_eq!(s.nes.bus.ppu.frame, 0, "the boot is untouched");
        for _ in 0..30 {
            s.step();
        }
        s.save_slot(4).unwrap();
        let frame = s.nes.bus.ppu.frame;
        let mut fresh = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        assert!(fresh.load_start_slot(4));
        assert_eq!(fresh.nes.bus.ppu.frame, frame, "booted from slot 4");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// NROM that writes its NMI count into the backdrop colour, so every frame looks different.
    fn counting_rom() -> Vec<u8> {
        let mut rom = vec![0u8; 16 + 0x4000 + 0x2000];
        rom[0..4].copy_from_slice(b"NES\x1A");
        rom[4] = 1;
        rom[5] = 1;
        #[rustfmt::skip]
        let code: &[u8] = &[
            0xA9, 0x80, 0x8D, 0x00, 0x20, // LDA #$80; STA $2000 (NMI on)
            0x4C, 0x05, 0x80,             // loop: JMP loop
            // NMI ($8008): INC $00; $3F00 = $00 & $3F; scroll 0; background on
            0xE6, 0x00,
            0xA9, 0x3F, 0x8D, 0x06, 0x20, 0xA9, 0x00, 0x8D, 0x06, 0x20,
            0xA5, 0x00, 0x29, 0x3F, 0x8D, 0x07, 0x20,
            0xA9, 0x00, 0x8D, 0x06, 0x20, 0x8D, 0x06, 0x20, 0x8D, 0x05, 0x20, 0x8D, 0x05, 0x20,
            0xA9, 0x08, 0x8D, 0x01, 0x20,
            0x40,                         // RTI
        ];
        let prg = &mut rom[16..16 + 0x4000];
        prg[..code.len()].copy_from_slice(code);
        prg[0x3FFA..0x3FFC].copy_from_slice(&[0x08, 0x80]);
        prg[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0x80]);
        prg[0x3FFE..0x4000].copy_from_slice(&[0x00, 0x80]);
        rom
    }

    #[test]
    fn quitting_keeps_the_place_and_the_next_start_offers_it() {
        let dir = std::env::temp_dir().join(format!("crabapple-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Count (USA).nes");
        std::fs::write(&rom, counting_rom()).unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        s.offer_resume(ResumeMode::Ask);
        assert!(s.resume_prompt.is_none() && !s.paused, "nothing to resume yet");
        for _ in 0..40 {
            s.step();
        }
        s.save_resume().unwrap();
        let place = s.nes.save_state();
        let picture = s.nes.framebuffer().to_vec();
        assert!(s.slots.slots.iter().all(|m| m.is_none()), "not one of the eight slots");
        assert_eq!(crate::glue::scan_slots(&rom).slots.iter().flatten().count(), 0);

        let mut ask = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        ask.offer_resume(ResumeMode::Ask);
        assert!(ask.paused, "the game waits for the answer");
        assert_eq!(ask.resume_prompt.as_deref(), Some(&picture[..]), "over the picture at quitting");
        let shown = ask.frame_to_present(Instant::now()).to_vec();
        assert_ne!(shown, picture, "the prompt is drawn");
        ask.answer_resume(true);
        assert!(!ask.paused && ask.resume_prompt.is_none());
        assert_eq!(ask.nes.save_state(), place, "resumed");

        let mut fresh = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        fresh.offer_resume(ResumeMode::Ask);
        fresh.answer_resume(false);
        assert_eq!(fresh.nes.bus.ppu.frame, 0, "START OVER boots fresh");

        let mut always = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        always.offer_resume(ResumeMode::Always);
        assert!(always.resume_prompt.is_none() && !always.paused);
        assert_eq!(always.nes.save_state(), place);

        let mut off = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        off.offer_resume(ResumeMode::Off);
        assert!(off.resume_prompt.is_none());
        assert_eq!(off.nes.bus.ppu.frame, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_plugs_in_the_games_cheats() {
        let dir = std::env::temp_dir().join(format!("crabapple-cheat-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Loop (USA).nes");
        std::fs::write(&rom, crate::glue::tests::test_rom(false)).unwrap();
        std::fs::write(
            crate::cheats::cheats_path(&rom),
            "[[code]]\ncode = \"8001:00\"\nname = \"Stuck\"\n\n[[code]]\ncode = \"SXIOPO\"\non = false\n",
        )
        .unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        assert_eq!(s.nes.bus.cheats, vec![nes_core::Cheat::parse("8001:00").unwrap()], "only the codes switched on");
        let rows = s.cheat_rows();
        assert_eq!((rows[0].label.as_str(), rows[1].label.as_str(), rows[1].on), ("Stuck", "SXIOPO", false));
        s.cheats.toggle(1);
        s.cheats_edited().unwrap();
        assert_eq!(s.nes.bus.cheats.len(), 2);
        assert_eq!(s.cheats_summary().as_deref(), Some("2 CHEATS ON"));
        assert_eq!(s.cheats_summary(), None, "once per change");
        assert_eq!(crate::cheats::CheatList::load(&rom).active().len(), 2, "written to the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cheat_list_adds_then_switches_database_cheats() {
        let dir = std::env::temp_dir().join(format!("crabapple-cheat-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // found by file name: the test ROM's CRC is in no database
        let rom = dir.join("Super Mario Bros. (World).nes");
        std::fs::write(&rom, crate::glue::tests::test_rom(false)).unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        assert!(s.db_cheats.len() > 100);
        let i = s.db_cheats.iter().position(|d| d.code == "SXIOPO").unwrap();
        assert!(!s.browse_rows()[i].on);
        s.browse_toggle(i);
        s.cheats_edited().unwrap();
        assert!(s.browse_rows()[i].on, "added, switched on");
        assert_eq!(s.cheats.entries.len(), 1);
        assert_eq!(s.cheats.entries[0].name, s.db_cheats[i].name, "named from the list");
        s.browse_toggle(i);
        s.cheats_edited().unwrap();
        assert!(!s.browse_rows()[i].on && s.cheats.entries.len() == 1, "switched off, kept");
        s.cheats.entries[0].code = "sxio-po".into();
        assert!(!s.browse_rows()[i].on);
        s.browse_toggle(i);
        assert_eq!(s.cheats.entries.len(), 1, "the same code however it is written");
        let other = Session::new(&dir.join("Homebrew (World).nes"), AudioMode::Off, None, 10);
        assert!(other.is_err() || other.unwrap().db_cheats.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_ahead_shows_a_later_frame_and_keeps_the_real_one() {
        let dir = std::env::temp_dir().join(format!("crabapple-runahead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Count (USA).nes");
        std::fs::write(&rom, counting_rom()).unwrap();
        let mut plain = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        let mut frames = Vec::new();
        for _ in 0..12 {
            plain.set_buttons(0x0081, 0);
            plain.step();
            frames.push(plain.nes.framebuffer().to_vec());
        }
        assert_ne!(frames[9], frames[10], "the test ROM changes every frame");
        for n in 1..=2u8 {
            let mut ahead = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
            ahead.run_ahead = n;
            let mut replay = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
            for _ in 0..8 {
                ahead.set_buttons(0x0081, 0);
                ahead.step();
                replay.set_buttons(0x0081, 0);
                replay.step();
            }
            assert_eq!(ahead.nes.save_state(), replay.nes.save_state(), "run-ahead {n}: the real machine is untouched");
            assert_eq!(ahead.frames, 8);
            assert_eq!(ahead.nes.framebuffer(), &frames[7 + n as usize][..], "run-ahead {n}: the picture is {n} frames on");
            assert_eq!(ahead.nes.bus.pads.buttons[0].0, 0x81, "the live input is back after the load");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewind_steps_back_through_recent_frames() {
        let dir = std::env::temp_dir().join(format!("crabapple-rewind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Loop (USA).nes");
        std::fs::write(&rom, crate::glue::tests::test_rom(false)).unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        s.set_rewind_seconds(1);
        assert_eq!(s.rewind.len(), 0);
        for _ in 0..200 {
            s.step();
        }
        let cap = (60.0988f64 / REWIND_EVERY as f64).round() as usize;
        assert_eq!(s.rewind.len(), cap, "one second of states");
        let now = s.nes.bus.ppu.frame;
        assert!(s.rewind_step());
        let back = s.nes.bus.ppu.frame;
        assert!(back < now && back + 2 * REWIND_EVERY >= now, "{back} vs {now}");
        while s.rewind_step() {}
        assert!(s.nes.bus.ppu.frame + 55 < now, "about a second back");
        s.step();
        assert!(s.rewind.len() <= 1, "play resumes and records again");
        s.set_rewind_seconds(0);
        assert!(!s.rewind_step(), "off");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_runs_resets_and_saves_slots() {
        let dir = std::env::temp_dir().join(format!("crabapple-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("Loop (USA).nes");
        std::fs::write(&rom, crate::glue::tests::test_rom(true)).unwrap();
        let mut s = Session::new(&rom, AudioMode::Off, None, 10).unwrap();
        assert_eq!((s.game.as_str(), s.save.as_str()), ("Loop", "battery"));
        assert!((s.rate - 60.0988).abs() < 1e-3);
        s.four_score = true;
        s.set_buttons(0x0201, 0x0804);
        assert_eq!(s.nes.bus.pads.buttons[0].0, 0x01);
        assert_eq!(s.nes.bus.pads.buttons[1].0, 0x02, "player 2 in the high byte");
        assert_eq!((s.nes.bus.pads.buttons[2].0, s.nes.bus.pads.buttons[3].0), (0x04, 0x08), "players 3 and 4");
        assert!(s.nes.bus.pads.four_score);
        s.four_score = false;
        s.set_buttons(0x0201, 0);
        assert!(!s.nes.bus.pads.four_score);
        s.set_zapper(Some(nes_core::Zapper { x: 10, y: 20, trigger: true }));
        assert_eq!(s.nes.bus.pads.zapper.map(|z| (z.x, z.y, z.trigger)), Some((10, 20, true)));
        s.set_zapper(None);
        for _ in 0..3 {
            s.step();
        }
        assert_eq!(s.frames, 3);
        s.save_slot(1).unwrap();
        assert!(s.slots.get(1).is_some());
        s.reset();
        assert!(s.load_slot(1).is_ok());
        s.flush_save();
        assert!(nes_test::save_path_for(&rom).is_file(), "battery RAM written beside the ROM");
        // the overlay draws into a copy, never into the core's frame
        let before = s.nes.framebuffer().to_vec();
        s.menu = Some(PauseMenu::new(1));
        let shown = s.frame_to_present(Instant::now()).to_vec();
        assert_ne!(shown, before);
        assert_eq!(s.nes.framebuffer(), &before[..]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
