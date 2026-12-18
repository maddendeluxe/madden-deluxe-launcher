//! A Deluxe version's own files beside its disc image: the pnach set, the
//! per-game settings that turn it on, and the release's roster memory card.
//!
//! # pnach files
//!
//! PenguinScreen2 reads cheat files from its `cheats` folder by the booted
//! executable's serial and CRC: `<serial>_<CRC>*.pnach`, and `<CRC>*.pnach`.
//! A version's set is installed there exactly as the release ships it, never
//! edited: one file becomes `<serial>_<CRC>.pnach`, several become
//! `<serial>_<CRC>-<their own name>.pnach`. The CRC is that version's, so a
//! set follows the version and another version never loads it.
//!
//! The emulator turns on, by itself, every command that sits before the
//! first `[name]` header. A named group runs only when the game's
//! `[Cheats] Enable` list names it, and only with `[EmuCore] EnableCheats`
//! on. Both go into the version's own per-game file,
//! `gamesettings/<serial>_<CRC>.ini`:
//!
//! - `EnableCheats = true` is written only where the key is absent, so a
//!   player who turned cheats off for this game keeps it off;
//! - each named group gets one `Enable = <name>` line, once. The record
//!   remembers every name the launcher added, so a group the player turned
//!   off afterwards is not turned back on; lines the player added stay.
//!
//! # The roster card
//!
//! The release's memory card is copied into the emulator's memory card
//! folder under its own name and mounted in the first free slot through
//! `[MemoryCards] Slot<n>_Filename` and `Slot<n>_Enable`. A slot is free
//! when no card is at the file it names (its own default, `Mcd00<n>.ps2`,
//! when the key is absent). A card that exists is never written, replaced,
//! moved or unmounted: with no free slot the launcher refuses and says so.
//! Once installed, the card is the player's: the launcher never installs the
//! same card again over the saves they made on it.
//!
//! Nothing here runs while the emulator runs: [`install`] refuses first.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ini::{IniDocument, Overlay};
use crate::platform::{Error, Result};

/// The launcher's record of what it installed, in the emulator's `inis`
/// folder beside the settings file.
pub const RECORD_FILE: &str = "launcher-version-files.json";

/// The two memory card ports. The multitap slots are not offered.
pub const CARD_SLOTS: [u8; 2] = [1, 2];

/// Said when every memory card slot already holds a card.
pub const NO_FREE_CARD_SLOT: &str = "Both memory card slots already hold a card, and the launcher never replaces one. Free a slot in PenguinScreen2's memory card settings, or move a card out of its memory card folder, then try again.";

/// Said when no slot is free and slot 1 is turned off.
pub const SLOT_1_TURNED_OFF: &str = "No memory card slot is free: slot 1 is turned off in PenguinScreen2's memory card settings, and slot 2 is not free either. The launcher never turns on a slot you turned off, so nothing was installed. Turn slot 1 on, or free a slot, then try again.";
/// Said when no slot is free and slot 2 is turned off.
pub const SLOT_2_TURNED_OFF: &str = "No memory card slot is free: slot 2 is turned off in PenguinScreen2's memory card settings, and slot 1 is not free either. The launcher never turns on a slot you turned off, so nothing was installed. Turn slot 2 on, or free a slot, then try again.";
/// Said when no slot is free and this version's own settings choose slot 1's card.
pub const SLOT_1_SET_BY_THIS_VERSION: &str = "No memory card slot is free: this version's own game settings choose the card in slot 1, and slot 2 is not free either. The launcher never changes a game's own card choice, so nothing was installed. Free a slot in PenguinScreen2's memory card settings for this game, then try again.";
/// Said when no slot is free and this version's own settings choose slot 2's card.
pub const SLOT_2_SET_BY_THIS_VERSION: &str = "No memory card slot is free: this version's own game settings choose the card in slot 2, and slot 1 is not free either. The launcher never changes a game's own card choice, so nothing was installed. Free a slot in PenguinScreen2's memory card settings for this game, then try again.";
/// Asked, never decided alone, when the only slot the roster card could go
/// into names no card (the player ejected it in PenguinScreen2's memory card
/// settings): the window puts this question with Yes and No, and the command
/// line needs `--use-ejected-slot`. Nothing is written until the answer.
pub const EJECTED_SLOT_1_QUESTION: &str = "Slot 1 has no card (it was ejected). Put the new roster card there?";
/// As [`EJECTED_SLOT_1_QUESTION`], for slot 2.
pub const EJECTED_SLOT_2_QUESTION: &str = "Slot 2 has no card (it was ejected). Put the new roster card there?";
/// Said when the player answers No to [`EJECTED_SLOT_1_QUESTION`].
pub const EJECTED_SLOT_1_LEFT: &str = "Slot 1 was left empty, so the new roster card was not installed.";
/// Said when the player answers No to [`EJECTED_SLOT_2_QUESTION`].
pub const EJECTED_SLOT_2_LEFT: &str = "Slot 2 was left empty, so the new roster card was not installed.";

/// The slot an install asked about ([`EJECTED_SLOT_1_QUESTION`] or
/// [`EJECTED_SLOT_2_QUESTION`]), so a caller can put the question and run the
/// install again with [`Request::use_ejected_slot`] on a Yes.
pub fn ejected_slot_question(e: &Error) -> Option<u8> {
    let text = e.to_string();
    if text == EJECTED_SLOT_1_QUESTION {
        Some(1)
    } else if text == EJECTED_SLOT_2_QUESTION {
        Some(2)
    } else {
        None
    }
}

/// What to say when the player answers No for `slot`.
pub fn ejected_slot_left(slot: u8) -> &'static str {
    if slot == 1 {
        EJECTED_SLOT_1_LEFT
    } else {
        EJECTED_SLOT_2_LEFT
    }
}
/// Said when no slot is free and slot 1 names a card of the player's that is not there now.
pub const SLOT_1_CARD_MISSING: &str = "No memory card slot is free: slot 1 names a card of yours that is not in the memory card folder now (on a drive or in a folder that is not connected), and slot 2 is not free either. The launcher left slot 1 as it is, so nothing was installed. Connect that card, or free a slot, then try again.";
/// Said when no slot is free and slot 2 names a card of the player's that is not there now.
pub const SLOT_2_CARD_MISSING: &str = "No memory card slot is free: slot 2 names a card of yours that is not in the memory card folder now (on a drive or in a folder that is not connected), and slot 1 is not free either. The launcher left slot 2 as it is, so nothing was installed. Connect that card, or free a slot, then try again.";
/// Said when slot 1 already names the roster card's file but is turned off.
pub const SLOT_1_NAMES_THE_CARD_BUT_IS_OFF: &str = "Memory card slot 1 already names the roster card's file but is turned off. The launcher never turns on a slot you turned off: turn it on in PenguinScreen2's memory card settings, then try again.";
/// Said when slot 2 already names the roster card's file but is turned off.
pub const SLOT_2_NAMES_THE_CARD_BUT_IS_OFF: &str = "Memory card slot 2 already names the roster card's file but is turned off. The launcher never turns on a slot you turned off: turn it on in PenguinScreen2's memory card settings, then try again.";
/// Said when both slots name the roster card's file.
pub const BOTH_SLOTS_NAME_THE_CARD: &str = "Both memory card slots name the roster card's file, and one card cannot be in two slots. Choose another card for one of them in PenguinScreen2's memory card settings, then try again.";

/// Said when a card of the release card's name is already in the folder.
pub const CARD_NAME_TAKEN: &str = "A memory card with the roster card's name is already in the emulator's memory card folder, and it is not the release's card. The launcher never replaces a card, so it left that one where it is.";

