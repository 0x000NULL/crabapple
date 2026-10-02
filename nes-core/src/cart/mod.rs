//! Cartridge images: iNES 1.0 and NES 2.0 headers (nesdev wiki "INES" and "NES 2.0").
//!
//! The header alone drives mapper selection. `header_fix` patches known-bad iNES 1.0 headers by
//! CRC32 of PRG+CHR; NES 2.0 headers are trusted as written.

pub mod crc32;
pub mod header_fix;

use crate::CoreError;

pub const PRG_BANK: usize = 16 * 1024;
pub const CHR_BANK: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "savestate", derive(serde::Serialize, serde::Deserialize))]
pub enum Mirroring {
    Horizontal,
    Vertical,
    FourScreen,
    SingleLow,
    SingleHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "savestate", derive(serde::Serialize, serde::Deserialize))]
pub enum Region {
    #[default]
    Ntsc,
    Pal,
    Dendy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    INes,
    Nes2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub format: Format,
    pub mapper: u16,
    pub submapper: u8,
    pub prg_rom: usize,
    pub chr_rom: usize,
    /// Volatile PRG-RAM bytes.
    pub prg_ram: usize,
    /// Battery-backed PRG-RAM bytes.
    pub prg_nvram: usize,
    pub chr_ram: usize,
    pub chr_nvram: usize,
    pub mirroring: Mirroring,
    pub battery: bool,
    pub trainer: bool,
    /// The header's preferred timing. `None` means multi-region (NES 2.0 timing 2).
    pub region: Option<Region>,
    /// 0 NES/Famicom, 1 Vs. System, 2 PlayChoice-10, 3 extended.
    pub console: u8,
    /// Bytes 7..16 held a ripper tag ("DiskDude!") and were ignored.
    pub dirty: bool,
}

impl Header {
    pub fn parse(h: &[u8]) -> Result<Header, CoreError> {
        if h.len() < 16 || &h[0..4] != b"NES\x1A" {
            return Err(CoreError::BadHeader("missing NES<EOF> magic"));
        }
        let nes2 = h[7] & 0x0C == 0x08;
        let mirroring = if h[6] & 0x08 != 0 {
            Mirroring::FourScreen
        } else if h[6] & 1 != 0 {
            Mirroring::Vertical
        } else {
            Mirroring::Horizontal
        };
        let battery = h[6] & 2 != 0;
        let trainer = h[6] & 4 != 0;
        if nes2 {
            let mapper = (h[6] >> 4) as u16 | (h[7] & 0xF0) as u16 | ((h[8] & 0x0F) as u16) << 8;
            let shift = |s: u8| if s == 0 { 0 } else { 64usize << s };
            let region = match h[12] & 3 {
                0 => Some(Region::Ntsc),
                1 => Some(Region::Pal),
                2 => None,
                _ => Some(Region::Dendy),
            };
            Ok(Header {
                format: Format::Nes2,
                mapper,
                submapper: h[8] >> 4,
                prg_rom: nes2_rom_size(h[4], h[9] & 0x0F, PRG_BANK),
                chr_rom: nes2_rom_size(h[5], h[9] >> 4, CHR_BANK),
                prg_ram: shift(h[10] & 0x0F),
                prg_nvram: shift(h[10] >> 4),
                chr_ram: shift(h[11] & 0x0F),
                chr_nvram: shift(h[11] >> 4),
                mirroring,
                battery,
                trainer,
                region,
                console: h[7] & 3,
                dirty: false,
            })
        } else {
            // iNES 1.0. Bytes 12..16 must be zero; otherwise a ripper tag is sitting in bytes 7..16
            // and the upper mapper nibble is garbage.
            let dirty = h[12..16].iter().any(|&b| b != 0);
            let hi = if dirty { 0 } else { h[7] & 0xF0 };
            let chr_rom = h[5] as usize * CHR_BANK;
            // Byte 8 (PRG-RAM in 8 KiB units, 0 = 8 KiB) is rarely filled in; assume 8 KiB, which is
            // what most boards with RAM carry. The battery bit decides whether it is saved.
            let ram = if dirty || h[8] == 0 { 8 * 1024 } else { h[8] as usize * 8 * 1024 };
            let (prg_ram, prg_nvram) = if battery { (0, ram) } else { (ram, 0) };
            let region = if !dirty && h[9] & 1 != 0 { Region::Pal } else { Region::Ntsc };
            Ok(Header {
                format: Format::INes,
                mapper: (h[6] >> 4) as u16 | hi as u16,
                submapper: 0,
                prg_rom: h[4] as usize * PRG_BANK,
                chr_rom,
                prg_ram,
                prg_nvram,
                chr_ram: if chr_rom == 0 { CHR_BANK } else { 0 },
                chr_nvram: 0,
                mirroring,
                battery,
                trainer,
                region: Some(region),
                console: if dirty { 0 } else { h[7] & 3 },
                dirty,
            })
        }
    }

    /// Total PRG-RAM (volatile + battery) a board exposes.
    pub fn prg_ram_total(&self) -> usize {
        self.prg_ram + self.prg_nvram
    }

    /// Total CHR-RAM (volatile + battery).
    pub fn chr_ram_total(&self) -> usize {
        self.chr_ram + self.chr_nvram
    }
}

