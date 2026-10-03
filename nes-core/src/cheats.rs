//! Game Genie codes (NESdev Wiki, "Game Genie"). The Game Genie sits between the console and
//! the cartridge, so a code patches every read of its address in $8000-$FFFF: CPU reads,
//! dummy reads and DMC sample fetches alike. An 8-letter code patches only while the cartridge
//! returns its compare byte (bank switching moves other code under the same address).
//!
//! Also accepted, for codes from other lists (libretro's database among them): `AAAA:VV` and
//! `AAAA?CC:VV` (hex) in the cartridge's space ($6000-$FFFF) or the console's RAM
//! ($0000-$1FFF, mirrors included). A RAM or WRAM code holds the byte: every read of the address
//! sees the value, while writes still land underneath (FCEU's cheat engine works the same way).
//! Several codes chained with `+` make one cheat ([`Cheat::parse_list`]).

/// The 16 letters, in value order.
const LETTERS: &[u8; 16] = b"APZLGITYEOXUKSVN";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cheat {
    /// $8000-$FFFF (Game Genie), or a raw code's $0000-$1FFF / $6000-$FFFF.
    pub addr: u16,
    pub value: u8,
    /// Patch only while the cartridge's own byte is this one.
    pub compare: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheatError {
    /// Not 6 or 8 Game Genie letters, nor `AAAA:VV` / `AAAA?CC:VV`.
    Format,
    /// A letter outside APZLGITYEOXUKSVN.
    Letter(char),
    /// A raw code on the registers ($2000-$5FFF), which a cheat cannot hold.
    Address(u16),
}

impl std::fmt::Display for CheatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheatError::Format => write!(f, "not a Game Genie code (6 or 8 letters) or AAAA:VV"),
            CheatError::Letter(c) => write!(f, "'{c}' is not a Game Genie letter"),
            CheatError::Address(a) => write!(f, "${a:04X} is a register, not memory"),
        }
    }
}

impl std::error::Error for CheatError {}

impl Cheat {
    /// Parse a Game Genie code (case-insensitive; spaces and dashes ignored) or a raw code.
    pub fn parse(text: &str) -> Result<Cheat, CheatError> {
        let s: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
        if s.contains(':') {
            return Self::parse_raw(&s);
        }
        if s.len() != 6 && s.len() != 8 {
            return Err(CheatError::Format);
        }
        let mut n = [0u16; 8];
        for (i, c) in s.chars().enumerate() {
            n[i] = LETTERS.iter().position(|&l| l as char == c).ok_or(CheatError::Letter(c))? as u16;
        }
        let addr = 0x8000
            | ((n[3] & 7) << 12)
            | ((n[5] & 7) << 8)
            | ((n[4] & 8) << 8)
            | ((n[2] & 7) << 4)
            | ((n[1] & 8) << 4)
            | (n[4] & 7)
            | (n[3] & 8);
        let low = ((n[1] & 7) << 4) | ((n[0] & 8) << 4) | (n[0] & 7);
        if s.len() == 6 {
            let value = (low | (n[5] & 8)) as u8;
            Ok(Cheat { addr, value, compare: None })
        } else {
            let value = (low | (n[7] & 8)) as u8;
            let compare = (((n[7] & 7) << 4) | ((n[6] & 8) << 4) | (n[6] & 7) | (n[5] & 8)) as u8;
            Ok(Cheat { addr, value, compare: Some(compare) })
        }
    }

    /// One cheat made of several codes: `SXIOPO+AAAA:VV+...`.
    pub fn parse_list(text: &str) -> Result<Vec<Cheat>, CheatError> {
        let parts: Vec<&str> = text.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            return Err(CheatError::Format);
        }
        parts.into_iter().map(Cheat::parse).collect()
    }

    fn parse_raw(s: &str) -> Result<Cheat, CheatError> {
        let (head, value) = s.split_once(':').ok_or(CheatError::Format)?;
        let (addr, compare) = match head.split_once('?') {
            Some((a, c)) => (a, Some(c)),
            None => (head, None),
        };
        let hex16 = |t: &str| if (1..=4).contains(&t.len()) { u16::from_str_radix(t, 16).ok() } else { None };
        let hex8 = |t: &str| if (1..=2).contains(&t.len()) { u8::from_str_radix(t, 16).ok() } else { None };
        let addr = hex16(addr).ok_or(CheatError::Format)?;
        let value = hex8(value).ok_or(CheatError::Format)?;
        let compare = match compare {
            Some(c) => Some(hex8(c).ok_or(CheatError::Format)?),
            None => None,
        };
        if (0x2000..0x6000).contains(&addr) {
            return Err(CheatError::Address(addr));
        }
        Ok(Cheat { addr, value, compare })
    }

    /// The byte the CPU sees at `addr` when memory holds `byte`.
    #[inline]
    pub fn apply(cheats: &[Cheat], addr: u16, byte: u8) -> u8 {
        let key = ram_mirror(addr);
        for c in cheats {
            if ram_mirror(c.addr) == key && c.compare.is_none_or(|k| k == byte) {
                return c.value;
            }
        }
        byte
    }
}

