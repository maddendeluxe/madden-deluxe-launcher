//! The cheats list: the Deluxe release's cheat files for the player's own
//! version, each one switched on or off by the player.
//!
//! The team publishes a version's cheats as one zip (`v0.7.cheats.zip`), one
//! `.pnach` file per cheat, each named for the game's CRC
//! (`0647B0F8_first-person.pnach`). The launcher:
//!
//! - downloads the zip once, checked against the SHA-256 the release
//!   published ([`fetch_zip`]), and reads it with limits on the number and
//!   size of its files ([`read_zip`]). It never writes a file by the zip's
//!   own names: each cheat is read into memory and named by the launcher;
//! - offers only the files named for the CRC of the player's own version;
//! - starts every cheat off. A switch means: the cheat's file is in the
//!   emulator's cheats folder, as `<serial>_<CRC>-<cheat>.pnach`, and each of
//!   its named groups is on the game's `[Cheats] Enable` list; or the file is
//!   not there and the launcher's own `Enable` lines for its groups are gone
//!   ([`apply`]). The state shown is read back from those files ([`view`]);
//! - refuses two cheats that write the same address ([`clashes`]), worked
//!   out from the files, so the team's alternative cameras are one at a time
//!   without a list in the launcher;
//! - never touches a cheat file it did not write, or one the player changed
//!   since: such a file is shown as the player's and left as it is.
//!
//! The files and `Enable` lines it writes go in the same record as the
//! version-files installer's ([`crate::version_files::Record`]), so removing a
//! version removes them too.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::version_files::{self as vf, Emu, GameSettings, Record, RecordedEnable, RecordedFile};
use crate::{Error, Result};

/// The end of the name of a release's cheats zip.
pub const ZIP_SUFFIX: &str = ".cheats.zip";
/// The largest cheats zip the launcher downloads.
pub const ZIP_MAX: u64 = 8 << 20;
const MAX_ENTRIES: usize = 64;
const MAX_FILE: u64 = 1 << 20;
const MAX_TOTAL: u64 = 16 << 20;

/// Said when the zip is not one the launcher reads.
pub const ZIP_REFUSED: &str = "The release's cheats file is not a zip the launcher can read safely (too many files, a file too large, or not a zip), so no cheats are offered.";
/// Said when the release has no cheats zip.
pub const NO_CHEATS: &str = "This Deluxe version's release has no cheats.";
/// Said when the release's zip has no file for the player's version.
pub const NO_CHEATS_FOR_THIS_VERSION: &str = "The release's cheats are for another build of the game, so none are offered for your version.";
/// Said when the release published no SHA-256 for its zip.
pub const ZIP_HAS_NO_CHECKSUM: &str = "The release did not publish a checksum for its cheats file, so the launcher does not use it.";
/// Said when two cheats that are to be on write the same address.
pub const CHEATS_CLASH: &str = "Two of the cheats you chose change the same part of the game (the Superstar cameras are alternatives), so only one of them can be on. Turn the other one off first.";
/// Said when a switch names a cheat the release does not have.
pub const UNKNOWN_CHEAT: &str = "That cheat is not in this version's release. Close the list and open it again.";

/// One cheat of a release, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cheat {
    /// The cheat's own name, from its file name: `first-person`.
    pub id: String,
    /// A plain name for the list.
    pub title: String,
    /// The file's own description line, when it has one.
    pub about: String,
    /// Its named groups. Empty: the emulator runs every line once the file is there.
    pub groups: Vec<String>,
    /// Whether the team marks it as a test (its own text says so).
    pub test: bool,
    /// The addresses it writes, as `<cpu>:<address>`.
    #[serde(skip)]
    pub writes: BTreeSet<String>,
    #[serde(skip)]
    pub text: String,
    #[serde(skip)]
    pub sha256: String,
}

