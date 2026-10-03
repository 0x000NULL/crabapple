//! The settings file: one human-readable TOML file in the user's config folder
//! (`<config dir>/crabapple/settings.toml`).
//!
//! * Loaded at start ([`Settings::load`]): a missing file, a missing key or a malformed value
//!   falls back to the default for that key alone.
//! * Written atomically on change ([`Settings::save`]). Keys this version does not know are kept:
//!   the raw table is read along with the file and the known keys are overlaid on it when saving.
//! * Command-line flags override the file for the run only ([`Settings::apply_cli`]); saving
//!   writes the file's own values back for every setting that still has its overlaid value.
//!
//! Keyboard bindings are stored by key *name* (the text printed on the keycap, see
//! [`crate::ui::input::key_name`]) because `minifb::Key` has no serde support. `[keymap]` is
//! player 1's keyboard, `[keymap_p2]` player 2's; `[gamepad]` is the layout every pad shares and
//! `gamepad_ports` optionally pins pads (gilrs UUIDs) to players 1 and 2.

use crate::config::Cli;
use crate::debug_ui::{Hotkey, HotkeyMap, HOTKEYS};
use crate::input::{default_keymap, default_keymap_p2, default_padmap};
use crate::prefs::take;
pub use crate::prefs::{Hidden, KeyBindings, PadBindings};
use crate::ui::input::{bindable, key_from_name, key_name, KeyMap, PadMap};
use anyhow::Result;
use basket_app::pads::{parse_uuid, Ports};
use minifb::Key;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Size of the game picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureSize {
    /// A whole-number multiple of 256x240 (1..=10; the screen offers 1..=4).
    Fixed(u32),
    /// The largest whole-number scale that fits the window.
    Largest,
}

impl Serialize for PictureSize {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            PictureSize::Fixed(n) => s.serialize_u32(*n),
            PictureSize::Largest => s.serialize_str("largest"),
        }
    }
}

impl<'de> Deserialize<'de> for PictureSize {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            N(u32),
            S(String),
        }
        match Raw::deserialize(d)? {
            Raw::N(n) if (1..=10).contains(&n) => Ok(PictureSize::Fixed(n)),
            Raw::S(s) if s.eq_ignore_ascii_case("largest") => Ok(PictureSize::Largest),
            _ => Err(serde::de::Error::custom("picture must be 1..=10 or \"largest\"")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    None,
    Scanlines,
    FrameBlend,
    Ntsc,
}

/// Shape of a dot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelAspect {
    /// Square dots: whole-number scales in both directions.
    #[default]
    #[serde(rename = "square")]
    Square,
    /// The NTSC television's 8:7 dots: lines stretched by repeating columns.
    #[serde(rename = "8:7")]
    Ntsc,
}

/// Fast-forward speed limit while the fast-forward key is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfLimit {
    X2,
    #[default]
    X4,
    Unlimited,
}

impl FfLimit {
    /// Speed multiple, `None` = no limit.
    pub fn factor(self) -> Option<u32> {
        match self {
            FfLimit::X2 => Some(2),
            FfLimit::X4 => Some(4),
            FfLimit::Unlimited => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    #[default]
    On,
    /// Device open, silence output (pacing still follows the audio clock).
    Muted,
    /// No device; pacing uses the wall clock.
    Off,
}

/// The library's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryTab {
    #[default]
    All,
    Recent,
    Favourites,
}

impl LibraryTab {
    pub const ALL: [LibraryTab; 3] = [LibraryTab::All, LibraryTab::Recent, LibraryTab::Favourites];

    pub fn label(self) -> &'static str {
        match self {
            LibraryTab::All => "All",
            LibraryTab::Recent => "Recent",
            LibraryTab::Favourites => "Favourites",
        }
    }