/// NES 2.0 ROM size: plain `MSB:LSB * unit`, or the exponent-multiplier form when the MSB nibble is $F.
fn nes2_rom_size(lsb: u8, msb: u8, unit: usize) -> usize {
    if msb == 0xF {
        let exp = (lsb >> 2) as u32;
        let mul = (lsb & 3) as usize * 2 + 1;
        1usize.checked_shl(exp).unwrap_or(0) * mul
    } else {
        ((msb as usize) << 8 | lsb as usize) * unit
    }
}

/// A parsed cartridge image.
#[derive(Debug, Clone)]
pub struct Cartridge {
    pub header: Header,
    pub trainer: Option<Vec<u8>>,
    pub prg: Vec<u8>,
    pub chr: Vec<u8>,
    /// CRC32 of PRG+CHR: the header-fix key and the library identity.
    pub crc32: u32,
    /// The header-fix entry that was applied, if any.
    pub fixed: Option<&'static str>,
}

impl Cartridge {
    pub fn parse(data: &[u8]) -> Result<Cartridge, CoreError> {
        let mut header = Header::parse(data)?;
        let mut off = 16;
        let trainer = if header.trainer {
            let t = data.get(off..off + 512).ok_or(CoreError::Truncated("trainer"))?.to_vec();
            off += 512;
            Some(t)
        } else {
            None
        };
        if header.prg_rom == 0 {
            return Err(CoreError::BadHeader("no PRG ROM"));
        }
        let prg = data.get(off..off + header.prg_rom).ok_or(CoreError::Truncated("PRG ROM"))?.to_vec();
        off += header.prg_rom;
        // Some dumps are short on CHR: take what is there and pad rather than refuse the image.
        let end = (off + header.chr_rom).min(data.len());
        let mut chr = data.get(off..end).unwrap_or(&[]).to_vec();
        chr.resize(header.chr_rom, 0);
        let crc32 = crc32::crc32_chain(&[&prg, &chr]);
        let fixed = if header.format == Format::INes { header_fix::apply(crc32, &mut header).map(|f| f.why) } else { None };
        Ok(Cartridge { header, trainer, prg, chr, crc32, fixed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr(b: &[u8; 16]) -> Header {
        Header::parse(b).unwrap()
    }

    #[test]
    fn ines_nrom_vertical() {
        let h = hdr(b"NES\x1A\x02\x01\x01\x00\0\0\0\0\0\0\0\0");
        assert_eq!(h.format, Format::INes);
        assert_eq!(h.mapper, 0);
        assert_eq!(h.prg_rom, 32 * 1024);
        assert_eq!(h.chr_rom, 8 * 1024);
        assert_eq!(h.chr_ram, 0);
        assert_eq!(h.mirroring, Mirroring::Vertical);
        assert!(!h.dirty);
    }

    #[test]
    fn ines_mapper_nibbles_battery_chr_ram() {
        let h = hdr(b"NES\x1A\x10\x00\x42\x40\0\0\0\0\0\0\0\0");
        assert_eq!(h.mapper, 0x44);
        assert!(h.battery);
        assert_eq!(h.prg_nvram, 8192);
        assert_eq!(h.chr_ram, 8192);
    }

    #[test]
    fn ines_diskdude_masks_upper_nibble() {
        let h = hdr(b"NES\x1A\x08\x10\x40DiskDude!");
        assert!(h.dirty);
        assert_eq!(h.mapper, 4);
    }

    #[test]
    fn nes2_fields() {
        // mapper $105 sub 3, PRG $101 banks, CHR in exponent form, PRG NVRAM 64<<7, CHR RAM 64<<7, PAL.
        let b = [b'N', b'E', b'S', 0x1A, 0x01, 0b0000_1001, 0x52, 0x08, 0x31, 0xF1, 0x70, 0x07, 0x01, 0, 0, 0];
        let h = hdr(&b);
        assert_eq!(h.format, Format::Nes2);
        assert_eq!(h.mapper, 0x105);
        assert_eq!(h.submapper, 3);
        assert_eq!(h.prg_rom, 0x101 * PRG_BANK);
        assert_eq!(h.chr_rom, 4 * 3);
        assert_eq!(h.prg_nvram, 8192);
        assert_eq!(h.prg_ram, 0);
        assert_eq!(h.chr_ram, 8192);
        assert_eq!(h.region, Some(Region::Pal));
        assert!(h.battery);
    }

    #[test]
    fn bad_magic_rejected() {
        assert!(Header::parse(b"NES\x00\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
        assert!(Header::parse(b"NES").is_err());
    }

    #[test]
    fn cartridge_split_and_trainer() {
        let mut img = b"NES\x1A\x01\x01\x04\x00\0\0\0\0\0\0\0\0".to_vec();
        img.extend(std::iter::repeat(0xAA).take(512));
        img.extend(std::iter::repeat(0x11).take(PRG_BANK));
        img.extend(std::iter::repeat(0x22).take(CHR_BANK));
        let c = Cartridge::parse(&img).unwrap();
        assert_eq!(c.trainer.as_ref().unwrap().len(), 512);
        assert!(c.prg.iter().all(|&b| b == 0x11));
        assert!(c.chr.iter().all(|&b| b == 0x22));
        img.truncate(16 + 512 + 100);
        assert!(Cartridge::parse(&img).is_err());
    }
}