/// Plain names for the cheats the launcher knows, by id (lower case).
fn known_title(id: &str) -> Option<&'static str> {
    Some(match id.to_ascii_lowercase().as_str() {
        "first-person" => "First-person camera",
        "fix_fantasychallenge" => "Fantasy Challenge fix",
        "madden09_superstar_1_5x_cam" => "Superstar camera: zoomed out 1.5x",
        "madden09_superstar_2_0x_cam" => "Superstar camera: regular-game distance",
        "madden09_superstar_regularcam" => "Superstar camera: normal",
        "scorebug_playoffseeds" => "Playoff seeds in the scorebug",
        "specialgames" => "Special game stadiums (Super Bowl, Mexico, London)",
        "throwbackfields" => "Throwback fields",
        _ => return None,
    })
}

/// The first description the file gives: a `comment=` or `description=`
/// value, else its first `//` line.
fn about_of(text: &str) -> String {
    let mut first_comment = None;
    for line in text.lines() {
        let l = line.trim();
        for key in ["comment=", "description="] {
            if let Some(v) = l.strip_prefix(key) {
                return v.trim().to_string();
            }
        }
        if first_comment.is_none() {
            if let Some(c) = l.strip_prefix("//") {
                let c = c.trim();
                if !c.is_empty() && c.chars().any(char::is_alphabetic) {
                    first_comment = Some(c.to_string());
                }
            }
        }
    }
    first_comment.unwrap_or_default()
}

/// The addresses a pnach's `patch=` lines write: `patch=<when>,<cpu>,<address>,<type>,<value>`.
pub fn writes_of(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in vf::patch_lines(text) {
        let l = vf::trim_patch_line(line);
        let Some(rest) = l.strip_prefix("patch=").or_else(|| l.strip_prefix("patch =")) else { continue };
        let fields: Vec<&str> = rest.split(',').map(str::trim).collect();
        if fields.len() < 3 {
            continue;
        }
        let addr = fields[2].trim_start_matches("0x").trim_start_matches("0X");
        if let Ok(a) = u32::from_str_radix(addr, 16) {
            out.insert(format!("{}:{a:08X}", fields[1].to_ascii_uppercase()));
        }
    }
    out
}

fn clean_id(stem: &str) -> String {
    stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' }).collect()
}

/// The cheats of a zip that are for `crc`: each `.pnach` whose name starts
/// with `<CRC>_`, in name order. Folders inside the zip are not looked in.
/// A zip with more than 64 files, a file over 1 MiB, more than 16 MiB in
/// all, or that is not a zip is refused; a file that is not text, or whose
/// group header the emulator would misread, is left out.
pub fn read_zip(bytes: &[u8], crc: &str) -> Result<Vec<Cheat>> {
    let crc = vf::normalize_crc(crc)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| Error::player(ZIP_REFUSED))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::player(ZIP_REFUSED));
    }
    let prefix = format!("{}_", crc.to_ascii_lowercase());
    let mut total = 0u64;
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|_| Error::player(ZIP_REFUSED))?;
        if !entry.is_file() {
            continue;
        }
        let name = entry.name().to_string();
        if name.contains('/') || name.contains('\\') {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with(&prefix) || !lower.ends_with(".pnach") {
            continue;
        }
        let mut buf = Vec::new();
        let read = (&mut entry).take(MAX_FILE + 1).read_to_end(&mut buf).map_err(|_| Error::player(ZIP_REFUSED))?;
        if read as u64 > MAX_FILE {
            return Err(Error::player(ZIP_REFUSED));
        }
        total += read as u64;
        if total > MAX_TOTAL {
            return Err(Error::player(ZIP_REFUSED));
        }
        let Ok(text) = String::from_utf8(buf) else { continue };
        if vf::misread_header(&text).is_some() {
            continue;
        }
        let id = clean_id(&name[prefix.len()..name.len() - ".pnach".len()]);
        if id.is_empty() {
            continue;
        }
        let test = marked_test(&text);
        let sha256 = sha256_hex(text.as_bytes());
        out.push(Cheat {
            title: known_title(&id).map(str::to_string).unwrap_or_else(|| id.replace('_', " ")),
            about: about_of(&text),
            groups: vf::group_names(&text),
            test,
            writes: writes_of(&text),
            id,
            text,
            sha256,
        });
    }
    out.sort_by(|a, b| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()));
    Ok(out)
}

