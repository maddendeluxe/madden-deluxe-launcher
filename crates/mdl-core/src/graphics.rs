//! The graphics choice in Settings: **Performance**, the Madden Deluxe team's
//! settings for a strong PC, or **Steam Deck**, a lighter set for handhelds.
//! Steam Deck is the default for a player who has not chosen.
//!
//! The Steam Deck values are placeholders until the team's own Steam Deck
//! values arrive: Performance's set with 2x resolution (1280x896, about the
//! Deck's 1280x800 screen) instead of 4x, and 8x anisotropic filtering instead
//! of 16x.
//!
//! The launcher's copy of PenguinScreen2 gets the chosen set in its settings
//! file (`[EmuCore/GS]`) at every Play, key by key. A key the launcher did not
//! write is the player's and stays: one they set before the launcher first
//! wrote it, and one they changed in PenguinScreen2 since. The record beside
//! the settings file ([`RECORD_FILE`]) holds the value the launcher last wrote
//! for each key, so a changed key can be told from the launcher's own.
//! PenguinScreen2's own per-game settings come after this file, so a player's
//! per-game choice wins anyway.

use crate::ini::{IniDocument, Overlay};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The record beside `PenguinScreen2.ini` of the values the launcher last
/// wrote there for the graphics choice.
pub const RECORD_FILE: &str = "launcher-graphics.json";

/// The section every graphics key is in.
pub const SECTION: &str = "EmuCore/GS";

/// The two sets the player chooses between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Performance,
    SteamDeck,
}

/// The set for a player who has not chosen.
pub const DEFAULT: Preset = Preset::SteamDeck;

/// The keys both sets write, with their values (PenguinScreen2's names,
/// `pcsx2/Pcsx2Config.cpp` and `pcsx2/Config.h`): Vulkan (`GSRendererType::VK`
/// = 14), 16:9, no deinterlacing (`GSInterlaceMode::Off` = 1), smooth bilinear
/// display (`GSPostBilinearMode::BilinearSmooth` = 1), anti-blur, the PS2's
/// own bilinear filtering (`BiFiltering::PS2` = 2), minimum blending accuracy
/// (`AccBlendLevel::Minimum` = 0), mipmapping off.
const SHARED: &[(&str, &str)] = &[
    ("Renderer", "14"),
    ("AspectRatio", "16:9"),
    ("deinterlace_mode", "1"),
    ("linear_present_mode", "1"),
    ("pcrtc_antiblur", "true"),
    ("filter", "2"),
    ("accurate_blending_unit", "0"),
    ("hw_mipmap", "false"),
];

/// Every key either set writes, so a test can check each is declared.
pub const KEYS: &[&str] = &[
    "Renderer",
    "AspectRatio",
    "deinterlace_mode",
    "linear_present_mode",
    "pcrtc_antiblur",
    "filter",
    "accurate_blending_unit",
    "hw_mipmap",
    "upscale_multiplier",
    "MaxAnisotropy",
];

impl Preset {
    /// The name kept in the launcher's settings file.
    pub fn id(self) -> &'static str {
        match self {
            Preset::Performance => "performance",
            Preset::SteamDeck => "steam-deck",
        }
    }

    /// The set a saved name means; an unknown name (from a later launcher)
    /// is no choice.
    pub fn from_id(id: &str) -> Option<Preset> {
        match id.trim() {
            "performance" => Some(Preset::Performance),
            "steam-deck" => Some(Preset::SteamDeck),
            _ => None,
        }
    }

    /// The name the window shows.
    pub fn label(self) -> &'static str {
        match self {
            Preset::Performance => "Performance",
            Preset::SteamDeck => "Steam Deck",
        }
    }

    /// What the set does, in a sentence for the window.
    pub fn describe(self) -> &'static str {
        match self {
            Preset::Performance => {
                "Performance: the Madden Deluxe team's settings for a strong PC, four times the PlayStation 2's \
                 resolution with sixteen times anisotropic filtering."
            }
            Preset::SteamDeck => {
                "Steam Deck: lighter, for a handheld, twice the PlayStation 2's resolution with eight times \
                 anisotropic filtering. These values are a first guess until the team's own Steam Deck settings \
                 arrive."
            }
        }
    }

    /// The keys and values the set writes, in [`SECTION`].
    pub fn values(self) -> Vec<(&'static str, &'static str)> {
        let (upscale, aniso) = match self {
            Preset::Performance => ("4", "16"),
            Preset::SteamDeck => ("2", "8"),
        };
        let mut v = SHARED.to_vec();
        v.push(("upscale_multiplier", upscale));
        v.push(("MaxAnisotropy", aniso));
        v
    }
}