/// The 2 KiB of RAM repeat through $1FFF.
#[inline]
fn ram_mirror(addr: u16) -> u16 {
    if addr < 0x2000 { addr & 0x7FF } else { addr }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inverse of `parse`, for round trips.
    fn encode(c: Cheat) -> String {
        let a = c.addr as u16;
        let v = c.value as u16;
        let mut n = [0u16; 8];
        n[0] = ((v >> 4) & 8) | (v & 7);
        n[1] = ((a >> 4) & 8) | ((v >> 4) & 7);
        n[2] = (a >> 4) & 7;
        n[3] = (a & 8) | ((a >> 12) & 7);
        n[4] = ((a >> 8) & 8) | (a & 7);
        let len = match c.compare {
            None => {
                n[5] = (v & 8) | ((a >> 8) & 7);
                6
            }
            Some(k) => {
                let k = k as u16;
                n[2] |= 8;
                n[5] = (k & 8) | ((a >> 8) & 7);
                n[6] = ((k >> 4) & 8) | (k & 7);
                n[7] = (v & 8) | ((k >> 4) & 7);
                8
            }
        };
        n[..len].iter().map(|&x| LETTERS[x as usize] as char).collect()
    }

    #[test]
    fn decodes_known_codes() {
        // Super Mario Bros. infinite lives: DEC $075A at $91D9 becomes LDA $075A
        assert_eq!(Cheat::parse("SXIOPO"), Ok(Cheat { addr: 0x91D9, value: 0xAD, compare: None }));
        assert_eq!(Cheat::parse("sxio-po"), Cheat::parse("SXIOPO"), "case, dashes");
        assert_eq!(Cheat::parse("AAAAAA"), Ok(Cheat { addr: 0x8000, value: 0, compare: None }));
        assert_eq!(Cheat::parse("NNNNNN"), Ok(Cheat { addr: 0xFFFF, value: 0xFF, compare: None }));
        assert_eq!(Cheat::parse("AAAAAAAA").unwrap().compare, Some(0));
    }

    #[test]
    fn round_trips_every_bit() {
        for addr in [0x8000u16, 0x91D9, 0xA5A5, 0xC3C3, 0xFFFF, 0xF0F0, 0x8F0F] {
            for value in [0u8, 0x5A, 0xA5, 0xFF, 0x81] {
                for compare in [None, Some(0x00), Some(0x3C), Some(0xC3), Some(0xFF)] {
                    let c = Cheat { addr, value, compare };
                    assert_eq!(Cheat::parse(&encode(c)), Ok(c), "{}", encode(c));
                }
            }
        }
    }

    #[test]
    fn raw_codes_and_errors() {
        assert_eq!(Cheat::parse("91D9:AD"), Ok(Cheat { addr: 0x91D9, value: 0xAD, compare: None }));
        assert_eq!(Cheat::parse("91d9?ce:ad"), Ok(Cheat { addr: 0x91D9, value: 0xAD, compare: Some(0xCE) }));
        assert_eq!(Cheat::parse("075A:09"), Ok(Cheat { addr: 0x075A, value: 9, compare: None }), "RAM");
        assert_eq!(Cheat::parse("6D68:64").map(|c| c.addr), Ok(0x6D68), "work RAM");
        assert_eq!(Cheat::parse("2002:00"), Err(CheatError::Address(0x2002)));
        assert_eq!(Cheat::parse("4016:00"), Err(CheatError::Address(0x4016)));
        assert_eq!(Cheat::parse_list("SXIOPO + 0754:00+0756:01").map(|l| l.len()), Ok(3));
        assert_eq!(Cheat::parse_list("SXIOPO+NOPE"), Err(CheatError::Format));
        assert_eq!(Cheat::parse_list(" + "), Err(CheatError::Format));
        assert_eq!(Cheat::parse("SXIOP"), Err(CheatError::Format));
        assert_eq!(Cheat::parse("SXIOPB"), Err(CheatError::Letter('B')));
        assert_eq!(Cheat::parse("91D9:ADD"), Err(CheatError::Format));
    }

    #[test]
    fn compare_codes_patch_only_their_bank() {
        let cs = [Cheat { addr: 0x9000, value: 0xEA, compare: Some(0xCE) }, Cheat { addr: 0xA000, value: 1, compare: None }];
        assert_eq!(Cheat::apply(&cs, 0x9000, 0xCE), 0xEA);
        assert_eq!(Cheat::apply(&cs, 0x9000, 0x20), 0x20, "another bank under the address");
        assert_eq!(Cheat::apply(&cs, 0xA000, 0x77), 1);
        assert_eq!(Cheat::apply(&cs, 0xA001, 0x77), 0x77);
        let ram = [Cheat { addr: 0x075A, value: 9, compare: None }];
        assert_eq!(Cheat::apply(&ram, 0x075A, 2), 9);
        assert_eq!(Cheat::apply(&ram, 0x0F5A, 2), 9, "a mirror of the same byte");
        assert_eq!(Cheat::apply(&ram, 0x875A, 2), 2, "not the cartridge's $875A");
    }
}
