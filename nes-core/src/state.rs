//! Savestates (feature `savestate`). Format: `STATE_MAGIC`, `STATE_VERSION` (u32 LE), then
//! bincode 1.x of [`State`]. A version mismatch is refused, not migrated, as in Strawberry.
//! Not stored: ROM images (re-adopted from the live machine), the frame buffer and the audio
//! queue. The image's CRC32 is stored and must match the live cartridge.

pub const STATE_MAGIC: &[u8; 4] = b"NESS";
pub const STATE_VERSION: u32 = 2;

#[cfg(feature = "savestate")]
pub mod bytes_arr {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(v: &[u8; N], s: S) -> Result<S::Ok, S::Error> {
        v.as_slice().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(d: D) -> Result<[u8; N], D::Error> {
        let v: Vec<u8> = Vec::deserialize(d)?;
        v.try_into().map_err(|_| serde::de::Error::custom("array length"))
    }
}

#[cfg(feature = "savestate")]
pub mod bytes_box {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(v: &Box<[u8; N]>, s: S) -> Result<S::Ok, S::Error> {
        v.as_slice().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(d: D) -> Result<Box<[u8; N]>, D::Error> {
        let v: Vec<u8> = Vec::deserialize(d)?;
        let b: Box<[u8]> = v.into_boxed_slice();
        b.try_into().map_err(|_| serde::de::Error::custom("array length"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    BadMagic,
    Version(u32),
    WrongGame,
    Corrupt(String),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::BadMagic => write!(f, "not a Crabapple savestate"),
            StateError::Version(v) => write!(f, "savestate version {v}, this build reads {STATE_VERSION}"),
            StateError::WrongGame => write!(f, "savestate belongs to a different game"),
            StateError::Corrupt(e) => write!(f, "savestate is corrupt: {e}"),
        }
    }
}

impl std::error::Error for StateError {}

#[cfg(feature = "savestate")]
#[derive(serde::Serialize, serde::Deserialize)]
struct State {
    crc32: u32,
    cpu: crate::cpu::Cpu,
    bus: crate::bus::BusRegs,
    ppu: crate::ppu::Ppu,
    apu: crate::apu::Apu,
    pads: crate::input::Controllers,
    board: crate::mappers::Board,
    mapper: Vec<u8>,
}

#[cfg(feature = "savestate")]
impl crate::Nes {
    pub fn save_state(&self) -> Vec<u8> {
        let st = State {
            crc32: self.crc32,
            cpu: self.cpu.clone(),
            bus: self.bus.regs(),
            ppu: self.bus.ppu.clone(),
            apu: self.bus.apu.clone(),
            pads: self.bus.pads.clone(),
            board: self.bus.mapper.board().clone(),
            mapper: self.bus.mapper.save_regs(),
        };
        let mut out = Vec::with_capacity(64 * 1024);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&STATE_VERSION.to_le_bytes());
        bincode::serialize_into(&mut out, &st).expect("savestate serialisation");
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), StateError> {
        if data.len() < 8 || &data[0..4] != STATE_MAGIC {
            return Err(StateError::BadMagic);
        }
        let ver = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if ver != STATE_VERSION {
            return Err(StateError::Version(ver));
        }
        let st: State = bincode::deserialize(&data[8..]).map_err(|e| StateError::Corrupt(e.to_string()))?;
        if st.crc32 != self.crc32 {
            return Err(StateError::WrongGame);
        }
        let mut board = st.board;
        board.adopt_roms(self.bus.mapper.board());
        *self.bus.mapper.board_mut() = board;
        self.bus.mapper.load_regs(&st.mapper);
        let fb = std::mem::take(&mut self.bus.ppu.fb);
        self.bus.ppu = st.ppu;
        self.bus.ppu.fb = fb;
        let samples = std::mem::take(&mut self.bus.apu.samples);
        self.bus.apu = st.apu;
        self.bus.apu.samples = samples;
        self.bus.pads = st.pads;
        self.bus.set_regs(st.bus);
        self.cpu = st.cpu;
        Ok(())
    }
}