/// A key's name in words, for the window.
pub fn words(key: &str) -> &'static str {
    match key {
        "Renderer" => "renderer",
        "AspectRatio" => "aspect ratio",
        "deinterlace_mode" => "deinterlacing",
        "linear_present_mode" => "display smoothing",
        "pcrtc_antiblur" => "anti-blur",
        "filter" => "texture filtering",
        "accurate_blending_unit" => "blending accuracy",
        "hw_mipmap" => "mipmapping",
        "upscale_multiplier" => "resolution",
        "MaxAnisotropy" => "anisotropic filtering",
        _ => "a graphics setting",
    }
}

/// The sentence for the window when some of the set's keys are the
/// player's, in words; none when the whole set applies.
pub fn kept_sentence(players: &[String]) -> Option<String> {
    if players.is_empty() {
        return None;
    }
    let names: Vec<&str> = players.iter().map(|k| words(k)).collect();
    Some(format!(
        "You set these in PenguinScreen2 itself, so they stay as you set them: {}.",
        names.join(", ")
    ))
}

/// The set a player's saved choice means, with whether they chose it.
pub fn chosen(saved: Option<&str>) -> (Preset, bool) {
    match saved.and_then(Preset::from_id) {
        Some(p) => (p, true),
        None => (DEFAULT, false),
    }
}

/// The values the launcher last wrote, by key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub written: BTreeMap<String, String>,
}

impl Record {
    /// The record at `path`; none, or one that cannot be read, is empty, so
    /// every key already set counts as the player's.
    pub fn load(path: &Path) -> Record {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Write the record when it differs from the one on disk; `Ok(true)` when
    /// it was written.
    pub fn save(&self, path: &Path) -> std::io::Result<bool> {
        if Record::load(path) == *self && path.is_file() {
            return Ok(false);
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text + "\n")?;
        Ok(true)
    }
}

/// What a Play writes for the graphics choice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The keys to write, in [`SECTION`].
    pub overlay: Overlay,
    /// The record to keep after the settings file is written.
    pub record: Record,
    /// The keys left as the player set them.
    pub players: Vec<String>,
}

