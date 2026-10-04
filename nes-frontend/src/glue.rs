//! How `nes_core` plugs into the generic frontend traits.

use crate::library::{Art, Platform, RomInfo};
use crate::saves::SaveRam;
use crate::slots::{SlotFormat, Snapshot};
use anyhow::{Context, Result};
use nes_core::{Cartridge, Nes, SCREEN_H, SCREEN_W};
use std::path::Path;

/// Crabapple's slot files: `NESL`, the core's state version, a 256x240 picture of palette
/// indices (index | emphasis << 6).
pub const NES_SLOTS: SlotFormat = SlotFormat {
    magic: *b"NESL",
    core_version: nes_core::STATE_VERSION,
    emulator: env!("CARGO_PKG_VERSION"),
    frame_w: SCREEN_W,
    frame_h: SCREEN_H,
};

/// Where a session that quits mid-game keeps its place (`<rom>.s9.state`): past the eight
/// slots, so the slot lists never show it.
pub const RESUME_SLOT: u8 = 9;

/// A running machine as the generic save and slot code sees it (the traits and `Nes` are both
/// foreign to this crate, so a local wrapper carries the impls).
pub struct Machine<'a>(pub &'a mut Nes);

impl Snapshot for Machine<'_> {
    fn save_state(&self) -> Vec<u8> {
        self.0.save_state()
    }
    fn load_state(&mut self, body: &[u8]) -> Result<(), String> {
        self.0.load_state(body).map_err(|e| e.to_string())
    }
    fn frame_count(&self) -> u64 {
        self.0.bus.ppu.frame
    }
    fn picture(&self) -> &[u16] {
        self.0.framebuffer()
    }
    /// The slot's `.png` for the Fruit Basket launcher: the frame through the 2C02 palette.
    fn picture_rgb(&self) -> Option<Vec<u8>> {
        Some(crate::pixels::frame_rgb(self.0.framebuffer()))
    }
}

impl SaveRam for Machine<'_> {
    fn save_dirty(&mut self) -> bool {
        self.0.save_dirty()
    }
    fn save_data(&self) -> Option<Vec<u8>> {
        self.0.save_data()
    }
    fn load_save(&mut self, data: &[u8]) {
        self.0.load_save(data)
    }
}

/// The slots of `rom`.
pub fn scan_slots(rom: &Path) -> crate::slots::SlotSet {
    NES_SLOTS.scan(rom)
}

/// The game code the library and the title bar show: the CRC32 of PRG+CHR, as 8 hex digits.
pub fn code_of(crc32: u32) -> String {
    format!("{crc32:08X}")
}

/// The library's save id: `battery` for battery-backed PRG-RAM, else `none`.
pub fn save_kind(battery: bool) -> &'static str {
    if battery {
        "battery"
    } else {
        "none"
    }
}

/// Save id abbreviation for the cartridge label and the Bench head.
pub fn abbrev_save(save: &str) -> &'static str {
    match save {
        "battery" => "BATT",
        _ => "NONE",
    }
}

/// Longer save name for the library details row.
pub fn save_name(save: &str) -> &'static str {
    match save {
        "battery" => "battery save",
        _ => "no save",
    }
}

/// Frames a title capture runs (10 s of game time: past the logos, before most attract modes).
pub const CAPTURE_FRAMES: u32 = 600;

/// The library's view of the NES: `.nes` / `.zip` files, iNES headers, slot frames, and title
/// captures run headless.
pub struct NesPlatform;

/// A 256x240 frame as art.
pub fn art_from_frame(fb: &[u16]) -> Art {
    Art::new(SCREEN_W, SCREEN_H, crate::pixels::frame_rgb(&fb[..SCREEN_W * SCREEN_H]))
}