/// Said when the release's own card is in the folder already but no slot
/// holds it.
pub const CARD_THERE_BUT_NOT_MOUNTED: &str = "The release's roster card is already in the emulator's memory card folder, but no memory card slot holds it. The launcher left it as it is: choose it for a slot in PenguinScreen2's memory card settings.";

/// Said when a release publishes no SHA-256 for a file the launcher installs.
pub const RELEASE_FILE_HAS_NO_CHECKSUM: &str = "The release did not publish a checksum for one of its cheat files or memory cards, so the launcher cannot check it and did not use the release.";

/// Said when the roster card is not the file the release published.
pub const CARD_IS_NOT_THE_RELEASES: &str = "This memory card is not the one the release published. Download it again and try again.";

/// Said when the roster card's file name is not a PlayStation 2 card name.
pub const CARD_IS_NOT_A_CARD: &str = "The roster card must be a PlayStation 2 memory card file, ending in .ps2.";

/// Said when a cheat file of the version's name is already there and the
/// launcher did not put it there.
pub const PNACH_NAME_TAKEN: &str = "A cheat file for this Deluxe version is already in the emulator's cheats folder, and the launcher did not put it there. The launcher never replaces it, so nothing was installed.";

/// Said when two files of a set would get the same name.
pub const PNACH_NAMES_CLASH: &str = "Two cheat files of this version have the same name, so they cannot be installed side by side.";

/// Said when no CRC is known for the version.
pub const NO_CRC_FOR_VERSION: &str = "The launcher does not know this version's CRC yet. Play it once, then install its files again.";

/// Said when a CRC is not eight hexadecimal digits.
pub const CRC_IS_NOT_A_CRC: &str = "A CRC is eight hexadecimal digits, as the emulator's log prints it.";

/// Said when a file a release is said to hold does not match its checksum.
pub const RELEASE_FILE_CHANGED: &str = "A file of this release does not match the checksum the release published. Download it again and try again.";

pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io { path: path.to_path_buf(), source }
}

/// The SHA-256 of a file, lower case.
pub fn file_sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(io(path))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(io(path))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

/// A CRC as the emulator writes it in file names: eight upper-case hex digits.
pub fn normalize_crc(crc: &str) -> Result<String> {
    let t = crc.trim();
    if t.len() == 8 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(t.to_ascii_uppercase())
    } else {
        Err(Error::player(CRC_IS_NOT_A_CRC))
    }
}

/// Whitespace as the emulator's `isspace` sees it (the C locale): no
/// Unicode space, such as a non-breaking space, is whitespace to it.
fn is_c_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// A pnach line exactly as the emulator reads it (`Patch::TrimPatchLine`):
/// whitespace stripped, then everything from `//` on erased, with no second
/// strip, so `[name] // note` is `[name] ` to it.
pub(crate) fn trim_patch_line(line: &str) -> &str {
    let t = line.trim_matches(is_c_space);
    match t.find("//") {
        Some(at) => &t[..at],
        None => t,
    }
}

/// The lines of a pnach as the emulator splits them (`std::getline`).
pub(crate) fn patch_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
}

/// Every named group of a pnach, in file order, each name once. A header is
/// a line that, read as the emulator reads it, is `[` + name + `]`; the
/// emulator reports an empty name as malformed, so it is not a group.
pub fn group_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in patch_lines(text) {
        let l = trim_patch_line(line);
        if l.len() > 2 && l.starts_with('[') && l.ends_with(']') {
            let name = &l[1..l.len() - 1];
            if !out.iter().any(|n| n == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Said when a cheat file has a group header the emulator would read
/// differently from how it looks. The line follows it.
pub const PNACH_HEADER_MISREAD: &str = "A cheat file of this version has a group header PenguinScreen2 would read differently from how it looks (something after the closing bracket, spaces just inside the brackets, or no name), so nothing was installed. The release's cheat file needs that line fixed.";

/// The first line of a pnach that looks like a group header but that the
/// emulator reads otherwise: a line starting with `[` that is not
/// `[name]` once trimmed as the emulator trims it, a name with spaces at
/// either end (the settings reader trims the `Enable` value, so no Enable
/// line could name it), or a line that is a header once every Unicode space
/// and a trailing comment are taken off but not to the emulator.
/// Returns the line's number, from 1.
pub fn misread_header(text: &str) -> Option<usize> {
    for (number, line) in patch_lines(text).enumerate() {
        let l = trim_patch_line(line);
        let looks = {
            let t = line.trim();
            let t = t.find("//").map_or(t, |at| &t[..at]).trim();
            t.len() > 2 && t.starts_with('[') && t.ends_with(']')
        };
        let bad = if l.starts_with('[') {
            !(l.len() > 2 && l.ends_with(']')) || {
                let name = &l[1..l.len() - 1];
                name.trim() != name
            }
        } else {
            looks
        };
        if bad {
            return Some(number + 1);
        }
    }
    None
}

/// Whether a pnach has `patch=` commands before its first named group,
/// which the emulator turns on with no Enable list (the emulator's own
/// `PatchStringHasUnlabelledPatch` rule).
pub fn has_unlabelled_patch(text: &str) -> bool {
    let (mut found_patch, mut found_label) = (false, false);
    for line in patch_lines(text) {
        let l = trim_patch_line(line);
        if l.is_empty() {
            continue;
        }
        if l.len() > 2 && l.starts_with('[') && l.ends_with(']') {
            if !found_patch {
                return false;
            }
            found_label = true;
            continue;
        }
        // The emulator's `ParseAssignmentString`: no `=`, no key.
        let key = l.split_once('=').map_or("", |(k, _)| k.trim_matches(is_c_space));
        if key == "patch" {
            if !found_label {
                return true;
            }
            found_patch = true;
        }
    }
    false
}

/// The file names a set gets in the cheats folder, in the order given.
pub fn pnach_names(serial: &str, crc: &str, sources: &[PathBuf]) -> Result<Vec<String>> {
    let crc = normalize_crc(crc)?;
    if sources.len() == 1 {
        return Ok(vec![format!("{serial}_{crc}.pnach")]);
    }
    let mut names = Vec::new();
    for s in sources {
        let stem = s.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let clean: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
            .collect();
        let name = format!("{serial}_{crc}-{clean}.pnach");
        if names.iter().any(|n: &String| n.eq_ignore_ascii_case(&name)) {
            return Err(Error::player(PNACH_NAMES_CLASH));
        }
        names.push(name);
    }
    Ok(names)
}

/// What the launcher installed into one emulator data folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub pnach: Vec<RecordedFile>,
    /// Every `[Cheats] Enable` name the launcher added, per game settings file.
    #[serde(default)]
    pub enabled: Vec<RecordedEnable>,
    #[serde(default)]
    pub cards: Vec<RecordedCard>,
    /// The game settings files whose first install has happened: from then
    /// on their cheat choices are the player's, and nothing is seeded again.
    #[serde(default)]
    pub seeded: Vec<String>,
    /// Every named group of a set the launcher offered, per game settings
    /// file: the ones it turned on and the ones it found on or left off. A
    /// re-release's group that is not here is new, and is turned on; one
    /// that is here was the player's to turn off.
    #[serde(default)]
    pub groups: Vec<RecordedEnable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFile {
    /// The file name in the cheats folder.
    pub file: String,
    pub sha256: String,
    /// Written by the cheats list (`crate::cheats`), not by a version's own
    /// pnach set: only these are swept when a cheat leaves the list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cheat: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedEnable {
    /// The game settings file name.
    pub settings: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedCard {
    /// The card's file name in the memory card folder.
    pub file: String,
    /// The card as installed. The player's saves change it afterwards.
    pub sha256: String,
    pub version: String,
    pub slot: u8,
}

/// Said when the launcher's record of what it installed cannot be read.
pub const RECORD_UNREADABLE: &str = "The launcher's record of the files it installed into this emulator folder (launcher-version-files.json, in its inis folder) cannot be read, so it cannot tell which cheat settings are yours. Nothing was changed. Move that file aside and install again: the cheat settings already there are then left as they are.";

impl Record {
    /// The record, or an empty one when there is none. A record that is
    /// there but cannot be read is a refusal, never an empty record: an
    /// empty one would take every choice the player made for a first
    /// install, and saving it would replace the record.
    pub fn load(path: &Path) -> Result<Record> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| Error::player(RECORD_UNREADABLE)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Record::default()),
            Err(source) => Err(Error::Io { path: path.to_path_buf(), source }),
        }
    }

    /// Whether this game settings file's first install has happened. A
    /// record from before `seeded` existed shows it by a name it added.
    pub fn first_install_done(&self, settings: &str) -> bool {
        self.seeded.iter().any(|s| s == settings) || self.enabled.iter().any(|e| e.settings == settings)
    }

    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(io(&tmp))?;
        std::fs::rename(&tmp, path).map_err(io(path))
    }
}