/// Two values that PenguinScreen2 reads the same: spaces around them and the
/// case of `true`/`false` do not matter, and a number may be written with a
/// fraction (`4` and `4.000000`).
fn same_value(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

/// The keys `preset` writes into `doc` this Play, by `record`: a key that is
/// absent, or still holds the value the launcher last wrote, gets the set's
/// value; any other key is the player's and stays (and leaves the record, so
/// a later value of theirs is never taken for the launcher's).
pub fn plan(doc: &IniDocument, record: &Record, preset: Preset) -> Plan {
    let mut p = Plan::default();
    for (key, value) in preset.values() {
        let current = doc.get(SECTION, key);
        let ours = match current {
            None => true,
            Some(cur) => record.written.get(key).is_some_and(|last| same_value(last, cur)),
        };
        if ours {
            p.overlay.entry(SECTION.to_string()).or_default().insert(key.to_string(), value.to_string());
            p.record.written.insert(key.to_string(), value.to_string());
        } else {
            p.players.push(key.to_string());
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> IniDocument {
        IniDocument::parse(text)
    }

    fn written(p: &Plan, key: &str) -> Option<String> {
        p.overlay.get(SECTION).and_then(|k| k.get(key)).cloned()
    }

    #[test]
    fn the_two_sets_differ_only_in_resolution_and_anisotropic_filtering() {
        let perf: BTreeMap<_, _> = Preset::Performance.values().into_iter().collect();
        let deck: BTreeMap<_, _> = Preset::SteamDeck.values().into_iter().collect();
        assert_eq!(perf.keys().collect::<Vec<_>>(), deck.keys().collect::<Vec<_>>());
        let differ: Vec<_> = perf.keys().filter(|k| perf[*k] != deck[*k]).copied().collect();
        assert_eq!(differ, vec!["MaxAnisotropy", "upscale_multiplier"]);
        assert_eq!((perf["upscale_multiplier"], perf["MaxAnisotropy"]), ("4", "16"));
        assert_eq!((deck["upscale_multiplier"], deck["MaxAnisotropy"]), ("2", "8"));
        assert_eq!(perf["Renderer"], "14", "Vulkan");
        let mut keys: Vec<_> = KEYS.to_vec();
        keys.sort();
        assert_eq!(perf.keys().copied().collect::<Vec<_>>(), keys, "KEYS lists every key a set writes");
    }

    #[test]
    fn no_choice_and_an_unknown_name_mean_the_steam_deck_set() {
        assert_eq!(chosen(None), (Preset::SteamDeck, false));
        assert_eq!(chosen(Some("ultra")), (Preset::SteamDeck, false));
        assert_eq!(chosen(Some("performance")), (Preset::Performance, true));
        assert_eq!(chosen(Some("steam-deck")), (Preset::SteamDeck, true));
        for p in [Preset::Performance, Preset::SteamDeck] {
            assert_eq!(Preset::from_id(p.id()), Some(p));
        }
    }

    #[test]
    fn a_file_without_the_keys_gets_the_whole_set_and_the_record_says_so() {
        let p = plan(&doc("[EmuCore/GS]\nLoadTextureReplacements = true\n"), &Record::default(), Preset::SteamDeck);
        assert!(p.players.is_empty());
        for (k, v) in Preset::SteamDeck.values() {
            assert_eq!(written(&p, k).as_deref(), Some(v), "{k}");
            assert_eq!(p.record.written.get(k).map(String::as_str), Some(v), "{k} recorded");
        }
    }

    #[test]
    fn switching_sets_rewrites_only_the_launchers_own_values() {
        let first = plan(&doc(""), &Record::default(), Preset::SteamDeck);
        let mut file = doc("");
        file.merge(&first.overlay);
        // The player sets 3x in PenguinScreen2 itself; the emulator rewrote a
        // number of the launcher's as 16.000000.
        file.merge(&[(SECTION.to_string(), [("upscale_multiplier".to_string(), "3".to_string())].into_iter().collect())].into_iter().collect());
        let then = plan(&file, &first.record, Preset::Performance);
        assert_eq!(then.players, vec!["upscale_multiplier".to_string()], "the player's 3x stays");
        assert_eq!(written(&then, "upscale_multiplier"), None);
        assert_eq!(written(&then, "MaxAnisotropy").as_deref(), Some("16"), "the launcher's own 8 becomes 16");
        assert!(!then.record.written.contains_key("upscale_multiplier"), "the player's key leaves the record");
        // Their 3 is never taken for the launcher's later, even back on Steam Deck.
        let mut file2 = file.clone();
        file2.merge(&then.overlay);
        let back = plan(&file2, &then.record, Preset::SteamDeck);
        assert_eq!(back.players, vec!["upscale_multiplier".to_string()]);
        assert_eq!(written(&back, "MaxAnisotropy").as_deref(), Some("8"));
    }

    #[test]
    fn a_value_set_before_the_launcher_wrote_anything_is_the_players() {
        let p = plan(&doc("[EmuCore/GS]\nRenderer = 12\nupscale_multiplier = 2\n"), &Record::default(), Preset::Performance);
        assert_eq!(p.players, vec!["Renderer".to_string(), "upscale_multiplier".to_string()]);
        assert_eq!(written(&p, "Renderer"), None);
        assert_eq!(written(&p, "MaxAnisotropy").as_deref(), Some("16"));
    }

    #[test]
    fn the_emulators_own_spelling_of_the_launchers_value_is_still_the_launchers() {
        let record = Record {
            written: [("upscale_multiplier", "4"), ("hw_mipmap", "false")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        };
        let p = plan(&doc("[EmuCore/GS]\nupscale_multiplier = 4.000000\nhw_mipmap = False\n"), &record, Preset::SteamDeck);
        assert!(p.players.is_empty(), "{:?}", p.players);
        assert_eq!(written(&p, "upscale_multiplier").as_deref(), Some("2"));
    }

    #[test]
    fn the_record_round_trips_and_a_bad_one_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(RECORD_FILE);
        assert_eq!(Record::load(&path), Record::default());
        let r = plan(&doc(""), &Record::default(), Preset::Performance).record;
        assert!(r.save(&path).unwrap());
        assert!(!r.save(&path).unwrap(), "unchanged: not written again");
        assert_eq!(Record::load(&path), r);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Record::load(&path), Record::default());
    }

    /// The real settings preparation, twice: the first Play writes the set
    /// and its record into the launcher's copy of PenguinScreen2's settings;
    /// a value the player then sets in PenguinScreen2 survives the next Play.
    #[cfg(unix)]
    #[test]
    fn play_writes_the_set_and_keeps_a_value_the_player_set_since() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("PenguinScreen2-test.AppImage");
        std::fs::write(&runtime, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bios = dir.path().join("bios");
        std::fs::create_dir_all(&bios).unwrap();
        let user = dir.path().join("user");
        let req = crate::session::LaunchRequest {
            runtime_exe: runtime,
            game_path: dir.path().join("x.iso"),
            fullscreen: false,
            build: crate::runtime::GameBuild::Offline,
            mods_disabled: false,
            user_dir: Some(user.clone()),
            profile: &crate::game_profile::MADDEN09,
            bios_dir: Some(bios),
        };
        let platform = crate::platform::imp::platform();
        let saved = crate::settings::settings_path(&platform)
            .ok()
            .and_then(|p| crate::settings::Settings::load(&p).ok())
            .and_then(|s| s.graphics);
        let (preset, _) = chosen(saved.as_deref());
        let want: BTreeMap<_, _> = preset.values().into_iter().collect();
        let inis = user.join("PenguinScreen2").join("inis");
        let ini = inis.join("PenguinScreen2.ini");

        crate::session::Session::prepare(&platform, &req).unwrap();
        let first = IniDocument::parse(&std::fs::read_to_string(&ini).unwrap());
        for (k, v) in &want {
            assert_eq!(first.get(SECTION, k).map(str::trim), Some(*v), "{k}");
        }
        assert_eq!(Record::load(&inis.join(RECORD_FILE)).written.len(), want.len());

        // The player turns mipmapping on in PenguinScreen2.
        let text = std::fs::read_to_string(&ini).unwrap().replace("hw_mipmap = false", "hw_mipmap = true");
        assert!(text.contains("hw_mipmap = true"));
        std::fs::write(&ini, text).unwrap();
        crate::session::Session::prepare(&platform, &req).unwrap();
        let second = IniDocument::parse(&std::fs::read_to_string(&ini).unwrap());
        assert_eq!(second.get(SECTION, "hw_mipmap").map(str::trim), Some("true"), "the player's value stays");
        assert_eq!(second.get(SECTION, "upscale_multiplier").map(str::trim), Some(want["upscale_multiplier"]));
        assert!(!Record::load(&inis.join(RECORD_FILE)).written.contains_key("hw_mipmap"));
    }
}
