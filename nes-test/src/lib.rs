//! Headless harness API shared by the `nes-test` binary, the `cargo test` driver and the frontend.

pub mod checks;
pub mod golden;
pub mod input_script;
pub mod nestest;
pub use nes_core::palette;

use anyhow::{anyhow, Context, Result};
use nes_core::{Nes, Options, Region, SCREEN_H, SCREEN_W};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Load a ROM from a `.nes` file or the first `.nes` entry of a `.zip`.
pub fn load_rom(path: &Path) -> Result<Vec<u8>> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if path.extension().map_or(false, |e| e.eq_ignore_ascii_case("zip")) || bytes.starts_with(b"PK\x03\x04") {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).context("opening zip")?;
        let idx = (0..archive.len())
            .find(|&i| archive.by_index(i).map(|f| f.name().is_ok_and(|n| n.to_ascii_lowercase().ends_with(".nes"))).unwrap_or(false))
            .ok_or_else(|| anyhow!("no .nes entry in {}", path.display()))?;
        let mut f = archive.by_index(idx)?;
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out)?;
        return Ok(out);
    }
    Ok(bytes)
}

/// `<rom>.sav` beside the ROM, e.g. `Zelda (USA).nes` -> `Zelda (USA).sav`.
pub fn save_path_for(rom: &Path) -> PathBuf {
    rom.with_extension("sav")
}

pub fn build_nes(rom_path: &Path, region: Option<Region>) -> Result<Nes> {
    let rom = load_rom(rom_path)?;
    Nes::new(&rom, Options { region }).map_err(|e| anyhow!("{e}"))
}

/// Rewrite an iNES 1.0 header in place as NES 2.0 with `submapper` (keeping the mapper number).
pub fn force_submapper(rom: &mut [u8], submapper: u8) {
    if rom.len() >= 16 {
        let mapper = (rom[6] >> 4) as u16 | (rom[7] & 0xF0) as u16;
        rom[7] = (rom[7] & 0xF3) | 0x08;
        rom[8] = submapper << 4 | ((mapper >> 8) as u8 & 0x0F);
        rom[9] = 0;
        // PRG-RAM: 8 KiB (64 << 7) volatile, so blargg ROMs keep their $6000 status.
        rom[10] = 0x07;
        rom[11] = if rom[5] == 0 { 0x07 } else { 0 };
        rom[12..16].fill(0);
    }
}

/// xxh3-64 of the frame buffer as little-endian u16s.
pub fn fb_hash(fb: &[u16]) -> u64 {
    let mut bytes = Vec::with_capacity(fb.len() * 2);
    for &p in fb {
        bytes.extend_from_slice(&p.to_le_bytes());
    }
    xxhash_rust::xxh3::xxh3_64(&bytes)
}

/// The sweep's "this frame made a sound" test: any sample above +-64 on either side.
pub fn audio_active(samples: &[[i16; 2]]) -> bool {
    samples.iter().any(|[l, r]| l.unsigned_abs() > 64 || r.unsigned_abs() > 64)
}

pub fn write_png(path: &Path, fb: &[u16]) -> Result<()> {
    write_png_region(path, fb, Region::Ntsc)
}

pub fn write_png_region(path: &Path, fb: &[u16], region: Region) -> Result<()> {
    let pal = palette::table_for(region);
    let file = fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), SCREEN_W as u32, SCREEN_H as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    let mut data = Vec::with_capacity(fb.len() * 3);
    for &p in fb {
        data.extend_from_slice(&pal[(p & 0x1FF) as usize]);
    }
    w.write_image_data(&data)?;
    Ok(())
}

/// Write 16-bit stereo PCM as a WAV file.
pub fn write_wav(path: &Path, samples: &[[i16; 2]], rate: u32) -> Result<()> {
    let data_len = (samples.len() * 4) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s[0].to_le_bytes());
        out.extend_from_slice(&s[1].to_le_bytes());
    }
    fs::write(path, out)?;
    Ok(())
}

/// CPU state for the harness output.
pub fn cpu_state_line(nes: &Nes) -> String {
    let c = &nes.cpu;
    let (sl, dot) = nes.bus.ppu_position();
    format!(
        "pc={:04X} a={:02X} x={:02X} y={:02X} p={:02X} s={:02X} cycles={} instrs={} ppu={sl},{dot} frame={}{}",
        c.pc,
        c.a,
        c.x,
        c.y,
        c.p,
        c.s,
        nes.bus.cycles,
        c.instr_count,
        nes.bus.ppu.frame,
        if c.jammed { " JAMMED" } else { "" }
    )
}

/// Directory holding the test ROMs, from `NES_TESTS_DIR`.
pub fn tests_dir() -> Option<PathBuf> {
    std::env::var_os("NES_TESTS_DIR").filter(|p| !p.is_empty()).map(PathBuf::from)
}

/// Repository root (the directory holding the workspace `Cargo.toml`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}