    /// The next tab (`step` 1) or the previous one (-1), wrapping.
    pub fn step(self, step: i32) -> LibraryTab {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0) as i32;
        Self::ALL[(i + step).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

/// Quitting mid-game keeps the place (`<rom>.s9.state`); what the next start does with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeMode {
    /// Offer RESUME / START OVER.
    #[default]
    Ask,
    /// Resume straight away.
    Always,
    /// Neither keep nor offer it.
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pacing {
    #[default]
    AudioClocked,
    WallClock,
}

/// Every [`Hotkey`], in the order the settings file lists them.
pub const ALL_HOTKEYS: [Hotkey; 11] = [
    Hotkey::Pause,
    Hotkey::FrameStep,
    Hotkey::DumpIo,
    Hotkey::Screenshot,
    Hotkey::SaveNow,
    Hotkey::SaveState,
    Hotkey::LoadState,
    Hotkey::Bench,
    Hotkey::SaveStates,
    Hotkey::Reset,
    Hotkey::Rewind,
];

/// Settings-file name of a hotkey.
pub fn hotkey_id(h: Hotkey) -> &'static str {
    match h {
        Hotkey::Pause => "pause",
        Hotkey::FrameStep => "frame_step",
        Hotkey::DumpIo => "dump_io",
        Hotkey::Screenshot => "screenshot",
        Hotkey::SaveNow => "save_now",
        Hotkey::SaveState => "save_state",
        Hotkey::LoadState => "load_state",
        Hotkey::Bench => "bench",
        Hotkey::SaveStates => "save_states",
        Hotkey::Reset => "reset",
        Hotkey::Rewind => "rewind",
    }
}

/// Hotkey -> key name, plus the held fast-forward key. Escape always pauses and is not stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBindings {
    pub keys: BTreeMap<String, String>,
    pub fast_forward: String,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        Self::from_hotkeys(&HotkeyMap::default())
    }
}

impl HotkeyBindings {
    pub fn from_hotkeys(hk: &HotkeyMap) -> Self {
        let mut keys = BTreeMap::new();
        for h in ALL_HOTKEYS {
            // Escape also pauses but is not rebindable: store the other key.
            let k = hk.keys.iter().find(|(k, x)| *x == h && *k != Key::Escape).map(|(k, _)| *k);
            if let Some(k) = k {
                keys.insert(hotkey_id(h).to_string(), key_name(k));
            }
        }
        HotkeyBindings { keys, fast_forward: key_name(hk.fast_forward) }
    }

    /// The live map; missing or unknown entries keep their default key. Escape pauses always.
    pub fn to_hotkeys(&self) -> HotkeyMap {
        let mut keys = Vec::new();
        for (dk, h) in HOTKEYS {
            if *dk == Key::Escape {
                keys.push((Key::Escape, *h));
                continue;
            }
            let k = self.keys.get(hotkey_id(*h)).and_then(|n| key_from_name(n)).filter(|k| bindable(*k) && *k != Key::Escape);
            keys.push((k.unwrap_or(*dk), *h));
        }
        let fast_forward = key_from_name(&self.fast_forward).filter(|k| bindable(*k)).unwrap_or(Key::Tab);
        HotkeyMap { keys, fast_forward }
    }
}

/// What the file held before the command line was overlaid, and the state right after.
#[derive(Clone, Debug)]
pub struct CliOverlay {
    original: Settings,
    overlaid: Settings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub picture: PictureSize,
    pub filter: Filter,
    /// Hide 8 lines at the top and the bottom.
    pub crop_overscan: bool,
    pub pixel_aspect: PixelAspect,
    pub ff_limit: FfLimit,
    /// 0..=10
    pub volume: u8,
    pub library_folders: Vec<PathBuf>,
    /// `None` = the default output device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_device: Option<String>,
    pub audio: AudioMode,
    pub pacing: Pacing,
    /// Frames between `.sav` writes: 60, 300 or 600.
    pub autosave_frames: u64,
    /// Player 1's keyboard.
    pub keymap: KeyBindings,
    /// Player 2's keyboard.
    pub keymap_p2: KeyBindings,
    pub hotkeys: HotkeyBindings,
    /// Gamepad bindings, by gilrs button name; every pad uses them.
    pub gamepad: PadBindings,
    /// gilrs UUIDs of the pads that drive players 1 and 2, in that order; pads not listed fill
    /// the free players in connection order. Empty = connection order only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gamepad_ports: Vec<String>,
    /// A Zapper in port 2 (aimed with the mouse) instead of player 2's pad.
    pub zapper: bool,
    /// A Four Score: players 3 and 4 on the third and fourth gamepads.
    pub four_score: bool,
    /// Seconds of play kept for rewinding (0 = off).
    pub rewind_seconds: u32,
    /// Frames of run-ahead (0 = off, at most 2).
    pub run_ahead: u8,
    /// Resume where the last session quit.
    pub resume: ResumeMode,
    /// The library tab last shown, and the starred games.
    pub library_tab: LibraryTab,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub favourites: Vec<PathBuf>,
    /// Remembered window size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<(u32, u32)>,
    /// Keys of the file this version does not know; written back on save.
    #[serde(skip)]
    extra: Hidden<toml::Table>,
    /// Set by [`Settings::apply_cli`].
    #[serde(skip)]
    cli: Hidden<Option<Box<CliOverlay>>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            picture: PictureSize::Largest,
            filter: Filter::None,
            crop_overscan: false,
            pixel_aspect: PixelAspect::Square,
            ff_limit: FfLimit::X4,
            volume: 10,
            library_folders: Vec::new(),
            audio_device: None,
            audio: AudioMode::On,
            pacing: Pacing::AudioClocked,
            autosave_frames: 60,
            keymap: KeyBindings::from_keymap(&default_keymap()),
            keymap_p2: KeyBindings::from_keymap(&default_keymap_p2()),
            hotkeys: HotkeyBindings::default(),
            gamepad: PadBindings::from_padmap(&default_padmap()),
            gamepad_ports: Vec::new(),
            zapper: false,
            four_score: false,
            rewind_seconds: 10,
            run_ahead: 0,
            resume: ResumeMode::Ask,
            library_tab: LibraryTab::All,
            favourites: Vec::new(),
            window: None,
            extra: Hidden::default(),
            cli: Hidden::default(),
        }
    }
}