/// A value as PenguinScreen2's settings reader finds it: section and key
/// names matched without regard to case (its reader is SimpleIni with
/// `SI_NoCase`, which also merges repeated sections), the first pair in the
/// file when a key repeats, the value trimmed.
pub fn settings_value(doc: &IniDocument, section: &str, key: &str) -> Option<String> {
    doc.all_pairs()
        .into_iter()
        .find(|(s, k, _)| s.eq_ignore_ascii_case(section) && k.eq_ignore_ascii_case(key))
        .map(|(_, _, v)| v)
}

/// Set a key where that reader will find it: the pair it reads now, in
/// whatever case it is written; else at the end of the first section of
/// that name, in whatever case; else in a new section.
pub(crate) fn set_settings_value(doc: &mut IniDocument, section: &str, key: &str, value: &str) {
    let found = doc
        .all_pairs()
        .into_iter()
        .find(|(s, k, _)| s.eq_ignore_ascii_case(section) && k.eq_ignore_ascii_case(key))
        .map(|(s, k, _)| (s, k));
    let (s, k) = found.unwrap_or_else(|| {
        let s = doc.section_names().into_iter().find(|n| n.eq_ignore_ascii_case(section)).unwrap_or_else(|| section.to_string());
        (s, key.to_string())
    });
    let mut o = Overlay::new();
    o.entry(s).or_default().insert(k, value.to_string());
    doc.merge(&o);
}

/// The spelling of the first section of this name, without regard to case.
pub(crate) fn section_spelling(doc: &IniDocument, section: &str) -> String {
    doc.section_names().into_iter().find(|n| n.eq_ignore_ascii_case(section)).unwrap_or_else(|| section.to_string())
}

/// One emulator data folder (`<datapath>/PenguinScreen2`) and its settings.
pub(crate) struct Emu {
    root: PathBuf,
    settings_path: PathBuf,
    doc: IniDocument,
    existing: String,
}

impl Emu {
    pub(crate) fn open(root: &Path) -> Result<Emu> {
        let settings_path = root.join("inis").join("PenguinScreen2.ini");
        let existing = match std::fs::read_to_string(&settings_path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(Error::Io { path: settings_path, source }),
        };
        Ok(Emu { root: root.to_path_buf(), doc: IniDocument::parse(&existing), settings_path, existing })
    }

    /// A `[Folders]` folder as the emulator resolves it: relative to the
    /// data folder unless absolute.
    pub(crate) fn folder(&self, key: &str, default: &str) -> PathBuf {
        let value = settings_value(&self.doc, "Folders", key).filter(|v| !v.is_empty());
        let p = Path::new(value.as_deref().unwrap_or(default));
        if p.is_absolute() { p.to_path_buf() } else { self.root.join(p) }
    }

    pub(crate) fn record_path(&self) -> PathBuf {
        self.root.join("inis").join(RECORD_FILE)
    }

    /// The card file a slot names, or `None` when its name is empty.
    fn slot_file(&self, slot: u8) -> Option<String> {
        let key = format!("Slot{slot}_Filename");
        match settings_value(&self.doc, "MemoryCards", &key) {
            Some(v) => Some(v).filter(|v| !v.is_empty()),
            None => Some(format!("Mcd{slot:03}.ps2")),
        }
    }

    fn save_settings(&self) -> Result<()> {
        if let Some(parent) = self.settings_path.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        if !self.existing.is_empty() {
            let original = self.settings_path.with_extension("ini.launcher-original");
            if !original.exists() {
                std::fs::write(&original, &self.existing).map_err(io(&original))?;
            }
        }
        std::fs::write(&self.settings_path, self.doc.render()).map_err(io(&self.settings_path))
    }
}

/// A version's own game settings file, `gamesettings/<serial>_<CRC>.ini`.
pub(crate) struct GameSettings {
    pub(crate) path: PathBuf,
    /// Its file name, as the record names it.
    pub(crate) name: String,
    pub(crate) doc: IniDocument,
}

impl GameSettings {
    /// Read before anything is written: a file that is there but cannot be
    /// read (not UTF-8, say) stops the install with nothing changed.
    pub(crate) fn read(emu: &Emu, serial: &str, crc: &str) -> Result<GameSettings> {
        let name = format!("{serial}_{crc}.ini");
        let path = emu.folder("GameSettings", "gamesettings").join(&name);
        let text = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(Error::Io { path, source }),
        };
        Ok(GameSettings { path, name, doc: IniDocument::parse(&text) })
    }
}

/// Copy `from` to `to`, which must not exist: written under a temporary name,
/// checked, then linked into place, which fails rather than replace a file.
fn copy_new(from: &Path, to: &Path, sha256: &str) -> Result<()> {
    let part = to.with_extension("launcher-part");
    let _ = std::fs::remove_file(&part);
    {
        let mut src = std::fs::File::open(from).map_err(io(from))?;
        let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(io(&part))?;
        std::io::copy(&mut src, &mut dst).map_err(io(&part))?;
        dst.flush().map_err(io(&part))?;
        dst.sync_all().map_err(io(&part))?;
    }
    if file_sha256(&part)? != sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(Error::player(RELEASE_FILE_CHANGED));
    }
    let linked = std::fs::hard_link(&part, to).map_err(io(to));
    let _ = std::fs::remove_file(&part);
    linked
}