/// Whether the team marks a cheat as a test: a label such as `Test A`,
/// `Test N` or `Test M4` (the word `Test`, then one to three capital letters
/// or digits) in its own name lines (`gametitle=`, `comment=`, a `[group]`
/// header), or "confirmation is still needed" anywhere. A `// Test G` note
/// in the body is the team's history of the code, not a mark.
fn marked_test(text: &str) -> bool {
    if text.to_ascii_lowercase().contains("confirmation is still needed") {
        return true;
    }
    text.lines().map(str::trim).any(|l| {
        let low = l.to_ascii_lowercase();
        let named = low.starts_with("gametitle=") || low.starts_with("comment=") || (l.starts_with('[') && l.ends_with(']'));
        named && has_test_label(l)
    })
}

fn has_test_label(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while let Some(at) = line[i..].find("Test") {
        let start = i + at;
        let mut j = start + 4;
        i = start + 4;
        if start > 0 && b[start - 1].is_ascii_alphanumeric() {
            continue;
        }
        let spaces = j;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j == spaces {
            continue;
        }
        let label = j;
        while j < b.len() && (b[j].is_ascii_uppercase() || b[j].is_ascii_digit()) {
            j += 1;
        }
        let len = j - label;
        if (1..=3).contains(&len) && (j == b.len() || !b[j].is_ascii_alphanumeric()) {
            return true;
        }
    }
    false
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Pairs of cheats among `on` that write the same address, by title.
pub fn clashes(cheats: &[Cheat], on: &[String]) -> Vec<(String, String)> {
    let chosen: Vec<&Cheat> = cheats.iter().filter(|c| on.contains(&c.id)).collect();
    let mut out = Vec::new();
    for (i, a) in chosen.iter().enumerate() {
        for b in &chosen[i + 1..] {
            if !a.writes.is_disjoint(&b.writes) {
                out.push((a.title.clone(), b.title.clone()));
            }
        }
    }
    out
}

/// The file name a cheat gets in the emulator's cheats folder. The emulator
/// loads every `<serial>_<CRC>*.pnach` there for the game.
pub fn installed_name(serial: &str, crc: &str, cheat: &Cheat) -> String {
    format!("{serial}_{crc}-{}.pnach", cheat.id)
}

/// One cheat and whether it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheatState {
    #[serde(flatten)]
    pub cheat: Cheat,
    pub on: bool,
    /// A file of its name is in the cheats folder that the launcher did not
    /// write, or that changed since: it is left as it is, and has no switch.
    pub yours: bool,
}

/// The list for one version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub cheats: Vec<CheatState>,
    /// The game's own settings turn cheats off (`[EmuCore] EnableCheats = false`):
    /// nothing in the list runs until the player turns them on in PenguinScreen2.
    pub off_for_this_game: bool,
    /// Cheats the launcher turned on that this list no longer has (a
    /// re-release without them, a file the list now refuses): the emulator
    /// still loads them until [`apply`] removes them.
    pub left_over: Vec<String>,
}

enum Present {
    No,
    Ours,
    Yours,
}

fn present(record: &Record, target: &Path, name: &str) -> Result<Present> {
    if target.symlink_metadata().is_err() {
        return Ok(Present::No);
    }
    let ours = record.pnach.iter().find(|f| f.file == name);
    match ours {
        Some(f) if target.is_file() && vf::file_sha256(target)?.eq_ignore_ascii_case(&f.sha256) => Ok(Present::Ours),
        _ => Ok(Present::Yours),
    }
}

/// The launcher's own unchanged files, for this serial and CRC, of cheats
/// that are not in `cheats`, and the record's entries whose file is gone.
fn left_over(record: &Record, folder: &Path, serial: &str, crc: &str, cheats: &[Cheat]) -> Result<(Vec<(PathBuf, String)>, Vec<String>)> {
    let prefix = format!("{serial}_{crc}-");
    let mut files = Vec::new();
    let mut gone = Vec::new();
    for f in record.pnach.iter().filter(|f| f.cheat && f.file.starts_with(&prefix) && f.file.ends_with(".pnach")) {
        if cheats.iter().any(|c| installed_name(serial, crc, c) == f.file) {
            continue;
        }
        let target = folder.join(&f.file);
        match present(record, &target, &f.file)? {
            Present::Ours => files.push((target, f.file.clone())),
            Present::No => gone.push(f.file.clone()),
            Present::Yours => {}
        }
    }
    Ok((files, gone))
}