/// Every key this version writes.
const KNOWN_KEYS: [&str; 24] = [
    "picture",
    "filter",
    "crop_overscan",
    "pixel_aspect",
    "ff_limit",
    "volume",
    "library_folders",
    "audio_device",
    "audio",
    "pacing",
    "autosave_frames",
    "keymap",
    "keymap_p2",
    "hotkeys",
    "gamepad",
    "gamepad_ports",
    "zapper",
    "four_score",
    "rewind_seconds",
    "run_ahead",
    "resume",
    "library_tab",
    "favourites",
    "window",
];

impl Settings {
    /// `<config dir>/crabapple/settings.toml`.
    pub fn default_path() -> Option<PathBuf> {
        crate::prefs::config_path(crate::app::APP_DIR)
    }

    /// Load the file. Never fails: a missing file gives the defaults, a missing or malformed key
    /// gives that key's default, unknown keys are kept for [`Settings::save`]. A file that is not
    /// TOML at all is copied to `<name>.bad` and the defaults are used.
    pub fn load(path: &Path) -> Settings {
        let mut s = Settings::default();
        let Some(table) = crate::prefs::read(path) else { return s };
        macro_rules! field {
            ($f:ident) => {
                if let Some(v) = take(&table, stringify!($f)) {
                    s.$f = v;
                }
            };
        }
        field!(picture);
        field!(filter);
        field!(crop_overscan);
        field!(pixel_aspect);
        field!(ff_limit);
        field!(volume);
        field!(library_folders);
        field!(audio_device);
        field!(audio);
        field!(pacing);
        field!(autosave_frames);
        field!(keymap);
        field!(keymap_p2);
        field!(hotkeys);
        field!(gamepad);
        field!(gamepad_ports);
        field!(zapper);
        field!(four_score);
        field!(rewind_seconds);
        field!(run_ahead);
        field!(resume);
        field!(library_tab);
        field!(favourites);
        field!(window);
        s.volume = s.volume.min(10);
        s.autosave_frames = s.autosave_frames.max(1);
        s.rewind_seconds = s.rewind_seconds.min(60);
        s.run_ahead = s.run_ahead.min(2);
        // fill gaps (a hand-written file may name only some buttons)
        s.keymap = KeyBindings::from_keymap(&s.to_keymap());
        s.keymap_p2 = KeyBindings::from_keymap(&s.to_keymap_p2());
        s.hotkeys = HotkeyBindings::from_hotkeys(&s.hotkeys.to_hotkeys());
        s.gamepad = PadBindings::from_padmap(&s.to_padmap());
        s.extra = Hidden(table);
        s
    }

    /// The values to write: the live ones, except that a setting still holding the value the
    /// command line gave it goes back to what the file had.
    fn persistable(&self) -> Settings {
        let mut out = self.clone();
        out.cli = Hidden(None);
        if let Some(c) = &self.cli.0 {
            macro_rules! keep {
                ($($f:ident),*) => { $( if out.$f == c.overlaid.$f { out.$f = c.original.$f.clone(); } )* };
            }
            keep!(picture, audio, library_folders);
        }
        out
    }

    /// Write the file atomically (creating its folder). Unknown keys from the loaded file are
    /// kept; comments in it are not.
    pub fn save(&self, path: &Path) -> Result<()> {
        crate::prefs::write(path, crate::config::APP_NAME, &self.extra.0, &KNOWN_KEYS, &self.persistable())
    }