/// What one install asks for.
#[derive(Debug, Clone)]
pub struct Request {
    /// The emulator data folder, `<datapath>/PenguinScreen2`.
    pub emu_root: PathBuf,
    pub serial: String,
    /// The version's executable CRC. Needed only for a pnach set.
    pub crc: Option<String>,
    /// The version's name, recorded with the card.
    pub version: String,
    /// The version's pnach set, as the release ships it. Empty for none.
    pub pnach: Vec<PathBuf>,
    /// The release's roster card, and the SHA-256 the release published.
    pub card: Option<(PathBuf, Option<String>)>,
    /// The player answered Yes to [`EJECTED_SLOT_1_QUESTION`] or
    /// [`EJECTED_SLOT_2_QUESTION`]: an ejected slot may take the card when no
    /// slot is free. A free slot is still taken first.
    pub use_ejected_slot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardOutcome {
    /// Copied in and mounted in this slot. `renamed_from`: the release's
    /// name for the card, when an earlier release's card of that name is
    /// there and this one was given a versioned name beside it.
    Installed { slot: u8, file: PathBuf, renamed_from: Option<String> },
    /// Installed before; left exactly as it is (it is the player's now).
    AlreadyInstalled { slot: Option<u8>, file: PathBuf },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub pnach_installed: Vec<PathBuf>,
    pub pnach_unchanged: Vec<PathBuf>,
    /// Names added to the version's `[Cheats] Enable` list by this install.
    pub enabled: Vec<String>,
    /// Names already on the list, or turned off by the player since the
    /// launcher added them.
    pub not_reenabled: Vec<String>,
    /// Names not turned on because this game's first install happened
    /// before (or its cheat files were already there): its cheat choices
    /// are the player's.
    pub not_enabled: Vec<String>,
    /// Files whose commands before the first group the emulator runs by itself.
    pub unlabelled: Vec<PathBuf>,
    /// The launcher's own earlier cheat files for this CRC that the set no
    /// longer ships, removed.
    pub pnach_removed: Vec<PathBuf>,
    /// Such files the player changed since, left where they are.
    pub pnach_left: Vec<PathBuf>,
    /// Names taken off the Enable list with the removed files' groups.
    pub disabled: Vec<String>,
    pub game_settings: Option<PathBuf>,
    pub card: Option<CardOutcome>,
}

impl Report {
    /// Lines for the player.
    pub fn explain(&self) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.pnach_installed {
            out.push(format!("Installed the cheat file {}.", p.display()));
        }
        for p in &self.pnach_unchanged {
            out.push(format!("The cheat file {} was already installed.", p.display()));
        }
        for p in &self.pnach_removed {
            out.push(format!("Removed the cheat file {}, which this version no longer ships.", p.display()));
        }
        for p in &self.pnach_left {
            out.push(format!(
                "The cheat file {} came with an earlier install and this version no longer ships it, but it was changed since, so it was left; PenguinScreen2 still loads it.",
                p.display()
            ));
        }
        if !self.disabled.is_empty() {
            out.push(format!("Turned off, with the files that had them: {}.", self.disabled.join(", ")));
        }
        for p in &self.unlabelled {
            out.push(format!("{} has commands outside a named group; PenguinScreen2 runs those by itself.", p.display()));
        }
        if !self.enabled.is_empty() {
            out.push(format!("Turned on: {}.", self.enabled.join(", ")));
        }
        if !self.not_enabled.is_empty() {
            out.push(format!(
                "Not turned on, because this game's cheats were set up before and their choices are yours: {}. Turn them on in PenguinScreen2's cheat settings if you want them.",
                self.not_enabled.join(", ")
            ));
        }
        if !self.not_reenabled.is_empty() {
            out.push(format!("Left as they are (already on, or turned off since): {}.", self.not_reenabled.join(", ")));
        }
        match &self.card {
            Some(CardOutcome::Installed { slot, file, renamed_from: None }) => {
                out.push(format!("The roster card {} is in memory card slot {slot}.", file.display()))
            }
            Some(CardOutcome::Installed { slot, file, renamed_from: Some(taken) }) => out.push(format!(
                "The roster card {} is in memory card slot {slot}. An earlier release's card named {taken} is already there and may hold your saves, so the new one has its version in its name and the earlier one was left as it is.",
                file.display()
            )),
            Some(CardOutcome::AlreadyInstalled { slot: Some(slot), file }) => out.push(format!(
                "The roster card {} was installed before and is in slot {slot}; it holds your saves now, so it was left as it is.",
                file.display()
            )),
            Some(CardOutcome::AlreadyInstalled { slot: None, file }) => out.push(format!(
                "The roster card {} was installed before and no slot holds it now; it was left as it is.",
                file.display()
            )),
            None => {}
        }
        out
    }
}

/// The plan for a pnach set: every decision made before anything is written.
struct PnachPlan {
    /// Source, target, SHA-256, and the record entry the copy makes.
    copies: Vec<(PathBuf, PathBuf, String, RecordedFile)>,
    unchanged: Vec<PathBuf>,
    names: Vec<String>,
    unlabelled: Vec<PathBuf>,
    /// A file of the set is there already and the record does not say the
    /// launcher put it there (installed by hand, or the record was lost).
    found_unrecorded: bool,
    /// The launcher's own earlier files for this CRC that the set no longer
    /// ships, unchanged since: removed, with their record entries.
    stale: Vec<(PathBuf, String)>,
    /// Such files the player changed since: left, and reported.
    stale_left: Vec<PathBuf>,
    /// Record entries of such files that are gone already.
    stale_gone: Vec<String>,
    /// Enable names the launcher added for the removed files' groups, which
    /// the set no longer has: taken off the list.
    names_off: Vec<String>,
}

fn plan_pnach(emu: &Emu, record: &Record, serial: &str, crc: &str, sources: &[PathBuf]) -> Result<PnachPlan> {
    let cheats = emu.folder("Cheats", "cheats");
    let names = pnach_names(serial, crc, sources)?;
    let mut plan = PnachPlan {
        copies: Vec::new(),
        unchanged: Vec::new(),
        names: Vec::new(),
        unlabelled: Vec::new(),
        found_unrecorded: false,
        stale: Vec::new(),
        stale_left: Vec::new(),
        stale_gone: Vec::new(),
        names_off: Vec::new(),
    };
    let new_names = names.clone();
    for (src, name) in sources.iter().zip(names) {
        let sha = file_sha256(src)?;
        let bytes = std::fs::read(src).map_err(io(src))?;
        let text = String::from_utf8_lossy(&bytes);
        if misread_header(&text).is_some() {
            return Err(Error::player(PNACH_HEADER_MISREAD));
        }
        for n in group_names(&text) {
            if !plan.names.contains(&n) {
                plan.names.push(n);
            }
        }
        let target = cheats.join(&name);
        if has_unlabelled_patch(&text) {
            plan.unlabelled.push(target.clone());
        }
        let entry = RecordedFile { file: name.clone(), sha256: sha.clone(), cheat: false };
        if target.exists() || target.symlink_metadata().is_ok() {
            let current = file_sha256(&target)?;
            let recorded = record.pnach.iter().any(|r| r.file == name && r.sha256 == current);
            if current == sha {
                if !recorded {
                    plan.found_unrecorded = true;
                }
                plan.unchanged.push(target);
            } else if recorded {
                // The launcher's own earlier copy, unchanged since: a newer
                // file of the release for the same CRC replaces it.
                plan.copies.push((src.clone(), target, sha, entry));
            } else {
                return Err(Error::player(PNACH_NAME_TAKEN));
            }
        } else {
            plan.copies.push((src.clone(), target, sha, entry));
        }
    }
    // The launcher's own earlier files for this CRC that this set no longer
    // ships: the emulator would still load them (`<serial>_<CRC>*.pnach`).
    let crc = normalize_crc(crc)?;
    let single = format!("{serial}_{crc}.pnach");
    let several = format!("{serial}_{crc}-");
    let settings = format!("{serial}_{crc}.ini");
    let mut old_groups: Vec<String> = Vec::new();
    for r in &record.pnach {
        let ours = r.file == single || (r.file.starts_with(&several) && r.file.ends_with(".pnach"));
        if !ours || new_names.contains(&r.file) {
            continue;
        }
        let target = cheats.join(&r.file);
        if target.symlink_metadata().is_err() {
            plan.stale_gone.push(r.file.clone());
        } else if target.is_file() && file_sha256(&target)? == r.sha256 {
            let bytes = std::fs::read(&target).map_err(io(&target))?;
            old_groups.extend(group_names(&String::from_utf8_lossy(&bytes)));
            plan.stale.push((target, r.file.clone()));
        } else {
            plan.stale_left.push(target);
        }
    }
    for g in old_groups {
        let added = record.enabled.iter().any(|e| e.settings == settings && e.name == g);
        if added && !plan.names.contains(&g) && !plan.names_off.contains(&g) {
            plan.names_off.push(g);
        }
    }
    Ok(plan)
}