/// A plain name for an installed cheat file, `<serial>_<CRC>-<id>.pnach`.
fn title_of_file(serial: &str, crc: &str, file: &str) -> String {
    let id = file.strip_prefix(&format!("{serial}_{crc}-")).and_then(|s| s.strip_suffix(".pnach")).unwrap_or(file);
    known_title(id).map(str::to_string).unwrap_or_else(|| id.replace('_', " "))
}

/// Whether each cheat is on in the emulator folder `emu_root`
/// (`<datapath>/PenguinScreen2`), read from the files there.
pub fn view(emu_root: &Path, serial: &str, crc: &str, cheats: &[Cheat]) -> Result<View> {
    let crc = vf::normalize_crc(crc)?;
    let emu = Emu::open(emu_root)?;
    let record = Record::load(&emu.record_path())?;
    let game = GameSettings::read(&emu, serial, &crc)?;
    let listed = vf::enable_list(&game.doc);
    let folder = emu.folder("Cheats", "cheats");
    let mut out = Vec::new();
    for c in cheats {
        let name = installed_name(serial, &crc, c);
        let (on, yours) = match present(&record, &folder.join(&name), &name)? {
            Present::No => (false, false),
            Present::Ours => (c.groups.iter().all(|g| listed.contains(g)), false),
            Present::Yours => (false, true),
        };
        out.push(CheatState { cheat: c.clone(), on, yours });
    }
    let off = vf::settings_value(&game.doc, "EmuCore", "EnableCheats").is_some_and(|v| v.trim().eq_ignore_ascii_case("false"));
    let left = left_over(&record, &folder, serial, &crc, cheats)?.0.iter().map(|(_, f)| title_of_file(serial, &crc, f)).collect();
    Ok(View { cheats: out, off_for_this_game: off, left_over: left })
}

/// What [`apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Applied {
    pub turned_on: Vec<String>,
    pub turned_off: Vec<String>,
    /// The player's own files of a cheat's name, left as they are.
    pub left: Vec<String>,
    /// Cheats the launcher had turned on that the list no longer has: removed.
    pub removed: Vec<String>,
}

impl Applied {
    pub fn explain(&self) -> String {
        let mut parts = Vec::new();
        if !self.turned_on.is_empty() {
            parts.push(format!("On: {}.", self.turned_on.join(", ")));
        }
        if !self.turned_off.is_empty() {
            parts.push(format!("Off: {}.", self.turned_off.join(", ")));
        }
        if !self.left.is_empty() {
            parts.push(format!("Left as they are, because the files are yours: {}.", self.left.join(", ")));
        }
        if !self.removed.is_empty() {
            parts.push(format!("Removed, because the release no longer has them: {}.", self.removed.join(", ")));
        }
        if parts.is_empty() {
            "Nothing changed.".to_string()
        } else {
            parts.push("Changes take effect the next time you press Play; a save state keeps the cheats it was made with.".into());
            parts.join(" ")
        }
    }
}

