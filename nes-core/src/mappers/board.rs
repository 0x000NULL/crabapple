//! Storage shared by every board: PRG ROM, CHR ROM or RAM, PRG-RAM (battery or not), mirroring,
//! and four-screen VRAM, with bank-arithmetic helpers that wrap like address lines do.

use super::mirror;
use crate::cart::{Cartridge, Header, Mirroring};

#[cfg(feature = "savestate")]
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "savestate", derive(Serialize, Deserialize))]
pub struct Board {
    /// ROM images are not saved in states; `load_state` moves them over from the live machine.
    #[cfg_attr(feature = "savestate", serde(skip))]
    pub prg: Vec<u8>,
    /// CHR ROM is skipped like PRG; CHR RAM lives in `chr_ram`.
    #[cfg_attr(feature = "savestate", serde(skip))]
    pub chr_rom: Vec<u8>,
    pub chr_ram: Vec<u8>,
    pub prg_ram: Vec<u8>,
    pub battery: bool,
    pub mirroring: Mirroring,
    /// Four-screen boards: 2 KiB for $2800-$2FFF.
    pub extra_vram: Vec<u8>,
    /// Battery RAM written since the last `take_dirty`.
    pub dirty: bool,
    #[cfg_attr(feature = "savestate", serde(skip))]
    pub header: Option<Header>,
}

impl Board {
    pub fn new(cart: Cartridge) -> Self {
        let h = cart.header.clone();
        let chr_ram = if cart.chr.is_empty() { vec![0; h.chr_ram_total().max(0x2000)] } else { Vec::new() };
        let prg_ram = vec![0; h.prg_ram_total()];
        let extra_vram = if h.mirroring == Mirroring::FourScreen { vec![0; 0x800] } else { Vec::new() };
        Board {
            prg: cart.prg,
            chr_rom: cart.chr,
            chr_ram,
            prg_ram,
            battery: h.battery,
            mirroring: h.mirroring,
            extra_vram,
            dirty: false,
            header: Some(h),
        }
    }

    #[inline]
    pub fn chr_is_ram(&self) -> bool {
        self.chr_rom.is_empty()
    }

    /// PRG byte at `bank * size + (addr % size)`, with the bank wrapped to the ROM size.
    #[inline]
    pub fn prg_bank(&self, size: usize, bank: usize, addr: u16) -> u8 {
        let off = (bank * size + (addr as usize & (size - 1))) % self.prg.len();
        self.prg[off]
    }

    /// The last `size`-byte bank of PRG ROM.
    #[inline]
    pub fn prg_last(&self, size: usize) -> usize {
        self.prg.len() / size - 1
    }

    #[inline]
    pub fn chr_bank(&self, size: usize, bank: usize, addr: u16) -> u8 {
        let mem = if self.chr_is_ram() { &self.chr_ram } else { &self.chr_rom };
        let off = (bank * size + (addr as usize & (size - 1))) % mem.len();
        mem[off]
    }

    #[inline]
    pub fn chr_bank_write(&mut self, size: usize, bank: usize, addr: u16, v: u8) {
        if self.chr_is_ram() {
            let off = (bank * size + (addr as usize & (size - 1))) % self.chr_ram.len();
            self.chr_ram[off] = v;
        }
    }

    /// PRG-RAM at $6000-$7FFF (wrapped to its size). `None` when the board has none.
    #[inline]
    pub fn wram_read(&self, addr: u16) -> Option<u8> {
        if self.prg_ram.is_empty() {
            return None;
        }
        Some(self.prg_ram[(addr as usize - 0x6000) % self.prg_ram.len()])
    }

    #[inline]
    pub fn wram_write(&mut self, addr: u16, v: u8) {
        if self.prg_ram.is_empty() {
            return;
        }
        let i = (addr as usize - 0x6000) % self.prg_ram.len();
        if self.prg_ram[i] != v {
            self.prg_ram[i] = v;
            if self.battery {
                self.dirty = true;
            }
        }
    }

    /// Nametable read under the board's current mirroring.
    #[inline]
    pub fn nt_read(&self, addr: u16, ciram: &[u8; 0x800]) -> u8 {
        if self.mirroring == Mirroring::FourScreen && addr & 0x800 != 0 {
            return self.extra_vram[(addr & 0x7FF) as usize];
        }
        ciram[mirror(self.mirroring, addr)]
    }

    #[inline]
    pub fn nt_write(&mut self, addr: u16, v: u8, ciram: &mut [u8; 0x800]) {
        if self.mirroring == Mirroring::FourScreen && addr & 0x800 != 0 {
            self.extra_vram[(addr & 0x7FF) as usize] = v;
            return;
        }
        ciram[mirror(self.mirroring, addr)] = v;
    }

    /// Restore the ROM images (not part of a savestate) from the live board.
    pub fn adopt_roms(&mut self, live: &Board) {
        self.prg = live.prg.clone();
        self.chr_rom = live.chr_rom.clone();
        self.header = live.header.clone();
    }
}