    /// Overlay `--scale`, `--mute`, `--no-audio` and `--library` for this run only:
    /// [`Settings::save`] writes the file's own values for those settings back unless the player
    /// changed them on the Settings screen meanwhile.
    pub fn apply_cli(&mut self, cli: &Cli) {
        let original = match &self.cli.0 {
            Some(c) => c.original.clone(),
            None => self.clone(),
        };
        if let Some(n) = cli.scale {
            self.picture = PictureSize::Fixed(n.clamp(1, 10));
        }
        if cli.no_audio {
            self.audio = AudioMode::Off;
        } else if cli.mute {
            self.audio = AudioMode::Muted;
        }
        for d in &cli.library {
            if !self.library_folders.contains(d) {
                self.library_folders.push(d.clone());
            }
        }
        let mut overlaid = self.clone();
        overlaid.cli = Hidden(None);
        self.cli = Hidden(Some(Box::new(CliOverlay { original, overlaid })));
    }

    pub fn to_keymap(&self) -> KeyMap {
        self.keymap.to_keymap(default_keymap())
    }

    pub fn to_keymap_p2(&self) -> KeyMap {
        self.keymap_p2.to_keymap(default_keymap_p2())
    }

    #[allow(clippy::wrong_self_convention)]
    pub fn from_keymap(&mut self, km: &KeyMap) {
        self.keymap = KeyBindings::from_keymap(km);
    }

    #[allow(clippy::wrong_self_convention)]
    pub fn from_keymap_p2(&mut self, km: &KeyMap) {
        self.keymap_p2 = KeyBindings::from_keymap(km);
    }

    pub fn to_hotkeys(&self) -> HotkeyMap {
        self.hotkeys.to_hotkeys()
    }

    #[allow(clippy::wrong_self_convention)]
    pub fn from_hotkeys(&mut self, hk: &HotkeyMap) {
        self.hotkeys = HotkeyBindings::from_hotkeys(hk);
    }

    pub fn to_padmap(&self) -> PadMap {
        self.gamepad.to_padmap(default_padmap())
    }

    #[allow(clippy::wrong_self_convention)]
    pub fn from_padmap(&mut self, pm: &PadMap) {
        self.gamepad = PadBindings::from_padmap(pm);
    }

    /// The pads' port assignment: two players (four with a Four Score), `gamepad_ports` first
    /// (an unreadable UUID is skipped), the rest in connection order.
    pub fn ports(&self) -> Ports {
        Ports::Assigned { count: if self.four_score { 4 } else { 2 }, ids: self.gamepad_ports.iter().filter_map(|t| parse_uuid(t)).collect() }
    }