/// Make exactly the cheats in `on` the ones that are on (an empty `on`
/// turns every cheat of the list off), and remove the launcher's own
/// unchanged files of cheats the list no longer has. Refuses, with nothing
/// changed, a name the list does not have and two cheats that write the
/// same address.
/// Run only while the emulator is closed (the caller holds the launch lock).
pub fn apply(emu_root: &Path, serial: &str, crc: &str, cheats: &[Cheat], on: &[String]) -> Result<Applied> {
    let crc = vf::normalize_crc(crc)?;
    if on.iter().any(|id| !cheats.iter().any(|c| &c.id == id)) {
        return Err(Error::player(UNKNOWN_CHEAT));
    }
    if !clashes(cheats, on).is_empty() {
        return Err(Error::player(CHEATS_CLASH));
    }
    let settings = emu_root.join("inis").join("PenguinScreen2.ini");
    crate::session::refuse_own_profile(&[emu_root.to_path_buf(), settings])?;
    let emu = Emu::open(emu_root)?;
    let folder = emu.folder("Cheats", "cheats");
    crate::session::refuse_own_profile(&[folder.clone(), emu.folder("GameSettings", "gamesettings")])?;
    let record_path = emu.record_path();
    let mut record = Record::load(&record_path)?;
    let GameSettings { path: gs_path, name: gs_name, doc: mut gs } = GameSettings::read(&emu, serial, &crc)?;
    let mut done = Applied::default();

    // Plan every file first.
    let mut plan: Vec<(&Cheat, PathBuf, String, Present, bool)> = Vec::new();
    for c in cheats {
        let name = installed_name(serial, &crc, c);
        let target = folder.join(&name);
        let state = present(&record, &target, &name)?;
        plan.push((c, target, name, state, on.contains(&c.id)));
    }

    std::fs::create_dir_all(&folder).map_err(vf::io(&folder))?;
    let mut groups_on: Vec<String> = Vec::new();
    let mut groups_off: Vec<String> = Vec::new();
    for (c, target, name, state, want) in plan {
        match (state, want) {
            (Present::Yours, _) => {
                if want {
                    done.left.push(c.title.clone());
                }
            }
            (Present::No, true) => {
                write_new(&target, c.text.as_bytes())?;
                record.pnach.retain(|f| f.file != name);
                record.pnach.push(RecordedFile { file: name, sha256: c.sha256.clone(), cheat: true });
                record.save(&record_path)?;
                groups_on.extend(c.groups.iter().cloned());
                done.turned_on.push(c.title.clone());
            }
            (Present::Ours, true) => {
                let listed = vf::enable_list(&gs);
                if c.groups.iter().any(|g| !listed.contains(g)) {
                    done.turned_on.push(c.title.clone());
                }
                groups_on.extend(c.groups.iter().cloned());
            }
            (Present::Ours, false) => {
                std::fs::remove_file(&target).map_err(vf::io(&target))?;
                record.pnach.retain(|f| f.file != name);
                record.save(&record_path)?;
                groups_off.extend(c.groups.iter().cloned());
                done.turned_off.push(c.title.clone());
            }
            (Present::No, false) => groups_off.extend(c.groups.iter().cloned()),
        }
    }

    // The launcher's own files of cheats the list no longer has: the
    // emulator would still load them, and the window could not switch them off.
    let (stale, gone) = left_over(&record, &folder, serial, &crc, cheats)?;
    for (target, file) in stale {
        let bytes = std::fs::read(&target).map_err(vf::io(&target))?;
        groups_off.extend(vf::group_names(&String::from_utf8_lossy(&bytes)));
        std::fs::remove_file(&target).map_err(vf::io(&target))?;
        record.pnach.retain(|f| f.file != file);
        record.save(&record_path)?;
        done.removed.push(title_of_file(serial, &crc, &file));
    }
    record.pnach.retain(|f| !gone.contains(&f.file));

    // Then the game's Enable list: the launcher's own lines for groups that
    // are off go; each group that is on is listed once.
    let mut changed = false;
    let off: Vec<String> = groups_off
        .into_iter()
        .filter(|g| record.enabled.iter().any(|e| e.settings == gs_name && &e.name == g))
        .filter(|g| !groups_on.contains(g))
        .collect();
    if !off.is_empty() {
        let gone = gs.remove_pairs(&|s, k, v| {
            s.eq_ignore_ascii_case("Cheats") && k.eq_ignore_ascii_case("Enable") && off.iter().any(|n| n == v)
        });
        changed |= gone > 0;
        record.enabled.retain(|e| !(e.settings == gs_name && off.contains(&e.name)));
    }
    let listed = vf::enable_list(&gs);
    let cheats_section = vf::section_spelling(&gs, "Cheats");
    let mut lines = gs.raw_lines(&cheats_section);
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut added = false;
    for g in &groups_on {
        if !listed.contains(g) && !lines.iter().any(|l| l.trim() == format!("Enable = {g}")) {
            lines.push(format!("Enable = {g}"));
            record.enabled.push(RecordedEnable { settings: gs_name.clone(), name: g.clone() });
            added = true;
        }
    }
    if added {
        changed |= gs.replace_raw_lines(&cheats_section, &lines);
    }
    if !done.turned_on.is_empty() && vf::settings_value(&gs, "EmuCore", "EnableCheats").is_none() {
        vf::set_settings_value(&mut gs, "EmuCore", "EnableCheats", "true");
        changed = true;
    }
    record.save(&record_path)?;
    if changed {
        if let Some(parent) = gs_path.parent() {
            std::fs::create_dir_all(parent).map_err(vf::io(parent))?;
        }
        std::fs::write(&gs_path, gs.render()).map_err(vf::io(&gs_path))?;
    }
    Ok(done)
}

