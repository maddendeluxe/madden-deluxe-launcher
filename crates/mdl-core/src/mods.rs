//! Texture mods for PenguinScreen2.
//!
//! [`penguinscreen2`] places a Deluxe texture pack in the folder PenguinScreen2
//! loads, and [`ps2_conversion`] makes the per-version conversion file. What is
//! left here is the game id both use.

pub mod penguinscreen2;
pub mod ps2_conversion;

use serde::{Deserialize, Serialize};

use crate::platform::{Error, Result};

fn invalid(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message,
    ))
}

/// A disc identifier, which is also a directory name in both trees.
///
/// Validated rather than passed through as a string because it is joined onto
/// two roots. `GameId::parse("..")` would make the composed root the parent of
/// `Load/Textures`, and every write would land outside the tree the launcher is
/// allowed to touch.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct GameId(String);

impl GameId {
    /// Parse, rejecting anything that is not ASCII letters and digits.
    ///
    /// The three ids that exist today are `GN7E69`, `FR4N31` and `CR4E12`, all
    /// six characters. The bound here is 16 and is a path-safety limit, not a
    /// claim about the format: a longer id would still be safe, a `..` or a
    /// separator would not.
    ///
    /// A PlayStation 2 serial (`SLUS-21770`) is a game id too: a single hyphen
    /// may join two runs of letters and digits, never start or end the id and
    /// never repeat, so it cannot form a relative segment or an option.
    pub fn parse(s: &str) -> Result<Self> {
        let runs_ok = s
            .split('-')
            .all(|run| !run.is_empty() && run.bytes().all(|b| b.is_ascii_alphanumeric()));
        if s.is_empty() || s.len() > 16 || !runs_ok {
            return Err(invalid(format!(
                "{s:?} is not a game id. Use 1 to 16 ASCII letters and digits, \
                 for example GN7E69, or a PlayStation 2 serial such as SLUS-21770. \
                 It becomes a directory name in the texture trees, so anything \
                 else could point composition outside those trees"
            )));
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for GameId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<GameId> for String {
    fn from(v: GameId) -> String {
        v.0
    }
}

impl TryFrom<String> for GameId {
    type Error = Error;
    fn try_from(s: String) -> Result<Self> {
        Self::parse(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PlayStation 2 serial is the folder PenguinScreen2 files a game's
    /// textures under, and it carries a hyphen. A hyphen can only sit between
    /// letters and digits, so no id can be `-` or start a relative segment.
    #[test]
    fn a_playstation_2_serial_is_a_game_id() {
        assert_eq!(GameId::parse("SLUS-21770").unwrap().as_str(), "SLUS-21770");
        for bad in ["-", "-SLUS", "SLUS-", "SLUS--21770"] {
            assert!(GameId::parse(bad).is_err(), "{bad:?} must not be a game id");
        }
    }

    /// A game id is joined onto the texture roots, so `..` there is an escape
    /// from the tree. (The package-id and version halves of this test went
    /// with the composition engine, 2026-12-08.)
    #[test]
    fn game_ids_and_package_ids_cannot_be_path_tricks() {
        for bad in ["", "..", ".", "GN7E69/x", "GN7E69\\x", "a:b", "GN 7E69"] {
            assert!(GameId::parse(bad).is_err(), "{bad:?} must not be a game id");
        }
    }
}