/// The free slot the card goes into, or what is already true about it.
enum CardPlan {
    /// `mount`: whether the slot's settings must be written to name the
    /// card; false when the slot already names its file.
    Install { slot: u8, from: PathBuf, to: PathBuf, sha256: String, name: String, mount: bool, renamed_from: Option<String> },
    Already { slot: Option<u8>, file: PathBuf, record: Option<RecordedCard> },
}

/// One memory card slot as this version's game reads it: the version's own
/// per-game settings first (PenguinScreen2 lets a game choose its own
/// cards), then the base settings.
struct SlotView {
    slot: u8,
    enabled: bool,
    /// The card file it names; `None` when its name is empty (ejected).
    file: Option<String>,
    /// This version's own settings choose this slot's card or its state.
    per_game: bool,
}

/// A boolean as the emulator's settings reader parses one; anything else
/// is the default.
fn settings_bool(value: &str, default: bool) -> bool {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => true,
        "false" | "no" | "off" | "0" => false,
        _ => default,
    }
}

fn slot_view(emu: &Emu, game: Option<&IniDocument>, slot: u8) -> SlotView {
    let enable_key = format!("Slot{slot}_Enable");
    let file_key = format!("Slot{slot}_Filename");
    let game_enable = game.and_then(|g| settings_value(g, "MemoryCards", &enable_key));
    let game_file = game.and_then(|g| settings_value(g, "MemoryCards", &file_key));
    let per_game = game_enable.is_some() || game_file.is_some();
    let enabled = match game_enable.or_else(|| settings_value(&emu.doc, "MemoryCards", &enable_key)) {
        Some(v) => settings_bool(&v, true),
        None => true,
    };
    let file = match game_file {
        Some(v) => Some(v).filter(|v| !v.is_empty()),
        None => emu.slot_file(slot),
    };
    SlotView { slot, enabled, file, per_game }
}

/// Why a slot is not free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotFree {
    TurnedOff,
    SetByThisVersion,
    Ejected,
    HoldsACard,
    /// It names the player's own card, which is not there now (a drive or a
    /// folder that is not connected).
    CardMissing,
}

/// A slot is free only when it is on, the version's own settings leave it
/// alone, and it names its own default card (`Mcd00<n>.ps2`) with no card
/// there: the blank card PenguinScreen2 would make at the first boot.
fn slot_not_free(view: &SlotView, memcards: &Path) -> Option<NotFree> {
    if !view.enabled {
        return Some(NotFree::TurnedOff);
    }
    if view.per_game {
        return Some(NotFree::SetByThisVersion);
    }
    let Some(file) = &view.file else {
        return Some(NotFree::Ejected);
    };
    if memcards.join(file).symlink_metadata().is_ok() {
        return Some(NotFree::HoldsACard);
    }
    if *file != format!("Mcd{:03}.ps2", view.slot) {
        return Some(NotFree::CardMissing);
    }
    None
}

/// The refusal for the first slot that is not free for a reason other than
/// holding a card; both holding one is [`NO_FREE_CARD_SLOT`].
fn no_free_slot(reasons: &[(u8, NotFree)]) -> Error {
    let first = reasons.iter().find(|(_, r)| *r != NotFree::HoldsACard).copied();
    match first {
        None | Some((_, NotFree::HoldsACard)) => Error::player(NO_FREE_CARD_SLOT),
        Some((1, NotFree::TurnedOff)) => Error::player(SLOT_1_TURNED_OFF),
        Some((_, NotFree::TurnedOff)) => Error::player(SLOT_2_TURNED_OFF),
        Some((1, NotFree::SetByThisVersion)) => Error::player(SLOT_1_SET_BY_THIS_VERSION),
        Some((_, NotFree::SetByThisVersion)) => Error::player(SLOT_2_SET_BY_THIS_VERSION),
        Some((1, NotFree::Ejected)) => Error::player(EJECTED_SLOT_1_QUESTION),
        Some((_, NotFree::Ejected)) => Error::player(EJECTED_SLOT_2_QUESTION),
        Some((1, NotFree::CardMissing)) => Error::player(SLOT_1_CARD_MISSING),
        Some((_, NotFree::CardMissing)) => Error::player(SLOT_2_CARD_MISSING),
    }
}

fn plan_card(
    emu: &Emu,
    game: Option<&IniDocument>,
    record: &Record,
    source: &Path,
    expected: Option<&str>,
    version: &str,
    use_ejected: bool,
) -> Result<CardPlan> {
    let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !name.to_ascii_lowercase().ends_with(".ps2") || name.chars().any(char::is_control) || name.len() <= 4 {
        return Err(Error::player(CARD_IS_NOT_A_CARD));
    }
    let sha = file_sha256(source)?;
    if let Some(want) = expected {
        if !want.trim().eq_ignore_ascii_case(&sha) {
            return Err(Error::player(CARD_IS_NOT_THE_RELEASES));
        }
    }
    let memcards = emu.folder("MemoryCards", "memcards");
    // An earlier release's card of this name is there (another version, other
    // bytes as released): this one gets a versioned name beside it, and the
    // earlier card, which holds the player's saves, is never replaced.
    let mut renamed_from = None;
    let mut name = name;
    let earlier = record.cards.iter().find(|c| c.file == name);
    if let Some(c) = earlier {
        if c.version != version && !c.sha256.eq_ignore_ascii_case(&sha) && memcards.join(&name).symlink_metadata().is_ok() {
            renamed_from = Some(std::mem::replace(&mut name, versioned_card_name(&c.file, version)));
        }
    }
    let target = memcards.join(&name);
    let views: Vec<SlotView> = CARD_SLOTS.into_iter().map(|s| slot_view(emu, game, s)).collect();
    let naming: Vec<&SlotView> = views.iter().filter(|v| v.file.as_deref() == Some(name.as_str())).collect();
    let mounted_in = naming.iter().find(|v| v.enabled).map(|v| v.slot);
    if record.cards.iter().any(|c| c.file == name) {
        return Ok(CardPlan::Already { slot: mounted_in, file: target, record: None });
    }
    if target.symlink_metadata().is_ok() {
        // Not the launcher's: the same bytes already mounted count as
        // installed; anything else is a card of the player's.
        let same = target.is_file() && file_sha256(&target)? == sha;
        if same && mounted_in.is_some() {
            let rec = RecordedCard { file: name, sha256: sha, version: version.to_string(), slot: mounted_in.unwrap_or(0) };
            return Ok(CardPlan::Already { slot: mounted_in, file: target, record: Some(rec) });
        }
        if same {
            return Err(Error::player(CARD_THERE_BUT_NOT_MOUNTED));
        }
        return Err(Error::player(CARD_NAME_TAKEN));
    }
    // A slot that already names the card's file takes it, so two slots
    // never name one file.
    match naming.as_slice() {
        [] => {}
        [one] if one.enabled => {
            return Ok(CardPlan::Install {
                slot: one.slot,
                from: source.to_path_buf(),
                to: target,
                sha256: sha,
                name,
                mount: false,
                renamed_from,
            });
        }
        [one] if one.slot == 1 => return Err(Error::player(SLOT_1_NAMES_THE_CARD_BUT_IS_OFF)),
        [_] => return Err(Error::player(SLOT_2_NAMES_THE_CARD_BUT_IS_OFF)),
        _ => return Err(Error::player(BOTH_SLOTS_NAME_THE_CARD)),
    }
    let mut reasons = Vec::new();
    for v in &views {
        match slot_not_free(v, &memcards) {
            None => {
                return Ok(CardPlan::Install {
                    slot: v.slot,
                    from: source.to_path_buf(),
                    to: target,
                    sha256: sha,
                    name,
                    mount: true,
                    renamed_from,
                });
            }
            Some(r) => reasons.push((v.slot, r)),
        }
    }
    // No slot is free. A slot the player ejected is used only on their Yes:
    // without it, the question, and nothing written.
    if let Some(&(slot, _)) = reasons.iter().find(|(_, r)| *r == NotFree::Ejected) {
        if !use_ejected {
            if slot == 1 {
                return Err(Error::player(EJECTED_SLOT_1_QUESTION));
            }
            return Err(Error::player(EJECTED_SLOT_2_QUESTION));
        }
        return Ok(CardPlan::Install { slot, from: source.to_path_buf(), to: target, sha256: sha, name, mount: true, renamed_from });
    }
    Err(no_free_slot(&reasons))
}