    /// The window's picture shape.
    pub fn shape(&self) -> crate::window::Shape {
        crate::window::Shape { crop: self.crop_overscan, aspect_8_7: self.pixel_aspect == PixelAspect::Ntsc }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::input::bit;
    use clap::Parser;
    use gilrs::Button;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("crabapple-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.picture, PictureSize::Largest);
        assert_eq!(s.filter, Filter::None);
        assert!(!s.crop_overscan, "the full 240 lines by default");
        assert_eq!(s.pixel_aspect, PixelAspect::Square, "square dots by default");
        assert_eq!(s.ff_limit, FfLimit::X4);
        assert_eq!(s.volume, 10);
        assert!(s.library_folders.is_empty());
        assert_eq!(s.audio_device, None);
        assert_eq!(s.audio, AudioMode::On);
        assert_eq!(s.pacing, Pacing::AudioClocked);
        assert_eq!(s.autosave_frames, 60);
        assert_eq!(s.window, None);
        assert_eq!(s.keymap.0["A"], "Z");
        assert_eq!(s.keymap.0["SELECT"], "R Shift");
        assert_eq!(s.keymap_p2.0["A"], "G");
        assert_eq!(s.keymap_p2.0["UP"], "W");
        assert_eq!(s.gamepad.0["A"], "South");
        assert_eq!(s.gamepad.0["B"], "East");
        assert_eq!(s.hotkeys.fast_forward, "Tab");
        assert_eq!(s.hotkeys.keys["pause"], "P");
        assert_eq!(s.hotkeys.keys["reset"], "F4");
        assert!(s.gamepad_ports.is_empty());
        assert_eq!(s.ports(), Ports::Assigned { count: 2, ids: vec![] });
        assert_eq!(s.shape(), crate::window::Shape::default());
    }

    #[test]
    fn round_trip_in_temp_dir() {
        let d = temp_dir("rt");
        let p = d.join("sub").join("settings.toml");
        let mut s = Settings::default();
        s.picture = PictureSize::Fixed(3);
        s.filter = Filter::Scanlines;
        s.crop_overscan = true;
        s.pixel_aspect = PixelAspect::Ntsc;
        s.ff_limit = FfLimit::Unlimited;
        s.volume = 7;
        s.library_folders = vec![PathBuf::from("C:/Games"), PathBuf::from("D:/roms")];
        s.audio_device = Some("Speakers (Realtek)".into());
        s.audio = AudioMode::Muted;
        s.pacing = Pacing::WallClock;
        s.autosave_frames = 600;
        s.window = Some((1024, 700));
        s.gamepad_ports = vec!["0123456789abcdef00010203040506ff".into()];
        let mut km = default_keymap();
        km.rebind(bit("A"), Key::X);
        s.from_keymap(&km);
        let mut km2 = default_keymap_p2();
        km2.rebind(bit("START"), Key::Key3);
        s.from_keymap_p2(&km2);
        let mut hk = HotkeyMap::default();
        hk.fast_forward = Key::Q;
        hk.keys.iter_mut().find(|(_, h)| *h == Hotkey::Reset).unwrap().0 = Key::F9;
        s.from_hotkeys(&hk);
        s.save(&p).unwrap();
        let back = Settings::load(&p);
        assert_eq!(back, s);
        assert_eq!(back.to_keymap(), km);
        assert_eq!(back.to_keymap_p2(), km2);
        assert_eq!(back.to_hotkeys().fast_forward, Key::Q);
        assert_eq!(back.to_hotkeys().key_for(Hotkey::Reset), Some(Key::F9));
        assert!(matches!(back.ports(), Ports::Assigned { count: 2, ref ids } if ids.len() == 1));
        assert_eq!(back.shape(), crate::window::Shape { crop: true, aspect_8_7: true });
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("picture = 3"), "{text}");
        assert!(text.contains("pixel_aspect = \"8:7\""), "{text}");
        assert!(text.contains("[keymap_p2]"), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn largest_and_square_serialise_readably() {
        let d = temp_dir("readable");
        let p = d.join("s.toml");
        Settings::default().save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("picture = \"largest\""), "{text}");
        assert!(text.contains("pixel_aspect = \"square\""), "{text}");
        assert!(text.contains("crop_overscan = false"), "{text}");
        assert!(!text.contains("audio_device"), "None is omitted");
        assert!(!text.contains("gamepad_ports"), "empty is omitted");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let d = temp_dir("unknown");
        let p = d.join("settings.toml");
        std::fs::write(&p, "future_option = \"keep me\"\nvolume = 3\naudio_device = \"Old\"\n[future_table]\nx = 1\n").unwrap();
        let mut s = Settings::load(&p);
        assert_eq!(s.volume, 3);
        s.volume = 4;
        s.audio_device = None;
        s.save(&p).unwrap();
        let t: toml::Table = std::fs::read_to_string(&p).unwrap().parse().unwrap();
        assert_eq!(t["future_option"].as_str(), Some("keep me"));
        assert_eq!(t["future_table"]["x"].as_integer(), Some(1));
        assert_eq!(t["volume"].as_integer(), Some(4));
        assert!(t.get("audio_device").is_none(), "a cleared option does not linger");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_and_bad_keys_default() {
        let d = temp_dir("missing");
        let p = d.join("settings.toml");
        assert_eq!(Settings::load(&p), Settings::default(), "no file");
        std::fs::write(&p, "volume = 3\npicture = 99\nfilter = \"sepia\"\npixel_aspect = \"4:3\"\nautosave_frames = \"soon\"\n[keymap]\nA = \"Q\"\n[keymap_p2]\nB = \"H\"\n[gamepad]\nB = \"West\"\nSELECT = \"Nonsense\"\n").unwrap();
        let s = Settings::load(&p);
        assert_eq!(s.volume, 3);
        assert_eq!(s.picture, PictureSize::Largest, "out of range");
        assert_eq!(s.filter, Filter::None, "unknown variant");
        assert_eq!(s.pixel_aspect, PixelAspect::Square, "unknown aspect");
        assert_eq!(s.autosave_frames, 60, "wrong type");
        let km = s.to_keymap();
        assert_eq!(km.key_for(bit("A")), Key::Q);
        assert_eq!(km.key_for(bit("B")), Key::X, "unnamed buttons keep their default");
        assert_eq!(s.keymap.0.len(), 8, "gaps are filled");
        assert_eq!(s.to_keymap_p2().key_for(bit("B")), Key::H);
        assert_eq!(s.to_keymap_p2().key_for(bit("A")), Key::G);
        let pm = s.to_padmap();
        assert_eq!(pm.button_for(bit("B")), Button::West);
        assert_eq!(pm.button_for(bit("SELECT")), Button::Select, "a name that is no pad button keeps the default");
        assert_eq!(s.gamepad.0.len(), 8, "gaps are filled");
        std::fs::write(&p, "volume = 99\n").unwrap();
        assert_eq!(Settings::load(&p).volume, 10, "clamped");
        std::fs::write(&p, "this is [not toml").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        assert!(d.join("settings.toml.bad").exists(), "unreadable file is kept");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keymap_and_hotkey_conversions() {
        let mut s = Settings::default();
        assert_eq!(s.to_keymap(), default_keymap());
        assert_eq!(s.to_keymap_p2(), default_keymap_p2());
        assert_eq!(s.to_hotkeys(), HotkeyMap::default(), "defaults convert to the live defaults");
        assert_eq!(s.to_padmap(), default_padmap());
        let mut pm = default_padmap();
        pm.rebind(bit("A"), Button::North);
        s.from_padmap(&pm);
        assert_eq!(s.gamepad.0["A"], "North");
        assert_eq!(s.to_padmap(), pm);
        let mut hk = HotkeyMap::default();
        for (k, h) in hk.keys.iter_mut() {
            if *h == Hotkey::Pause && *k == Key::P {
                *k = Key::O;
            }
        }
        s.from_hotkeys(&hk);
        assert_eq!(s.hotkeys.keys["pause"], "O");
        let back = s.to_hotkeys();
        assert!(back.keys.contains(&(Key::Escape, Hotkey::Pause)), "Esc always pauses");
        assert!(back.keys.contains(&(Key::O, Hotkey::Pause)));
        s.hotkeys.keys.insert("bench".into(), "Nope".into());
        assert_eq!(s.to_hotkeys().key_for(Hotkey::Bench), Some(Key::F12));
        // a pad UUID that does not parse is skipped
        s.gamepad_ports = vec!["nope".into(), "01234567-89ab-cdef-0001-0203040506ff".into()];
        assert!(matches!(s.ports(), Ports::Assigned { count: 2, ref ids } if ids.len() == 1));
    }

    #[test]
    fn cli_overlay_is_for_the_run_only() {
        let d = temp_dir("cli");
        let p = d.join("settings.toml");
        let mut s = Settings::default();
        s.picture = PictureSize::Fixed(2);
        s.library_folders = vec![PathBuf::from("C:/Games")];
        s.save(&p).unwrap();

        let cli = Cli::parse_from(["crabapple", "--scale", "3", "--mute", "--library", "E:/more"]);
        let mut s = Settings::load(&p);
        s.apply_cli(&cli);
        assert_eq!(s.picture, PictureSize::Fixed(3));
        assert_eq!(s.audio, AudioMode::Muted);
        assert_eq!(s.library_folders, vec![PathBuf::from("C:/Games"), PathBuf::from("E:/more")]);

        s.volume = 5;
        s.save(&p).unwrap();
        let on_disk = Settings::load(&p);
        assert_eq!(on_disk.volume, 5);
        assert_eq!(on_disk.picture, PictureSize::Fixed(2));
        assert_eq!(on_disk.audio, AudioMode::On);
        assert_eq!(on_disk.library_folders, vec![PathBuf::from("C:/Games")]);

        s.picture = PictureSize::Fixed(4);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).picture, PictureSize::Fixed(4));
        assert_eq!(Settings::load(&p).audio, AudioMode::On);

        let mut t = Settings::default();
        t.apply_cli(&Cli::parse_from(["crabapple", "--no-audio"]));
        assert_eq!(t.audio, AudioMode::Off);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn known_keys_cover_a_full_serialisation() {
        let mut s = Settings::default();
        s.audio_device = Some("x".into());
        s.window = Some((1, 2));
        s.gamepad_ports = vec!["x".into()];
        s.favourites = vec!["x.nes".into()];
        let t = toml::Table::try_from(&s).unwrap();
        let mut keys: Vec<&str> = t.keys().map(String::as_str).collect();
        keys.sort();
        let mut known = KNOWN_KEYS.to_vec();
        known.sort();
        assert_eq!(keys, known);
    }
}