/// Write `bytes` to `to`, which must not exist: under a temporary name, then
/// linked into place, which fails rather than replace a file.
fn write_new(to: &Path, bytes: &[u8]) -> Result<()> {
    let part = to.with_extension("launcher-part");
    let _ = std::fs::remove_file(&part);
    {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(vf::io(&part))?;
        f.write_all(bytes).map_err(vf::io(&part))?;
        f.sync_all().map_err(vf::io(&part))?;
    }
    let linked = std::fs::hard_link(&part, to).map_err(vf::io(to));
    let _ = std::fs::remove_file(&part);
    linked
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

/// A release's cheats zip, read from the releases API's reply for one tag:
/// its name, size, published SHA-256 and address. `Ok(None)` when the
/// release has none.
pub fn zip_asset(api_json: &[u8]) -> Result<Option<(String, u64, String, String)>> {
    let release: ApiRelease = serde_json::from_slice(api_json)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
    let Some(a) = release.assets.into_iter().find(|a| a.name.to_ascii_lowercase().ends_with(ZIP_SUFFIX)) else {
        return Ok(None);
    };
    if a.name.contains('/') || a.name.contains('\\') || a.name.chars().any(char::is_control) || a.size > ZIP_MAX {
        return Err(Error::player(ZIP_REFUSED));
    }
    let sha = a
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| crate::update_chain::is_sha256(h))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| Error::player(ZIP_HAS_NO_CHECKSUM))?;
    Ok(Some((a.name, a.size, sha, a.browser_download_url)))
}

/// Download a release's cheats zip into `dir` (kept there: a zip already
/// there with the published SHA-256 is used as it is) and return its bytes.
/// `Ok(None)` when the release has none.
pub fn fetch_zip(api: &str, tag: &str, dir: &Path) -> Result<Option<Vec<u8>>> {
    if !tag.chars().any(|c| c.is_ascii_alphanumeric()) || !tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err(Error::player(vf::RELEASE_FILE_CHANGED));
    }
    let body = crate::net::text_agent()
        .get(&format!("{api}{tag}"))
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?
        .into_string()
        .map_err(Error::PlainIo)?;
    let Some((name, size, sha, url)) = zip_asset(body.as_bytes())? else { return Ok(None) };
    let target = dir.join(&name);
    if let Ok(bytes) = std::fs::read(&target) {
        if sha256_hex(&bytes) == sha {
            return Ok(Some(bytes));
        }
    }
    let response = crate::net::file_agent().get(&url).call().map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?;
    let mut bytes = Vec::new();
    response.into_reader().take(size + 1).read_to_end(&mut bytes).map_err(Error::PlainIo)?;
    if bytes.len() as u64 != size || sha256_hex(&bytes) != sha {
        return Err(Error::player(vf::RELEASE_FILE_CHANGED));
    }
    std::fs::create_dir_all(dir).map_err(vf::io(dir))?;
    let part = target.with_extension("launcher-part");
    std::fs::write(&part, &bytes).map_err(vf::io(&part))?;
    std::fs::rename(&part, &target).map_err(vf::io(&target))?;
    Ok(Some(bytes))
}

#[cfg(test)]
#[path = "cheats_tests.rs"]
mod tests;