/// The name a newer release's card takes when an earlier release's card has
/// its name: the version before the extension (`M09Deluxe-September.ps2`
/// and 0.6.1 give `M09Deluxe-September-0.6.1.ps2`). Anything in the version
/// but a letter, a digit, `.`, `-` or `_` becomes `_`.
pub fn versioned_card_name(file: &str, version: &str) -> String {
    let (stem, ext) = match file.len().checked_sub(4) {
        Some(at) if file.is_char_boundary(at) && file[at..].eq_ignore_ascii_case(".ps2") => file.split_at(at),
        _ => (file, ""),
    };
    let v: String = version
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    format!("{stem}-{v}{ext}")
}

/// The `[MemoryCards]` keys that mount a card in a slot.
pub fn card_slot_settings(slot: u8, file: &str) -> Overlay {
    let mut o = Overlay::new();
    let s = o.entry("MemoryCards".to_string()).or_default();
    s.insert(format!("Slot{slot}_Enable"), "true".into());
    s.insert(format!("Slot{slot}_Filename"), file.to_string());
    o
}

/// The key a version's game settings seed: cheats on for this game.
pub fn cheats_settings() -> Overlay {
    let mut o = Overlay::new();
    o.entry("EmuCore".to_string()).or_default().insert("EnableCheats".into(), "true".into());
    o
}

/// The names on a game settings file's `[Cheats] Enable` list.
/// Read as the emulator reads it: every `Enable` in every `[Cheats]`
/// section, without regard to case.
pub fn enable_list(doc: &IniDocument) -> Vec<String> {
    doc.all_pairs()
        .into_iter()
        .filter(|(s, k, _)| s.eq_ignore_ascii_case("Cheats") && k.eq_ignore_ascii_case("Enable"))
        .map(|(_, _, v)| v)
        .collect()
}

/// Install a version's files into one emulator data folder. Refuses, with
/// nothing written, while the emulator `runtime` runs, when a cheat file of
/// the version's name is someone else's, when the card is not the release's,
/// or when no memory card slot is free. Every decision is made before the
/// first write.
pub fn install(runtime: &Path, req: &Request) -> Result<Report> {
    crate::runtime::ensure_emulator_idle(runtime, crate::game_profile::Emulator::PenguinScreen2)?;
    install_in(req)
}

/// [`install`] without the running-emulator check, for a caller that has
/// already made it.
pub fn install_in(req: &Request) -> Result<Report> {
    // Never the player's own profile, as a launch: the data folder, its
    // settings file, and every folder its settings point at.
    let settings = req.emu_root.join("inis").join("PenguinScreen2.ini");
    crate::session::refuse_own_profile(&[req.emu_root.clone(), settings])?;
    let mut emu = Emu::open(&req.emu_root)?;
    crate::session::refuse_own_profile(&[
        emu.folder("Cheats", "cheats"),
        emu.folder("GameSettings", "gamesettings"),
        emu.folder("MemoryCards", "memcards"),
    ])?;
    let record_path = emu.record_path();
    let mut record = Record::load(&record_path)?;
    let mut report = Report::default();

    // Plan everything first, this version's own game settings included.
    let game = match req.crc.as_deref() {
        Some(c) => Some(GameSettings::read(&emu, &req.serial, &normalize_crc(c)?)?),
        None => None,
    };
    let game_doc = game.as_ref().map(|g| g.doc.clone());
    let pnach = if req.pnach.is_empty() {
        None
    } else {
        let crc = req.crc.as_deref().ok_or_else(|| Error::player(NO_CRC_FOR_VERSION))?;
        let crc = normalize_crc(crc)?;
        Some((crc.clone(), plan_pnach(&emu, &record, &req.serial, &crc, &req.pnach)?))
    };
    let card = match &req.card {
        Some((path, expected)) => {
            Some(plan_card(&emu, game_doc.as_ref(), &record, path, expected.as_deref(), &req.version, req.use_ejected_slot)?)
        }
        None => None,
    };

    // Then write. The record is saved with each step, so an install that
    // stops half way has recorded what it wrote; the game settings step is
    // recorded before it is written, so it is never seeded twice.
    if let Some((_, plan)) = pnach {
        let GameSettings { path: gs_path, name: gs_name, doc: mut gs } =
            game.ok_or_else(|| Error::player(NO_CRC_FOR_VERSION))?;
        // Seeded only on this game's first install as the record shows it:
        // never when the record says it happened, never when a file of the
        // set is there that the record does not know.
        let first = !record.first_install_done(&gs_name) && !plan.found_unrecorded;

        let cheats = emu.folder("Cheats", "cheats");
        std::fs::create_dir_all(&cheats).map_err(io(&cheats))?;
        for (from, to, sha, entry) in &plan.copies {
            if to.symlink_metadata().is_ok() {
                // Only the launcher's own unchanged copy reaches here.
                std::fs::remove_file(to).map_err(io(to))?;
            }
            copy_new(from, to, sha)?;
            record.pnach.retain(|x| x.file != entry.file);
            record.pnach.push(entry.clone());
            record.save(&record_path)?;
            report.pnach_installed.push(to.clone());
        }
        for (target, file) in &plan.stale {
            std::fs::remove_file(target).map_err(io(target))?;
            record.pnach.retain(|x| &x.file != file);
            record.save(&record_path)?;
            report.pnach_removed.push(target.clone());
        }
        record.pnach.retain(|x| !plan.stale_gone.contains(&x.file));
        report.pnach_left = plan.stale_left;
        report.pnach_unchanged = plan.unchanged;
        report.unlabelled = plan.unlabelled;

        let listed = enable_list(&gs);
        // The groups the launcher offered this game before. When it has
        // offered some, a group of this set that is not among them is new in
        // a re-release and is turned on; a group it offered stays as the
        // player has it. A game with none offered (its set was there before
        // the record knew it) gets nothing turned on.
        let offered: Vec<String> = record
            .groups
            .iter()
            .chain(&record.enabled)
            .filter(|g| g.settings == gs_name)
            .map(|g| g.name.clone())
            .collect();
        let knows_groups = record.groups.iter().any(|g| g.settings == gs_name);
        let mut seeded = false;
        let mut lines_changed = false;
        if first {
            for (section, keys) in cheats_settings() {
                for (key, value) in keys {
                    if settings_value(&gs, &section, &key).is_none() {
                        set_settings_value(&mut gs, &section, &key, &value);
                        seeded = true;
                    }
                }
            }
        }
        let cheats_section = section_spelling(&gs, "Cheats");
        let mut lines = gs.raw_lines(&cheats_section);
        // Drop the blank lines that close the section, so the new lines
        // follow the list.
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        for name in &plan.names {
            let new_in_release = !first && knows_groups && !offered.contains(name);
            if listed.contains(name) {
                report.not_reenabled.push(name.clone());
            } else if new_in_release {
                lines.push(format!("Enable = {name}"));
                report.enabled.push(name.clone());
                record.enabled.push(RecordedEnable { settings: gs_name.clone(), name: name.clone() });
            } else if !first {
                if record.enabled.iter().any(|e| e.settings == gs_name && &e.name == name) {
                    report.not_reenabled.push(name.clone());
                } else {
                    report.not_enabled.push(name.clone());
                }
            } else {
                lines.push(format!("Enable = {name}"));
                report.enabled.push(name.clone());
                record.enabled.push(RecordedEnable { settings: gs_name.clone(), name: name.clone() });
            }
        }
        if !report.enabled.is_empty() {
            lines_changed = gs.replace_raw_lines(&cheats_section, &lines);
        }
        if !plan.names_off.is_empty() {
            let off = plan.names_off.clone();
            let gone = gs.remove_pairs(&|s, k, v| {
                s.eq_ignore_ascii_case("Cheats") && k.eq_ignore_ascii_case("Enable") && off.iter().any(|n| n == v)
            });
            lines_changed |= gone > 0;
            record.enabled.retain(|e| !(e.settings == gs_name && plan.names_off.contains(&e.name)));
            record.groups.retain(|e| !(e.settings == gs_name && plan.names_off.contains(&e.name)));
            report.disabled = plan.names_off.clone();
        }
        for name in &plan.names {
            if !record.groups.iter().any(|g| g.settings == gs_name && &g.name == name) {
                record.groups.push(RecordedEnable { settings: gs_name.clone(), name: name.clone() });
            }
        }
        if !record.seeded.contains(&gs_name) {
            record.seeded.push(gs_name.clone());
        }
        record.save(&record_path)?;
        if lines_changed || seeded {
            if let Some(parent) = gs_path.parent() {
                std::fs::create_dir_all(parent).map_err(io(parent))?;
            }
            std::fs::write(&gs_path, gs.render()).map_err(io(&gs_path))?;
        }
        report.game_settings = Some(gs_path);
    }

    match card {
        Some(CardPlan::Install { slot, from, to, sha256, name, mount, renamed_from }) => {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(io(parent))?;
            }
            copy_new(&from, &to, &sha256)?;
            if mount {
                for (section, keys) in card_slot_settings(slot, &name) {
                    for (key, value) in keys {
                        set_settings_value(&mut emu.doc, &section, &key, &value);
                    }
                }
                emu.save_settings()?;
            }
            record.cards.push(RecordedCard { file: name, sha256, version: req.version.clone(), slot });
            report.card = Some(CardOutcome::Installed { slot, file: to, renamed_from });
        }
        Some(CardPlan::Already { slot, file, record: rec }) => {
            if let Some(r) = rec {
                record.cards.push(r);
            }
            report.card = Some(CardOutcome::AlreadyInstalled { slot, file });
        }
        None => {}
    }

    record.save(&record_path)?;
    Ok(report)
}

