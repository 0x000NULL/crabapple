//! Savestate serde helpers. The machine-level `save_state`/`load_state` arrive with M9; the PPU
//! and CPU already derive serde behind the `savestate` feature so the format grows in place.
//!
//! Format (when complete): `STATE_MAGIC`, `STATE_VERSION` (u32 LE), then bincode 1.x. A version
//! mismatch is refused, not migrated, as in Strawberry.

pub const STATE_MAGIC: &[u8; 4] = b"NESS";
pub const STATE_VERSION: u32 = 1;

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