impl Platform for NesPlatform {
    fn extensions(&self) -> &'static [&'static str] {
        &["nes", "zip"]
    }

    fn probe(&self, path: &Path) -> RomInfo {
        let rom = match nes_test::load_rom(path) {
            Ok(rom) => rom,
            Err(e) => return RomInfo { unreadable: Some(format!("{e:#}")), ..RomInfo::default() },
        };
        let rom_len = rom.len() as u64;
        let cart = match Cartridge::parse(&rom) {
            Ok(c) => c,
            Err(e) => return RomInfo { rom_len, unreadable: Some(e.to_string()), ..RomInfo::default() },
        };
        if let Err(e) = nes_core::mappers::build(cart.clone()) {
            return RomInfo { rom_len, unreadable: Some(e.to_string()), ..RomInfo::default() };
        }
        let header_title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        RomInfo { rom_len, code: code_of(cart.crc32), version: 0, save: save_kind(cart.header.battery).into(), header_title, unreadable: None }
    }

    fn slot_art(&self, rom: &Path) -> Option<Art> {
        NES_SLOTS.scan(rom).latest().map(|m| art_from_frame(&m.frame_full[..]))
    }

    /// Run `rom` for [`CAPTURE_FRAMES`] and write the final frame to `out` (temp file + rename).
    fn capture_title(&self, rom: &Path, out: &Path) -> Result<Art> {
        let mut nes = nes_test::build_nes(rom, None)?;
        for _ in 0..CAPTURE_FRAMES {
            nes.run_frame();
            nes.bus.apu.samples.clear();
        }
        let fb = nes.framebuffer();
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = out.with_extension("png.tmp");
        nes_test::write_png(&tmp, fb)?;
        std::fs::rename(&tmp, out).with_context(|| format!("renaming {}", tmp.display()))?;
        Ok(art_from_frame(fb))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::library::capture::read_png;
    use crate::library::scan::scan_collect;
    use crate::saves::SaveManager;
    use crate::slots::slot_path;
    use std::fs;
    use std::path::PathBuf;

    /// A minimal NROM cart: 16 KiB PRG of `JMP $8000` (with the vectors pointing there) and 8
    /// KiB CHR. `battery` sets the battery bit (8 KiB PRG-RAM at $6000), and the program then
    /// writes $42 to $6000 every pass of its loop.
    pub fn test_rom(battery: bool) -> Vec<u8> {
        let mut rom = vec![0u8; 16 + 0x4000 + 0x2000];
        rom[0..4].copy_from_slice(b"NES\x1A");
        rom[4] = 1;
        rom[5] = 1;
        rom[6] = if battery { 0x02 } else { 0 };
        let prg = &mut rom[16..16 + 0x4000];
        let code: &[u8] = if battery {
            // LDA #$42; STA $6000; JMP $8000
            &[0xA9, 0x42, 0x8D, 0x00, 0x60, 0x4C, 0x00, 0x80]
        } else {
            &[0x4C, 0x00, 0x80]
        };
        prg[..code.len()].copy_from_slice(code);
        for v in [0x3FFA, 0x3FFC, 0x3FFE] {
            prg[v] = 0x00;
            prg[v + 1] = 0x80;
        }
        rom
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("crabapple-glue-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn probes_good_tiny_and_broken_roms() {
        let dir = temp_dir("probe");
        fs::write(dir.join("Loop Test (USA).nes"), test_rom(true)).unwrap();
        fs::write(dir.join("Tiny.nes"), [0u8; 16]).unwrap();
        fs::write(dir.join("Broken (USA).zip"), b"PK\x03\x04 not really a zip").unwrap();
        let mut odd = test_rom(false);
        odd[6] |= 0xF0; // mapper 255
        odd[7] |= 0xF0;
        fs::write(dir.join("Odd Board.nes"), odd).unwrap();
        fs::write(dir.join("ZZZZ.zip.txt"), b"ignored").unwrap();
        let got = scan_collect(std::slice::from_ref(&dir), &[], &NesPlatform);
        assert_eq!(got.len(), 4, "{got:?}");
        let good = got.iter().find(|e| e.unreadable.is_none()).expect("the good ROM");
        assert_eq!((good.title.as_str(), good.subtitle.as_str()), ("Loop Test", "USA"));
        assert_eq!((good.rom_len, good.version, good.save.as_str()), (16 + 0x6000, 0, "battery"));
        assert_eq!(good.code.len(), 8);
        assert_eq!(good.code, code_of(Cartridge::parse(&test_rom(true)).unwrap().crc32));
        let tiny = got.iter().find(|e| e.title == "Tiny.nes").expect("too small is listed, unreadable");
        assert!(tiny.unreadable.is_some());
        let bad = got.iter().find(|e| e.title == "Broken (USA).zip").expect("bad zip is listed, unreadable");
        assert!(bad.unreadable.is_some());
        let odd = got.iter().find(|e| e.title == "Odd Board.nes").expect("unsupported mapper is listed, unreadable");
        assert!(odd.unreadable.as_deref().unwrap().contains("mapper"), "{:?}", odd.unreadable);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_round_trip_through_core() {
        let d = temp_dir("sav");
        let sav = d.join("test.sav");
        let rom = test_rom(true);
        let mut nes = Nes::new(&rom, nes_core::Options::default()).unwrap();
        let mut mgr = SaveManager::new(sav.clone());
        assert!(!mgr.load(&mut Machine(&mut nes)).unwrap(), "no save yet");
        nes.run_frame();
        mgr.poll(&mut Machine(&mut nes));
        assert!(mgr.is_pending(), "the program wrote PRG-RAM");
        assert!(mgr.flush(&mut Machine(&mut nes)).unwrap());
        let on_disk = fs::read(&sav).unwrap();
        assert_eq!((on_disk.len(), on_disk[0]), (8192, 0x42));
        let mut fresh = Nes::new(&rom, nes_core::Options::default()).unwrap();
        assert!(SaveManager::new(sav.clone()).load(&mut Machine(&mut fresh)).unwrap());
        assert!(!fresh.save_dirty(), "loading does not dirty the cart");
        assert_eq!(fresh.save_data().unwrap()[0], 0x42);
        let mut plain = Nes::new(&test_rom(false), nes_core::Options::default()).unwrap();
        assert!(!SaveManager::new(d.join("none.sav")).force_write(&mut Machine(&mut plain)).unwrap(), "no battery, nothing to write");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn png_round_trip_through_nes_test() {
        let dir = temp_dir("png");
        let fb: Vec<u16> = (0..SCREEN_W * SCREEN_H).map(|i| (i as u16).wrapping_mul(7) & 0x1FF).collect();
        let file = dir.join("x.png");
        nes_test::write_png(&file, &fb).unwrap();
        let art = read_png(&file).expect("decodes");
        assert_eq!((art.w, art.h), (256, 240));
        assert_eq!(art.rgb, art_from_frame(&fb).rgb);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slot_art_is_the_newest_slot_frame() {
        let dir = temp_dir("slotart");
        let rom = dir.join("g.nes");
        assert!(NesPlatform.slot_art(&rom).is_none());
        let fb = vec![0x16u16; SCREEN_W * SCREEN_H];
        fs::write(slot_path(&rom, 3), NES_SLOTS.encode(10, 100, 5, &fb, b"body")).unwrap();
        let art = NesPlatform.slot_art(&rom).expect("slot 3 has a frame");
        assert_eq!(&art.rgb[..3], &crate::pixels::rgb(0x16));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_round_trip_a_real_machine() {
        use crate::slots::SlotError;
        let rom = temp_dir("slots-rt").join("game.nes");
        let mut nes = Nes::new(&test_rom(false), nes_core::Options::default()).unwrap();
        for _ in 0..3 {
            nes.run_frame();
        }
        let frame = nes.bus.ppu.frame;
        let meta = NES_SLOTS.save(&Machine(&mut nes), &rom, 2, 458).unwrap();
        assert_eq!((meta.slot, meta.frame, meta.play_secs), (2, frame, 458));
        assert!(meta.broken.is_none());
        assert_eq!(meta.core_ver, nes_core::STATE_VERSION);
        assert_eq!(meta.frame_full, nes.framebuffer().to_vec());
        assert_eq!(slot_path(&rom, 2).file_name().unwrap(), "game.s2.state");
        // the launcher's picture beside it: the same frame, as the screen shows it
        let pic = read_png(&rom.with_file_name("game.s2.png")).expect("slot picture");
        assert_eq!((pic.w, pic.h), (SCREEN_W, SCREEN_H));
        assert_eq!(pic.rgb, crate::pixels::frame_rgb(nes.framebuffer()));
        for _ in 0..5 {
            nes.run_frame();
        }
        assert_ne!(nes.bus.ppu.frame, frame);
        let m2 = NES_SLOTS.load(&mut Machine(&mut nes), &rom, 2).unwrap();
        assert_eq!((nes.bus.ppu.frame, m2.frame), (frame, frame));
        // a future core version is listed, not loaded
        let mut bytes = NES_SLOTS.encode(10, 0, 1, &vec![0u16; SCREEN_W * SCREEN_H], &nes.save_state());
        bytes[32..36].copy_from_slice(&(nes_core::STATE_VERSION + 1).to_le_bytes());
        fs::write(slot_path(&rom, 3), &bytes).unwrap();
        assert!(NES_SLOTS.read_meta(&rom, 3).unwrap().broken.unwrap().contains("state format"));
        let pause = crate::overlay::pause::slot_infos(&NES_SLOTS.scan(&rom));
        assert!(pause[1].as_ref().unwrap().broken.is_none());
        assert!(pause[2].as_ref().unwrap().broken.is_some());
        fs::write(slot_path(&rom, 4), b"nonsense").unwrap();
        assert!(matches!(NES_SLOTS.load(&mut Machine(&mut nes), &rom, 4), Err(SlotError::Corrupt(_))));
    }

    #[test]
    fn codes_and_save_names() {
        assert_eq!(code_of(0x3337_EC46), "3337EC46");
        assert_eq!(code_of(0xAB), "000000AB");
        assert_eq!((save_kind(true), save_kind(false)), ("battery", "none"));
        assert_eq!((abbrev_save("battery"), abbrev_save("none"), abbrev_save("??")), ("BATT", "NONE", "NONE"));
        assert_eq!(save_name("battery"), "battery save");
    }

    /// A No-Intro style `.zip` launched as `{rom}`: it loads, and the save, the slot files, the
    /// launcher's slot picture and its cover are all named by the zip's stem.
    #[test]
    fn a_zipped_rom_names_everything_by_its_stem() {
        use std::io::Write;
        let dir = temp_dir("zip-stem");
        let rom = dir.join("Super Mario Bros. (World).zip");
        let mut zw = zip::ZipWriter::new(fs::File::create(&rom).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("Super Mario Bros. (World).nes", opts).unwrap();
        zw.write_all(&test_rom(true)).unwrap();
        zw.finish().unwrap();
        let mut nes = nes_test::build_nes(&rom, None).expect("the .nes inside the zip");
        nes.run_frame();
        NES_SLOTS.save(&Machine(&mut nes), &rom, 2, 1).unwrap();
        let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name(slot_path(&rom, 2)), "Super Mario Bros. (World).s2.state");
        assert!(dir.join("Super Mario Bros. (World).s2.state").is_file());
        assert!(dir.join("Super Mario Bros. (World).s2.png").is_file(), "the slot picture");
        assert_eq!(name(nes_test::save_path_for(&rom)), "Super Mario Bros. (World).sav");
        let captures = dir.join("cache").join("captures");
        let cover = crate::library::capture::cover_path(&captures, &rom);
        assert_eq!(cover, dir.join("cache").join("covers").join("Super Mario Bros. (World).png"));
        let capture = captures.join("title.png");
        NesPlatform.capture_title(&rom, &capture).expect("title capture of the zip");
        crate::library::capture::write_cover(&captures, &rom, &capture);
        assert!(cover.is_file(), "the cover");
        let _ = fs::remove_dir_all(&dir);
    }
}