/// A pruned version's cheat files: what removing them does,
/// or would do. Only the launcher's own files for the version's CRC that are
/// unchanged since it put them there are removed, with the `Enable` lines it
/// added for their groups, by the same rules an install uses for the files a
/// re-release no longer ships. A file the player changed stays where it is,
/// with its groups' lines: PenguinScreen2 still loads it. The roster card is
/// never removed (it holds the player's saves), and neither is anything else
/// in the version's game settings file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removal {
    pub removed: Vec<PathBuf>,
    pub left: Vec<PathBuf>,
    /// Names taken off the version's `[Cheats] Enable` list.
    pub disabled: Vec<String>,
    /// The game settings file the names were taken out of.
    pub game_settings: Option<PathBuf>,
}

impl Removal {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.left.is_empty() && self.disabled.is_empty()
    }

    /// Lines for the prune's question, before anything is removed.
    pub fn preview(&self, version: &str) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.removed {
            out.push(format!("Version {version}'s cheat file {} is removed too.", p.display()));
        }
        if !self.disabled.is_empty() {
            out.push(format!("Turned off with them: {}.", self.disabled.join(", ")));
        }
        for p in &self.left {
            out.push(format!(
                "Version {version}'s cheat file {} was changed since the launcher put it there, so it is kept.",
                p.display()
            ));
        }
        out
    }

    /// Lines for the player, after.
    pub fn explain(&self) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.removed {
            out.push(format!("Removed the cheat file {}.", p.display()));
        }
        if !self.disabled.is_empty() {
            out.push(format!("Turned off, with the files that had them: {}.", self.disabled.join(", ")));
        }
        for p in &self.left {
            out.push(format!(
                "The cheat file {} was changed since the launcher put it there, so it was left; PenguinScreen2 still loads it.",
                p.display()
            ));
        }
        out
    }
}

fn removal_plan(emu_root: &Path, serial: &str, crc: &str) -> Result<(Emu, Record, PathBuf, PnachPlan)> {
    let settings = emu_root.join("inis").join("PenguinScreen2.ini");
    crate::session::refuse_own_profile(&[emu_root.to_path_buf(), settings])?;
    let emu = Emu::open(emu_root)?;
    crate::session::refuse_own_profile(&[emu.folder("Cheats", "cheats"), emu.folder("GameSettings", "gamesettings")])?;
    let record_path = emu.record_path();
    let record = Record::load(&record_path)?;
    // An empty set: every file of the launcher's for this CRC is one the set
    // "no longer ships".
    let plan = plan_pnach(&emu, &record, serial, crc, &[])?;
    Ok((emu, record, record_path, plan))
}

/// What [`remove_version`] would do, changing nothing.
pub fn plan_removal(emu_root: &Path, serial: &str, crc: &str) -> Result<Removal> {
    let (_, _, _, plan) = removal_plan(emu_root, serial, crc)?;
    Ok(Removal {
        removed: plan.stale.into_iter().map(|(t, _)| t).collect(),
        left: plan.stale_left,
        disabled: plan.names_off,
        game_settings: None,
    })
}

/// Remove a pruned version's cheat files and the `Enable` lines the launcher
/// added for them. Refused while the emulator runs.
pub fn remove_version(runtime: &Path, emu_root: &Path, serial: &str, crc: &str) -> Result<Removal> {
    crate::runtime::ensure_emulator_idle(runtime, crate::game_profile::Emulator::PenguinScreen2)?;
    remove_version_in(emu_root, serial, crc)
}

/// [`remove_version`] without the running-emulator check, for a caller that
/// has already made it.
pub fn remove_version_in(emu_root: &Path, serial: &str, crc: &str) -> Result<Removal> {
    let (emu, mut record, record_path, plan) = removal_plan(emu_root, serial, crc)?;
    let crc = normalize_crc(crc)?;
    let mut out = Removal { left: plan.stale_left.clone(), ..Removal::default() };
    // The game settings file is read before anything is removed, so one that
    // cannot be read stops the removal with nothing changed.
    let game = if plan.names_off.is_empty() { None } else { Some(GameSettings::read(&emu, serial, &crc)?) };
    for (target, file) in &plan.stale {
        std::fs::remove_file(target).map_err(io(target))?;
        record.pnach.retain(|x| &x.file != file);
        record.save(&record_path)?;
        out.removed.push(target.clone());
    }
    record.pnach.retain(|x| !plan.stale_gone.contains(&x.file));
    let gs_name = format!("{serial}_{crc}.ini");
    if let Some(GameSettings { path, doc: mut gs, .. }) = game {
        let off = plan.names_off.clone();
        let gone = gs.remove_pairs(&|s, k, v| {
            s.eq_ignore_ascii_case("Cheats") && k.eq_ignore_ascii_case("Enable") && off.iter().any(|n| n == v)
        });
        // The file first, then the record: a failed write leaves the record
        // still naming the lines as the launcher's.
        if gone > 0 {
            std::fs::write(&path, gs.render()).map_err(io(&path))?;
        }
        record.enabled.retain(|e| !(e.settings == gs_name && off.contains(&e.name)));
        record.groups.retain(|e| !(e.settings == gs_name && off.contains(&e.name)));
        out.disabled = off;
        out.game_settings = Some(path);
    }
    if out.left.is_empty() {
        // Nothing of the version's set is left: installing it again later is
        // its first install again (its groups turned on, as for a new version).
        record.seeded.retain(|s| s != &gs_name);
        record.enabled.retain(|e| e.settings != gs_name);
        record.groups.retain(|e| e.settings != gs_name);
    }
    record.save(&record_path)?;
    Ok(out)
}

/// Where a game's releases are published, as the GitHub releases API for
/// one tag. `None` for a game with no such releases.
pub fn release_api(profile: &crate::game_profile::GameProfile) -> Option<&'static str> {
    match profile.id {
        "madden09" => Some("https://api.github.com/repos/maddendeluxe/madden09deluxe/releases/tags/"),
        _ => None,
    }
}

/// What a release file is to the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReleaseKind {
    Pnach,
    RosterCard,
}

/// One file of a release the launcher installs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFile {
    pub name: String,
    pub kind: ReleaseKind,
    pub size: u64,
    /// The SHA-256 the release published, lower case.
    pub sha256: String,
    pub url: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

/// The files of a release the launcher installs: its `.pnach` files and its
/// `.ps2` memory cards. A file the release published no SHA-256 for is
/// refused rather than trusted.
pub fn release_files(api_json: &[u8]) -> Result<Vec<ReleaseFile>> {
    let release: ApiRelease = serde_json::from_slice(api_json)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    let mut out = Vec::new();
    for a in release.assets {
        let lower = a.name.to_ascii_lowercase();
        let (kind, ext) = if lower.ends_with(".pnach") {
            (ReleaseKind::Pnach, ".pnach".len())
        } else if lower.ends_with(".ps2") {
            (ReleaseKind::RosterCard, ".ps2".len())
        } else {
            continue;
        };
        // A name that is only the extension is no file the launcher can name.
        if a.name[..a.name.len() - ext].trim().is_empty() {
            continue;
        }
        if a.name.contains('/') || a.name.contains('\\') || a.name.chars().any(char::is_control) {
            continue;
        }
        let sha = a
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| crate::update_chain::is_sha256(h))
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| Error::player(RELEASE_FILE_HAS_NO_CHECKSUM))?;
        out.push(ReleaseFile { name: a.name, kind, size: a.size, sha256: sha, url: a.browser_download_url });
    }
    Ok(out)
}

/// Read one release's files from the releases API (`api` + `tag`).
pub fn fetch_release_files(api: &str, tag: &str) -> Result<Vec<ReleaseFile>> {
    if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err(Error::player(RELEASE_FILE_CHANGED));
    }
    let body = crate::net::text_agent()
        .get(&format!("{api}{tag}"))
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?
        .into_string()
        .map_err(Error::PlainIo)?;
    release_files(body.as_bytes())
}

#[derive(Deserialize)]
struct ApiTag {
    tag_name: String,
}

/// Said when more than one release could be a version's.
pub const RELEASE_TAG_AMBIGUOUS: &str = "More than one release of the team could be this version's, so the launcher did not choose one. Fetch the release's files by its tag, then install them.";

/// The tag of the release a version comes from, read from the releases
/// API's list (`[{"tag_name": ...}]`): the one tag that is `v<version>`, or
/// `v<version>-` and a suffix (`v0.6.1-beta` for 0.6.1; `v0.6-beta` for 0.6,
/// never `v0.6.1-beta`). `None` when no release names the version.
pub fn release_tag_for(list_json: &[u8], version: &str) -> Result<Option<String>> {
    let tags: Vec<ApiTag> = serde_json::from_slice(list_json)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    let exact = format!("v{version}");
    let prefix = format!("v{version}-");
    let found: Vec<String> =
        tags.into_iter().map(|t| t.tag_name).filter(|t| *t == exact || t.starts_with(&prefix)).collect();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one.clone())),
        _ => Err(Error::player(RELEASE_TAG_AMBIGUOUS)),
    }
}

/// The releases list's address for a release API (`.../releases/tags/`):
/// `.../releases?per_page=100`. GitHub answers `.../releases/?per_page=100`
/// (a slash before the query) with 404, so no slash is left at the end.
pub fn release_list_url(api: &str) -> String {
    let base = api.trim_end_matches('/');
    let base = base.strip_suffix("/tags").unwrap_or(base).trim_end_matches('/');
    format!("{base}?per_page=100")
}

/// Read the releases list ([`release_list_url`]) and find a version's tag.
pub fn fetch_release_tag(api: &str, version: &str) -> Result<Option<String>> {
    let list = release_list_url(api);
    let body = crate::net::text_agent()
        .get(&list)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?
        .into_string()
        .map_err(Error::PlainIo)?;
    release_tag_for(body.as_bytes(), version)
}

/// The list a fetch leaves beside the files it downloaded.
pub const RELEASE_LIST: &str = "release-files.json";

/// Download every file of `files` into `dir`, each checked against its
/// published size and SHA-256 before it takes its name. A file already there
/// with the right SHA-256 is kept. Writes [`RELEASE_LIST`] last.
pub fn download(files: &[ReleaseFile], dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let mut out = Vec::new();
    for f in files {
        let target = dir.join(&f.name);
        if target.is_file() && file_sha256(&target)? == f.sha256 {
            out.push(target);
            continue;
        }
        if target.symlink_metadata().is_ok() {
            return Err(Error::player(RELEASE_FILE_CHANGED));
        }
        let part = target.with_extension("launcher-part");
        let _ = std::fs::remove_file(&part);
        let response = crate::net::file_agent()
            .get(&f.url)
            .call()
            .map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?;
        {
            let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(io(&part))?;
            let mut reader = response.into_reader().take(f.size + 1);
            std::io::copy(&mut reader, &mut dst).map_err(io(&part))?;
            dst.sync_all().map_err(io(&part))?;
        }
        let ok = std::fs::metadata(&part).map(|m| m.len() == f.size).unwrap_or(false) && file_sha256(&part)? == f.sha256;
        if !ok {
            let _ = std::fs::remove_file(&part);
            return Err(Error::player(RELEASE_FILE_CHANGED));
        }
        let linked = std::fs::hard_link(&part, &target).map_err(io(&target));
        let _ = std::fs::remove_file(&part);
        linked?;
        out.push(target);
    }
    let list = dir.join(RELEASE_LIST);
    let bytes = serde_json::to_vec_pretty(files)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    std::fs::write(&list, bytes).map_err(io(&list))?;
    Ok(out)
}

/// The files a fetch left in `dir`, each checked against the SHA-256 the
/// release published: the pnach set, and the roster card with its SHA-256.
pub fn fetched(dir: &Path) -> Result<(Vec<PathBuf>, Option<(PathBuf, Option<String>)>)> {
    let list = dir.join(RELEASE_LIST);
    let bytes = std::fs::read(&list).map_err(io(&list))?;
    let files: Vec<ReleaseFile> = serde_json::from_slice(&bytes)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    let mut pnach = Vec::new();
    let mut card = None;
    for f in files {
        let path = dir.join(&f.name);
        if file_sha256(&path)? != f.sha256 {
            return Err(Error::player(RELEASE_FILE_CHANGED));
        }
        match f.kind {
            ReleaseKind::Pnach => pnach.push(path),
            ReleaseKind::RosterCard => {
                if card.is_none() {
                    card = Some((path, Some(f.sha256)));
                }
            }
        }
    }
    Ok((pnach, card))
}

#[cfg(test)]
#[path = "version_files_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "version_files_check_tests.rs"]
mod check_tests;
