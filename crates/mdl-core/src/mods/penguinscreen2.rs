//! JSGME texture mods, applied inside the one texture pack folder
//! PenguinScreen2 loads.
//!
//! # The one folder
//!
//! PenguinScreen2 reads a game's textures from
//! `<data>/textures/<serial>/replacements/<pack>--v<version>/` (the pack name
//! in lowercase letters, digits and single hyphens, the version starting with
//! a digit). Each kept Madden 09 Deluxe version has its own pack, and its
//! PenguinScreen2 conversion file names the pack by its base name
//! (`textures.pack: madden09deluxe-0-6-1`), so the folder's `--v` part can
//! follow pack updates. The texture downloader installs the pack straight
//! into that folder and renames it when a sync changes its version. There is
//! no second folder and there are no links: **the launcher never writes a
//! pack file**. It does two things inside the folder, both recorded:
//!
//! - it copies a turned-on mod's files in, at the paths the mod's own
//!   `replacements/` folder has them (`- 1 2 user-customs/...` in the team's
//!   mods), the way JSGME does;
//! - it hides a pack file a mod's texture replaces, by the downloader's own
//!   rule for a disabled file: a `-` in front of the file name
//!   (`f1-f1-00006214.png` becomes `-f1-f1-00006214.png`). The emulator keys
//!   a texture by its file name ([`texture_key`]) and keeps the first file it
//!   finds for a key, and its scan is not sorted, so without this the pack's
//!   own field could win over the mod's.
//!
//! Turning a mod off removes exactly the files the launcher placed (a file
//! the player has since changed is left) and gives each hidden file its name
//! back. A file the launcher did not place or hide is never removed, renamed
//! or overwritten.
//!
//! # The record, and the downloader's sync
//!
//! The record is [`MODS_RECORD`] at the root of the pack folder, so it moves
//! with the folder when the downloader renames it. The downloader's sync
//! never touches a path that contains `user-customs`, `MODS` or `JSGME`, or
//! has a part starting with `.` ([`downloader_skips`]): so it never removes
//! or replaces the record (a hidden name) or a mod file (under
//! `user-customs`), and a hidden pack file stays hidden (it checks the
//! disabled copy and, if the pack changed that file, writes the new bytes to
//! the disabled name). A mod file outside such a path would be removed or
//! replaced by the next sync, so such a mod is refused by name.
//!
//! # Locks
//!
//! The downloader and the launcher share one lock per pack,
//! `replacements/.<base>.lock` ([`pack_lock_path`]). Whoever holds it is the
//! only one changing files in that pack folder; the launcher touches nothing
//! while the downloader holds it, and a lock whose process is gone is taken
//! over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::jsgme::{read_deluxe_mod, DeluxeMod, DELUXE_MODS_DIR};
use crate::platform::{Error, Result};
use crate::player_ps2::holds_anything;
use crate::supervisor::Supervisor;

/// The launcher's record of the mod files it placed and the pack files it
/// hid, at the root of the pack folder. A hidden name: the downloader's sync
/// skips it, and the emulator loads only `.png` and `.dds` files.
pub const MODS_RECORD: &str = ".launcher-mods.json";
/// The record being written, renamed over [`MODS_RECORD`] when complete.
pub const MODS_RECORD_TMP: &str = ".launcher-mods.json.tmp";
/// A second copy of the record, written after it: read when the record
/// itself is damaged, so a hidden pack file is never left hidden for good.
pub const MODS_RECORD_COPY: &str = ".launcher-mods.copy.json";
pub(crate) const MODS_RECORD_COPY_TMP: &str = ".launcher-mods.copy.json.tmp";
/// Its schema.
pub const MODS_SCHEMA: &str = "mdl.ps2.pack-mods.v1";
/// Who the launcher says it is in the pack lock it takes.
pub const LOCK_HOLDER: &str = "madden-deluxe-launcher";

/// The one lock the texture downloader and the launcher share for a pack:
/// `replacements/.<base>.lock`, holding `{"holder": <name>, "pid": <pid>, "started": <RFC 3339>}`,
/// taken with create-new and deleted when done. Whoever holds it is the only
/// one placing or removing files in that pack folder.
pub fn pack_lock_path(replacements: &Path, base: &str) -> PathBuf {
    replacements.join(format!(".{base}.lock"))
}

/// The base name of a pack folder `<base>--v<version>`.
pub fn pack_base_of(pack: &Path) -> String {
    let name = name_of(pack);
    name.split_once("--v").map(|(b, _)| b.to_string()).unwrap_or(name)
}

/// The folder the downloader keeps beside a pack's folder for its MODS/,
/// alternates/, JSGME files and install record: `textures/<serial>/<base>/`.
pub fn pack_side_dir(replacements: &Path, base: &str) -> PathBuf {
    replacements.parent().map(|t| t.join(base)).unwrap_or_default()
}
/// The record an earlier launcher build left in the composed pack folder it
/// made (a second folder of links, retired by [`retire_composed_folders`]).
pub const PLACED_MARKER: &str = "launcher-composed.json";
/// That record's temporary name.
pub const RECORD_TMP: &str = "launcher-composed.json.tmp";
/// The pack's base name for the stock-named Deluxe pack.
pub const DELUXE_PACK_NAME: &str = "madden09deluxe";

/// A seeded fault for the tests' RED runs (`MDL_TEXC_SEED=<name>,...`).
/// Always false outside the tests.
#[cfg(test)]
pub(crate) fn seeded(fault: &str) -> bool {
    std::env::var("MDL_TEXC_SEED").is_ok_and(|v| v.split(',').any(|x| x == fault))
}
#[cfg(not(test))]
pub(crate) fn seeded(_fault: &str) -> bool {
    false
}

/// The record's file name ([`MODS_RECORD`]).
fn record_file() -> &'static str {
    if seeded("record-visible") { "launcher-mods.json" } else { MODS_RECORD }
}

fn refused(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message))
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

/// A version's name in a file or pack name: lowercase, every run of other
/// characters one hyphen (`0.6.1` gives `0-6-1`, `0.4 online-fix` gives
/// `0-4-online-fix`).
pub fn version_slug(version: &str) -> String {
    let mut out = String::new();
    for c in version.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// The pack base name a version uses when no setting names one:
/// `madden09deluxe-<version slug>`.
pub fn default_pack_base(version: &str) -> String {
    format!("{DELUXE_PACK_NAME}-{}", version_slug(version))
}

/// The pack base name a kept version uses: the one the settings name for it
/// (`texture_packs`), else [`default_pack_base`]. Which pack an older
/// version uses is the player's (and the team's) choice, so it is a setting.
pub fn pack_base_for(settings: &crate::settings::Settings, version: &str) -> String {
    settings.texture_packs.get(version).cloned().unwrap_or_else(|| default_pack_base(version))
}

/// Whether a pack base name is one PenguinScreen2 accepts before `--v`.
pub fn is_pack_base(base: &str) -> bool {
    is_pack_folder_name(&format!("{base}--v1"))
}

/// The one folder in `replacements` that holds the pack `base` names:
/// `<base>--v<version>`. `None` when there is none; refused when there are
/// several (which one PenguinScreen2 would load is not known) or when it is
/// a link (the launcher never writes through one).
pub fn find_pack_folder(replacements: &Path, base: &str) -> Result<Option<PathBuf>> {
    if !is_pack_base(base) {
        return Err(refused(format!("{base:?} is not a texture pack name PenguinScreen2 accepts.")));
    }
    let entries = match std::fs::read_dir(replacements) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(replacements, e)),
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
        if !is_pack_folder_name(&name) || name.split_once("--v").map(|(b, _)| b) != Some(base) {
            continue;
        }
        let kind = entry.file_type().map_err(|e| io(&entry.path(), e))?;
        if kind.is_symlink() {
            return Err(refused(format!(
                "{} is a link, so the launcher does not apply mods there. Replace it with the pack folder itself.",
                entry.path().display()
            )));
        }
        if kind.is_dir() {
            found.push(entry.path());
        }
    }
    found.sort();
    match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        _ if seeded("several-packs") => Ok(found.into_iter().next()),
        _ => Err(refused(format!(
            "{} holds {} folders of the texture pack {base} ({}); PenguinScreen2 loads one. Keep the one you want and \
             move the others out of that folder.",
            replacements.display(),
            found.len(),
            found.iter().map(|p| name_of(p)).collect::<Vec<_>>().join(", ")
        ))),
    }
}

/// The texture downloader's rule for a path its sync never removes or
/// replaces (`should_skip_path` in its `sync.rs`): one that contains
/// `user-customs`, `MODS` or `JSGME`, or has a part starting with `.`.
pub fn downloader_skips(relative: &str) -> bool {
    relative.contains("user-customs")
        || relative.contains("MODS")
        || relative.contains("JSGME")
        || relative.split('/').any(|part| part.starts_with('.'))
}

/// The downloader's name for a disabled file: a `-` in front of the file
/// name, in the same folder.
pub fn hidden_path(relative: &str) -> String {
    match relative.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/-{file}"),
        None => format!("-{relative}"),
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Where the JSGME mods are when no setting names their folder: the
/// downloader keeps them beside the pack's folder,
/// `<serial textures folder>/<base>/MODS` ([`serial_textures_dir`]).
pub fn default_mods_dir(emulator_data: &Path, serial: &str, base: &str) -> PathBuf {
    serial_textures_dir(emulator_data, serial).join(base).join(DELUXE_MODS_DIR)
}

/// The launcher's own copy of a serial's textures folder,
/// `<emulator data>/textures/<serial>`: where packs were installed before the
/// pack moved to the player's own PenguinScreen2 folder.
pub fn launcher_serial_textures_dir(emulator_data: &Path, serial: &str) -> PathBuf {
    emulator_data.join("textures").join(serial)
}

/// The serial's textures folder the pack still sits in after the player chose
/// another folder in Settings: the textures folder chosen before
/// ([`crate::player_ps2::choose_textures`]) or the one in their earlier
/// PenguinScreen2 folder ([`crate::player_ps2::choose`]), with words for it.
fn previous_serial_textures_dir(emulator_data: &Path, serial: &str) -> Option<(PathBuf, &'static str)> {
    crate::player_ps2::previous_pack_dir(emulator_data, serial)
}

/// The serial's textures folder the launcher and its PenguinScreen2 use: the
/// player's own PenguinScreen2 textures folder (`<own textures>/<serial>`,
/// [`crate::player_ps2::own_textures_root`]: the folder they chose in
/// Settings, else the usual one), so PenguinScreen2 opened from its own
/// shortcut finds the same pack; or the textures folder they chose for the
/// pack in Settings ([`crate::player_ps2::choose_textures`]). Until
/// [`move_to_own_folder`] has moved it, the folder the pack still sits in: the
/// launcher's own copy ([`launcher_serial_textures_dir`]) or the player's
/// earlier folder. The launcher's own copy too when the player's folder is not
/// known. `emulator_data` is the launcher's emulator data root
/// (`<-datapath>/PenguinScreen2`).
pub fn serial_textures_dir(emulator_data: &Path, serial: &str) -> PathBuf {
    let launcher = launcher_serial_textures_dir(emulator_data, serial);
    if holds_anything(&launcher) || seeded("pack-stays") {
        return launcher;
    }
    if let Some((prev, _)) = previous_serial_textures_dir(emulator_data, serial) {
        return prev;
    }
    match crate::player_ps2::own_textures_root(emulator_data) {
        Some(root) => root.join(serial),
        None => launcher,
    }
}

/// The textures folder ([`serial_textures_dir`]'s parent) the launcher's
/// PenguinScreen2 is told about in `[Folders] Textures`.
pub fn textures_root_in_use(emulator_data: &Path, serial: &str) -> PathBuf {
    let dir = serial_textures_dir(emulator_data, serial);
    dir.parent().map(Path::to_path_buf).unwrap_or(dir)
}

/// Whether `base` is a Deluxe texture pack's base name (`madden09deluxe`, or
/// `madden09deluxe-<version>`).
pub(crate) fn is_deluxe_base(base: &str) -> bool {
    is_pack_base(base) && (base == DELUXE_PACK_NAME || base.strip_prefix(DELUXE_PACK_NAME).is_some_and(|rest| rest.starts_with('-')))
}

/// Whether the downloader's install record is in `<serial_dir>/<base>/`.
pub(crate) fn has_install_record(serial_dir: &Path, base: &str) -> bool {
    std::fs::symlink_metadata(serial_dir.join(base).join(crate::kept_versions::PACK_INSTALL_RECORD)).is_ok_and(|m| m.is_file())
}

/// The names directly in a folder, sorted; none when it cannot be read.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

/// The parts of a game's textures folder (`<textures>/<serial>/`) that are a
/// PenguinScreen2 texture pack install: the only things in it the launcher
/// counts as "the pack" and ever moves. They are each Deluxe pack folder in
/// `replacements/` (PenguinScreen2 loads a `<base>--v<version>` folder there
/// and never the loose files beside it), each such pack's side folder
/// (`<base>/`: MODS, the install record), and the folders a version prune or
/// a move set aside (`launcher-kept_*`). A pack folder or a side folder
/// counts when its base is a Deluxe pack name or the downloader's install
/// record is in the side folder.
///
/// Anything else in the folder is another program's or the player's: a pack
/// in the layout the downloader installs for PCSX2 (loose in
/// `replacements/`, `MODS/` and the JSGME files beside it), a pack of the
/// player's own, their own files. A textures folder can be shared with PCSX2,
/// so none of that is the launcher's to move.
///
/// Paths relative to `serial_dir`: the side and set-aside folders first, the
/// pack folders last, so a move that was interrupted never leaves a pack
/// folder waiting behind what belongs to it.
pub(crate) fn pack_entries(serial_dir: &Path) -> Vec<PathBuf> {
    let real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let ours = |base: &str| is_deluxe_base(base) || has_install_record(serial_dir, base);
    let mut entries = Vec::new();
    for name in names_in(serial_dir) {
        if real_dir(&serial_dir.join(&name)) && (name.starts_with("launcher-kept_") || (is_pack_base(&name) && ours(&name))) {
            entries.push(PathBuf::from(name));
        }
    }
    let replacements = serial_dir.join("replacements");
    for name in names_in(&replacements) {
        if is_pack_folder_name(&name) && real_dir(&replacements.join(&name)) && ours(&pack_base_of(Path::new(&name))) {
            entries.push(Path::new("replacements").join(name));
        }
    }
    entries
}

/// Whether `name`, a folder in `<serial_dir>/replacements/`, is a texture
/// pack of the launcher's: a Deluxe pack, or one whose side folder holds the
/// downloader's install record ([`pack_entries`] counts the same ones). A
/// named pack of the player's own is not.
pub fn is_launchers_pack_folder(serial_dir: &Path, name: &str) -> bool {
    if !is_pack_folder_name(name) {
        return false;
    }
    let base = pack_base_of(Path::new(name));
    is_deluxe_base(&base) || has_install_record(serial_dir, &base)
}

/// Whether a game's textures folder holds a pack of the launcher's
/// ([`pack_entries`]). A folder that holds only other things (a PCSX2-layout
/// pack, the player's own textures) holds no pack: nothing there waits to
/// move, and a new folder choice takes effect at once.
pub(crate) fn holds_pack(serial_dir: &Path) -> bool {
    if seeded("anything-is-a-pack") {
        return holds_anything(serial_dir);
    }
    !pack_entries(serial_dir).is_empty()
}

/// Whether `serial_dir` holds nothing but the launcher's pack (`entries`,
/// from [`pack_entries`]) and hidden files in `replacements/` (a lock): then
/// the whole folder can move in one step.
fn holds_only_the_pack(serial_dir: &Path, entries: &[PathBuf]) -> bool {
    let is_entry = |rel: PathBuf| entries.contains(&rel);
    names_in(serial_dir).into_iter().all(|n| n == "replacements" || is_entry(PathBuf::from(n)))
        && names_in(&serial_dir.join("replacements")).into_iter().all(|n| n.starts_with('.') || is_entry(Path::new("replacements").join(n)))
}

/// Whether putting `entries` into the game's textures folder `to` would mix
/// packs: a name of theirs is already there, another version of a pack that
/// is moving is there, or a named pack that is not the launcher's is there
/// (PenguinScreen2 loads a lone unnamed pack; a second one beside it would
/// stop that). Loose files and other folders there are no obstacle:
/// PenguinScreen2 does not load them, and the texture downloader installs a
/// pack beside them the same way.
fn would_mix(to: &Path, entries: &[PathBuf]) -> bool {
    if entries.iter().any(|e| std::fs::symlink_metadata(to.join(e)).is_ok()) {
        return true;
    }
    let moving: BTreeSet<String> = entries.iter().filter(|e| e.starts_with("replacements")).map(|e| pack_base_of(e)).collect();
    names_in(&to.join("replacements")).into_iter().filter(|n| is_pack_folder_name(n)).any(|n| {
        let base = pack_base_of(Path::new(&n));
        moving.contains(&base) || !(is_deluxe_base(&base) || has_install_record(to, &base))
    })
}

/// Move the launcher's pack (`entries`, relative) from one game's textures
/// folder to another, one entry at a time, leaving everything else in the
/// source where it is. Each entry is a rename on one drive, and across drives
/// [`copy_across`] (copied, checked, put in place, then removed from the
/// source). A failure stops there: what has moved stays moved, the rest
/// stays in the source, and the next call goes on from it. How it moved, or
/// why it stopped.
fn move_entries(from: &Path, to: &Path, entries: &[PathBuf]) -> std::result::Result<&'static str, String> {
    let mut how = "moved";
    for rel in entries {
        let (src, dst) = (from.join(rel), to.join(rel));
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{} could not be made: {e}", parent.display()))?;
        }
        let renamed = if forced_across() { Err(std::io::Error::from(std::io::ErrorKind::CrossesDevices)) } else { std::fs::rename(&src, &dst) };
        match renamed {
            Ok(()) => {}
            Err(e) if crosses_devices(&e) && !seeded("no-cross-copy") => {
                copy_across(&src, &dst)?;
                how = "copied to the other drive and moved";
            }
            Err(e) => return Err(format!("{}: {e}", rel.display())),
        }
    }
    // The folders the pack leaves empty go; anything else there stays.
    let _ = std::fs::remove_dir(from.join("replacements"));
    let _ = std::fs::remove_dir(from);
    Ok(how)
}

/// Move the texture pack into the folder it goes in (the player's own
/// PenguinScreen2 textures folder, or the one they chose), once: from the
/// launcher's own copy (a pack installed before), else from the folder it
/// was in before the player chose another in Settings.
///
/// From the launcher's own copy the whole `<serial>` folder moves, and only
/// into a folder that is missing or empty. From a folder of the player's,
/// only the launcher's pack moves ([`pack_entries`]): that folder may be
/// shared with PCSX2 or hold the player's own textures, which stay where they
/// are; the pack goes in beside what the new folder holds unless that would
/// mix packs ([`would_mix`]), and then the launcher keeps using the source.
///
/// A rename when both are on one drive; across drives, [`copy_across`]:
/// copied, checked file by file, put in place, and only then removed from the
/// source. Anything that fails leaves what has not moved where it was. Call
/// it while no emulator and no texture downloader runs. `None` when there
/// was nothing to do; else one sentence for the log. A move that did not
/// happen is also kept for the window
/// ([`crate::player_ps2::set_move_problem`]).
pub fn move_to_own_folder(emulator_data: &Path, serial: &str) -> Option<String> {
    let outcome = move_to_own_folder_inner(emulator_data, serial);
    let problem = match &outcome {
        Some((false, sentence)) => Some(sentence.clone()),
        _ => None,
    };
    if let Err(e) = crate::player_ps2::set_move_problem(emulator_data, problem) {
        tracing::warn!("textures: the move's outcome was not kept for the window: {e}");
    }
    outcome.map(|(_, sentence)| sentence)
}

/// [`move_to_own_folder`]: `(moved, sentence)`.
fn move_to_own_folder_inner(emulator_data: &Path, serial: &str) -> Option<(bool, String)> {
    if seeded("no-pack-move") {
        return None;
    }
    let launcher = launcher_serial_textures_dir(emulator_data, serial);
    let (from, from_previous, what) = if holds_anything(&launcher) {
        (launcher, false, "the launcher's folder")
    } else {
        match previous_serial_textures_dir(emulator_data, serial) {
            Some((prev, what)) => (prev, true, what),
            None => {
                // Nothing left to move from an earlier folder: forget it.
                let _ = crate::player_ps2::clear_previous(emulator_data);
                return None;
            }
        }
    };
    let to = crate::player_ps2::own_textures_root(emulator_data)?.join(serial);
    if crate::player_ps2::same_folder(&from, &to) {
        if from_previous {
            let _ = crate::player_ps2::clear_previous(emulator_data);
        }
        return None;
    }
    // A textures folder the player chose that is not their PenguinScreen2's own:
    // PenguinScreen2 opened on its own does not look there, moved or not.
    let chosen_elsewhere = crate::player_ps2::textures_chosen(emulator_data)
        && !crate::player_ps2::penguinscreen2_textures_root(emulator_data)
            .is_some_and(|t| to.parent().is_some_and(|p| crate::player_ps2::same_folder(p, &t)));
    let stays = if chosen_elsewhere {
        "Play in the launcher still shows the Deluxe textures from there."
    } else {
        "PenguinScreen2 opened on its own does not show the Deluxe textures until it moves; Play in the launcher still does."
    };
    // From the launcher's own copy the whole folder moves, into an empty place.
    // From a folder of the player's only the pack does: on its own and into
    // an empty place that is still the whole folder; else entry by entry.
    let entries = if from_previous { pack_entries(&from) } else { Vec::new() };
    let whole = !from_previous || (holds_only_the_pack(&from, &entries) && !holds_anything(&to));
    let mixes = if from_previous { would_mix(&to, &entries) } else { holds_anything(&to) };
    if mixes {
        let there = if chosen_elsewhere { "the textures folder you chose" } else { "the PenguinScreen2 folder" };
        return Some((false, format!(
            "The texture pack stays in {what} {}: {there} {} already holds textures for this game, \
             and the launcher does not mix the two. {stays}",
            from.display(),
            to.display()
        )));
    }
    if let Some(parent) = to.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return Some((false, format!("The texture pack stays in {what} {}: {} could not be made ({e}). {stays}", from.display(), parent.display())));
        }
    }
    let moved = if whole {
        // An empty folder of that name is in the way of the rename.
        if to.is_dir() {
            let _ = std::fs::remove_dir(&to);
        }
        let renamed = if forced_across() { Err(std::io::Error::from(std::io::ErrorKind::CrossesDevices)) } else { std::fs::rename(&from, &to) };
        match renamed {
            Ok(()) => Ok("moved"),
            Err(e) if crosses_devices(&e) && !seeded("no-cross-copy") => copy_across(&from, &to).map(|()| "copied to the other drive and moved"),
            Err(e) => Err(e.to_string()),
        }
    } else {
        move_entries(&from, &to, &entries)
    };
    match moved {
        Ok(how) => {
            if from_previous {
                let _ = crate::player_ps2::clear_previous(emulator_data);
            }
            // What was not the launcher's stays in the folder the pack left.
            let left = if !whole && holds_anything(&from) { " Everything else in that folder was left where it is." } else { "" };
            if chosen_elsewhere {
                return Some((true, format!(
                    "The texture pack {how} from {what} {} to the textures folder you chose, {}. PenguinScreen2 \
                     opened on its own does not look there; Play in the launcher does.{left}",
                    from.display(),
                    to.display()
                )));
            }
            Some((true, format!(
                "The texture pack {how} from {what} {} to your PenguinScreen2 folder {}, so PenguinScreen2 opened \
                 on its own finds it too.{left}",
                from.display(),
                to.display()
            )))
        }
        Err(why) => Some((false, format!(
            "The texture pack stays in {what} {}: it could not be moved to {} ({why}). {stays}",
            from.display(),
            to.display()
        ))),
    }
}

/// Whether a rename failed because the two folders are on different drives
/// (Linux EXDEV 18, Windows ERROR_NOT_SAME_DEVICE 17).
fn crosses_devices(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::CrossesDevices
        || (cfg!(unix) && e.raw_os_error() == Some(18))
        || (cfg!(windows) && e.raw_os_error() == Some(17))
}

#[cfg(test)]
thread_local! {
    static FORCE_ACROSS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SPACE_FOR_TEST: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static DROP_ONE_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the next copy on this test's thread leave one file out, as a copy
/// cut short would.
#[cfg(test)]
pub(crate) fn drop_one_file_for_test(drop: bool) {
    DROP_ONE_FOR_TEST.with(|c| c.set(drop));
}

fn drop_one_file() -> bool {
    #[cfg(test)]
    {
        DROP_ONE_FOR_TEST.with(|c| c.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// Makes every move on this test's thread take the across-drives path, and
/// stands in for the free space of the destination drive.
#[cfg(test)]
pub(crate) fn set_across_for_test(force: bool, space: Option<u64>) {
    FORCE_ACROSS.with(|c| c.set(force));
    SPACE_FOR_TEST.with(|c| c.set(space));
}

fn forced_across() -> bool {
    #[cfg(test)]
    {
        FORCE_ACROSS.with(|c| c.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn available_space(dir: &Path) -> std::io::Result<u64> {
    #[cfg(test)]
    if let Some(space) = SPACE_FOR_TEST.with(|c| c.get()) {
        return Ok(space);
    }
    fs4::available_space(dir)
}

/// Room kept free on the destination drive beyond the pack itself.
const COPY_HEADROOM: u64 = 256 << 20;

/// Every file under `dir` with its size, relative to `dir`, and every folder;
/// a link anywhere is refused (the launcher never copies through one).
fn tree_of(dir: &Path) -> std::result::Result<(Vec<(PathBuf, u64)>, Vec<PathBuf>), String> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let here = dir.join(&rel);
        let entries = std::fs::read_dir(&here).map_err(|e| format!("{} could not be read: {e}", here.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{} could not be read: {e}", here.display()))?;
            let kind = entry.file_type().map_err(|e| format!("{} could not be read: {e}", entry.path().display()))?;
            let child = rel.join(entry.file_name());
            if kind.is_symlink() {
                return Err(format!("{} is a link", entry.path().display()));
            } else if kind.is_dir() {
                dirs.push(child.clone());
                stack.push(child);
            } else {
                let len = entry.metadata().map_err(|e| format!("{} could not be read: {e}", entry.path().display()))?.len();
                files.push((child, len));
            }
        }
    }
    Ok((files, dirs))
}

/// Move a folder to another drive: check the room, copy into a temporary
/// folder beside the destination (`.<name>.launcher-copy`), check every file
/// arrived whole, rename it into place, then remove the source. The source is
/// untouched until the copy is in place; a copy that fails or is interrupted
/// is removed (a leftover from a killed run is removed first). A source that
/// cannot be removed afterwards is renamed `launcher-kept_<name>` beside
/// itself, so the launcher stops reading it.
fn copy_across(from: &Path, to: &Path) -> std::result::Result<(), String> {
    let parent = to.parent().ok_or_else(|| format!("{} has no parent folder", to.display()))?;
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = parent.join(format!(".{name}.launcher-copy"));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|e| format!("an earlier unfinished copy {} could not be removed: {e}", tmp.display()))?;
    }
    let (files, dirs) = tree_of(from)?;
    let bytes: u64 = files.iter().map(|(_, n)| n).sum();
    let free = available_space(parent).map_err(|e| format!("the free space of {} could not be read: {e}", parent.display()))?;
    if free < bytes + COPY_HEADROOM {
        return Err(format!(
            "that drive has {:.1} GB free and the pack needs {:.1} GB",
            free as f64 / 1e9,
            (bytes + COPY_HEADROOM) as f64 / 1e9
        ));
    }
    let copied = (|| -> std::result::Result<(), String> {
        std::fs::create_dir_all(&tmp).map_err(|e| format!("{} could not be made: {e}", tmp.display()))?;
        for d in &dirs {
            std::fs::create_dir_all(tmp.join(d)).map_err(|e| format!("{} could not be made: {e}", tmp.join(d).display()))?;
        }
        for (rel, _) in &files {
            if drop_one_file() && rel == &files[0].0 {
                continue;
            }
            std::fs::copy(from.join(rel), tmp.join(rel)).map_err(|e| format!("{} could not be copied: {e}", from.join(rel).display()))?;
        }
        // Every file whole, by size, before anything is put in place.
        for (rel, len) in files.iter().filter(|_| !seeded("no-copy-check")) {
            let got = std::fs::metadata(tmp.join(rel)).map(|m| m.len()).map_err(|_| format!("{} is missing from the copy", rel.display()))?;
            if got != *len {
                return Err(format!("{} arrived with {got} bytes of {len}", rel.display()));
            }
        }
        std::fs::rename(&tmp, to).map_err(|e| format!("the copy could not be put in place: {e}"))
    })();
    if let Err(why) = copied {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(why);
    }
    if let Err(e) = std::fs::remove_dir_all(from) {
        let kept = from.with_file_name(format!("launcher-kept_{}", from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        tracing::warn!("textures: the old copy {} could not be removed ({e}); renamed to {}", from.display(), kept.display());
        let _ = std::fs::rename(from, &kept);
    }
    Ok(())
}

/// What to apply.
#[derive(Debug, Clone)]
pub struct ModsRequest {
    /// The pack folder, `replacements/<base>--v<version>`.
    pub pack: PathBuf,
    /// The `MODS/` folder the mods are read from. Read only.
    pub mods_root: PathBuf,
    /// The JSGME mods turned on, by folder name. Empty turns every mod off.
    pub mods: Vec<String>,
}

/// One mod file to place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    /// Relative to the pack folder, forward slashes.
    pub relative: String,
    pub source: PathBuf,
    pub bytes: u64,
    pub from_mod: String,
}

/// One pack file a mod's texture hides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedHide {
    /// The pack file, relative to the pack folder.
    pub relative: String,
    /// Its disabled name ([`hidden_path`]).
    pub hidden: String,
    pub for_mod: String,
}

/// Everything an apply will do, worked out before any of it is done.
#[derive(Debug, Clone)]
pub struct ModsPlan {
    pub pack: PathBuf,
    pub mods: Vec<String>,
    /// Sorted by relative path.
    pub place: Vec<PlannedFile>,
    pub hide: Vec<PlannedHide>,
    /// Mod files already at their path with the same bytes, not placed by
    /// the launcher (a mod the player applied with JSGME): left alone and not
    /// recorded, so turning the mod off here never removes them.
    pub already_there: Vec<String>,
    /// Mod files that are not under the mod's `replacements/`.
    pub not_textures: Vec<(String, String)>,
    /// The record as it was found (empty when there was none).
    pub record: ModsRecord,
    /// One sentence each: what the plan noticed.
    pub notes: Vec<String>,
    /// The record could not be read: it is set aside when the apply writes.
    pub record_damaged: bool,
}

/// What the launcher recorded about one file it placed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// The size and modification time (nanoseconds since the epoch) the file
    /// had right after it was placed. `None` while it is only claimed: the
    /// record is written before the file, so an apply that dies half way
    /// still knows the path was the launcher's to place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_ns: Option<u128>,
    /// The mod file it was copied from, and that file's size and time then,
    /// so a changed mod file is placed again.
    pub source: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_modified_ns: Option<u128>,
    pub from_mod: String,
}

/// What the launcher recorded about one pack file it hid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    /// The disabled name it was given.
    pub hidden: String,
    pub for_mod: String,
}

/// The record's contents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModsRecord {
    pub schema: String,
    pub mods: Vec<String>,
    #[serde(default)]
    pub placed: BTreeMap<String, Placed>,
    #[serde(default)]
    pub hidden: BTreeMap<String, Hidden>,
}

impl ModsRecord {
    fn empty() -> Self {
        Self { schema: MODS_SCHEMA.to_string(), ..Default::default() }
    }
}

/// Read a pack folder's record. `None` when there is none; an error when
/// there is one the launcher cannot read, so it is never mistaken for none.
pub fn read_record(pack: &Path) -> Result<Option<ModsRecord>> {
    read_record_named(pack, record_file())
}

fn read_record_named(pack: &Path, name: &str) -> Result<Option<ModsRecord>> {
    let path = pack.join(name);
    let raw = match std::fs::read(&path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(&path, e)),
    };
    let record: ModsRecord = serde_json::from_slice(&raw)
        .map_err(|e| refused(format!("{} could not be read ({e}); no mod file in that folder is touched.", path.display())))?;
    if record.schema != MODS_SCHEMA {
        return Err(refused(format!("{} has the schema {:?}; no mod file in that folder is touched.", path.display(), record.schema)));
    }
    let bad = record
        .placed
        .keys()
        .chain(record.hidden.keys())
        .chain(record.hidden.values().map(|h| &h.hidden))
        .find(|k| !is_clean_key(k));
    if let Some(bad) = bad {
        return Err(refused(format!(
            "{} lists {bad:?}, which is not a path inside that folder; no mod file in that folder is touched.",
            path.display()
        )));
    }
    for (rel, h) in &record.hidden {
        if h.hidden != hidden_path(rel) {
            return Err(refused(format!(
                "{} says {rel:?} was hidden as {:?}, which is not its disabled name; no mod file in that folder is touched.",
                path.display(),
                h.hidden
            )));
        }
    }
    Ok(Some(record))
}

fn write_record(pack: &Path, record: &ModsRecord) -> Result<()> {
    let path = pack.join(record_file());
    let tmp = pack.join(MODS_RECORD_TMP);
    let copy = pack.join(MODS_RECORD_COPY);
    if record.placed.is_empty() && record.hidden.is_empty() {
        // Nothing of the launcher's is left in the folder: neither is its record.
        for leftover in [&tmp, &pack.join(MODS_RECORD_COPY_TMP), &copy] {
            let _ = std::fs::remove_file(leftover);
        }
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(&path, e)),
        };
    }
    let text = serde_json::to_vec_pretty(record).map_err(|e| refused(format!("the record could not be written: {e}")))?;
    let write = |tmp: &Path, to: &Path| -> Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(tmp).map_err(|e| io(tmp, e))?;
        f.write_all(&text).map_err(|e| io(tmp, e))?;
        f.sync_all().map_err(|e| io(tmp, e))?;
        std::fs::rename(tmp, to).map_err(|e| io(to, e))
    };
    write(&tmp, &path)?;
    write(&pack.join(MODS_RECORD_COPY_TMP), &copy)?;
    Ok(())
}

/// The files in a pack folder the launcher placed and that are still what it
/// placed (or the start of a copy it claimed), by relative path. A damaged
/// or missing record gives none.
///
/// A placed file counts only when its bytes are still its source's
/// (a placed copy edited at the same size, its time put back, passed the size-and-time check and a prune deleted it). A source that is gone or unreadable proves
/// nothing, so the copy is then the player's. A prune reads this before
/// anything moves: the sources are in the side folder it sets aside.
pub(crate) fn launcher_placed(pack: &Path) -> BTreeSet<String> {
    let Ok(Some(record)) = read_record(pack) else { return BTreeSet::new() };
    record
        .placed
        .iter()
        .filter(|(rel, p)| {
            let path = pack.join(rel);
            (still_placed(&path, p) && (seeded("placed-size-and-time-only") || same_bytes(&path, &p.source)))
                || (p.bytes.is_none() && is_partial_copy(&path, &p.source))
        })
        .map(|(rel, _)| rel.clone())
        .collect()
}

/// Whether a placed file is still exactly what the launcher put there: the
/// size and time it had when placed. A claim (no size yet) never proves it.
fn still_placed(path: &Path, placed: &Placed) -> bool {
    match (placed.bytes, placed.modified_ns, stamp(path)) {
        (Some(b), Some(t), Some((nb, nt))) => b == nb && t == nt,
        _ => false,
    }
}

/// Who holds a pack lock: `(holder, pid, started)`, `None` for a file that is not a
/// lock the launcher can read. `started` is the time the holder wrote (either program's).
fn lock_holder(lock: &Path) -> Option<(String, u32, Option<String>)> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(lock).ok()?).ok()?;
    let pid = u32::try_from(v.get("pid")?.as_u64()?).ok()?;
    let started = v.get("started").and_then(|s| s.as_str()).map(str::to_string);
    Some((v.get("holder").and_then(|h| h.as_str()).unwrap_or("another program").to_string(), pid, started))
}

/// Who holds a pack's lock and is still running (or a lock file the launcher
/// cannot read): `None` when there is no lock, or its process is gone (such a
/// lock is taken over).
pub(crate) fn live_lock_holder(pack: &Path) -> Option<String> {
    let replacements = pack.parent().map(Path::to_path_buf).unwrap_or_default();
    let lock = pack_lock_path(&replacements, &pack_base_of(pack));
    std::fs::symlink_metadata(&lock).ok()?;
    match lock_holder(&lock) {
        Some((_, pid, started)) if !holder_running(pid, started.as_deref()) => None,
        Some((h, pid, _)) => Some(format!("{h} (process {pid})")),
        None => Some("The texture downloader".into()),
    }
}

/// Refuse while someone else (the downloader installing or syncing, or
/// another launcher) holds the pack's lock and is still running.
fn refuse_while_locked(pack: &Path) -> Result<()> {
    let replacements = pack.parent().map(Path::to_path_buf).unwrap_or_default();
    let lock = pack_lock_path(&replacements, &pack_base_of(pack));
    if std::fs::symlink_metadata(&lock).is_err() || seeded("ignore-downloader-lock") {
        return Ok(());
    }
    match lock_holder(&lock) {
        Some((_, pid, started)) if !holder_running(pid, started.as_deref()) => Ok(()),
        holder => Err(refused(format!(
            "{} holds the texture pack's lock ({}), so the launcher changes no mod file now. Start the game again when it has finished; nothing was changed.",
            holder.map(|(h, pid, _)| format!("{h} (process {pid})")).unwrap_or_else(|| "The texture downloader".into()),
            lock.display()
        ))),
    }
}

/// Work out an apply. Reads only, and refuses before anything changes.
pub fn plan_mods(req: &ModsRequest) -> Result<ModsPlan> {
    if !is_real_dir(&req.pack) {
        return Err(refused(format!(
            "No texture pack folder at {} (or it is a link). Install the pack with the texture downloader, then try again.",
            req.pack.display()
        )));
    }
    refuse_while_locked(&req.pack)?;
    let mut notes = Vec::new();
    let (mut record, record_damaged) = match read_record(&req.pack) {
        Ok(Some(r)) => (r, false),
        Ok(None) => (ModsRecord::empty(), false),
        Err(Error::PlainIo(e)) if e.kind() == std::io::ErrorKind::InvalidInput => {
            match read_record_named(&req.pack, MODS_RECORD_COPY) {
                Ok(Some(copy)) => {
                    notes.push(format!("{e} It is set aside, and its copy {MODS_RECORD_COPY} is used."));
                    (copy, true)
                }
                _ => {
                    notes.push(format!(
                        "{e} It is set aside and rebuilt from the mod files there that are exact copies, and from the hidden \
                         pack files a mod in the mods folder replaces."
                    ));
                    let mut rebuilt = ModsRecord::empty();
                    rebuilt.hidden = recover_hides(&req.pack, &req.mods_root);
                    (rebuilt, true)
                }
            }
        }
        Err(e) => return Err(e),
    };

    let mut mods: Vec<DeluxeMod> = Vec::new();
    let mut seen = BTreeSet::new();
    for name in &req.mods {
        if !seen.insert(name.clone()) {
            continue;
        }
        // A mod turned on that this version's mods folder does not have is
        // skipped and said, never a reason not to start the game.
        let plain = !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\']);
        if plain && std::fs::symlink_metadata(req.mods_root.join(name)).is_err() {
            notes.push(format!(
                "The JSGME mod {name:?} is turned on, but this version's mods folder ({}) does not have it, so it is skipped.",
                req.mods_root.display()
            ));
            continue;
        }
        mods.push(read_deluxe_mod(&req.mods_root, name)?);
    }

    // Two mods writing one texture (one path, or one emulator key) are
    // refused by name: which one shows would otherwise depend on order. A
    // mod file the downloader's sync would remove or replace is refused too.
    let mut by_path: BTreeMap<&str, &str> = BTreeMap::new();
    let mut by_key: BTreeMap<String, &str> = BTreeMap::new();
    for m in &mods {
        for f in &m.files {
            if !downloader_skips(&f.relative) && !seeded("allow-outside") {
                return Err(refused(format!(
                    "The JSGME mod {:?} places {} outside a user-customs folder, where the texture downloader's next \
                     sync would remove or replace it. The launcher applies mods whose files are under user-customs/, \
                     as the Madden Deluxe team's mods are.",
                    m.name, f.relative
                )));
            }
            if !is_clean_key(&f.relative) {
                return Err(refused(format!("The JSGME mod {:?} holds {:?}, a name the launcher cannot record.", m.name, f.relative)));
            }
            let key = texture_key(&f.relative);
            for (other, what) in [(by_path.get(f.relative.as_str()).copied(), "path"), (by_key.get(&key).copied(), "texture")] {
                if let Some(other) = other {
                    if other != m.name {
                        return Err(refused(format!(
                            "The JSGME mods {other:?} and {:?} both replace the {what} {}. Turn one of them off.",
                            m.name, f.relative
                        )));
                    }
                }
            }
            by_path.insert(&f.relative, &m.name);
            by_key.insert(key, &m.name);
        }
    }

    // Every folder on the way to a path the apply writes, removes or renames
    // must be a real folder: a link there would reach outside the pack.
    let all_paths = mods
        .iter()
        .flat_map(|m| m.files.iter().map(|f| f.relative.clone()))
        .chain(record.placed.keys().cloned())
        .chain(record.hidden.keys().cloned());
    for relative in all_paths {
        if let Err(at) = path_inside(&req.pack, &relative) {
            return Err(refused(format!(
                "{} is a link (or a file where a folder goes), so no mod is applied: the launcher never writes through a \
                 link. Replace it with a real folder, then try again.",
                at.display()
            )));
        }
    }

    let mut place = Vec::new();
    let mut already_there = Vec::new();
    let mut adopted = BTreeMap::new();
    for m in &mods {
        for f in &m.files {
            let dest = req.pack.join(&f.relative);
            let ours = record.placed.get(&f.relative);
            let exists = std::fs::symlink_metadata(&dest).is_ok();
            if exists && ours.is_none() {
                if same_bytes(&dest, &f.path) {
                    if record_damaged {
                        if let Some((b, t)) = stamp(&dest) {
                            let s = stamp(&f.path);
                            adopted.insert(
                                f.relative.clone(),
                                Placed {
                                    bytes: Some(b),
                                    modified_ns: Some(t),
                                    source: f.path.clone(),
                                    source_bytes: s.map(|x| x.0),
                                    source_modified_ns: s.map(|x| x.1),
                                    from_mod: m.name.clone(),
                                },
                            );
                        }
                    } else {
                        already_there.push(f.relative.clone());
                        continue;
                    }
                } else if !seeded("overwrite-player") {
                    return Err(refused(format!(
                        "{} is already there with other bytes, and the launcher did not place it, so the mod {:?} is not \
                         applied (the file is never overwritten). Move it out of the pack folder, then try again; nothing \
                         was changed.",
                        dest.display(),
                        m.name
                    )));
                }
            }
            place.push(PlannedFile { relative: f.relative.clone(), source: f.path.clone(), bytes: f.bytes, from_mod: m.name.clone() });
        }
    }
    place.sort_by(|a, b| a.relative.cmp(&b.relative));
    let planned: BTreeSet<&str> = place.iter().map(|p| p.relative.as_str()).chain(already_there.iter().map(String::as_str)).collect();

    // Pack files of a key a mod replaces are hidden; a file of that key the
    // launcher may not rename (the player's own, under user-customs) refuses.
    let mut hide = Vec::new();
    for (relative, _) in real_files(&req.pack) {
        if seeded("no-hide") {
            break;
        }
        if planned.contains(relative.as_str()) || record.placed.contains_key(&relative) || adopted.contains_key(&relative) {
            continue;
        }
        let name = file_name(&relative);
        if name.starts_with('-') || name.starts_with('.') {
            continue; // already disabled, or not a texture
        }
        let Some(for_mod) = by_key.get(&texture_key(&relative)) else { continue };
        if downloader_skips(&relative) {
            return Err(refused(format!(
                "{} in the pack folder is the same texture as one the mod {for_mod:?} places, and it is not the pack's \
                 (it is under user-customs/), so the launcher does not rename it. Move it out or turn the mod off; nothing \
                 was changed.",
                req.pack.join(&relative).display()
            )));
        }
        let hidden = hidden_path(&relative);
        if std::fs::symlink_metadata(req.pack.join(&hidden)).is_ok()
            && !record.hidden.contains_key(&relative)
            && !same_bytes(&req.pack.join(&relative), &req.pack.join(&hidden))
        {
            // Two different files: which one is the pack's now is not known.
            return Err(refused(format!(
                "Both {relative} and its disabled copy {hidden} are in {}, so the launcher cannot hide the pack's file for \
                 the mod {for_mod:?}. Remove one of them; nothing was changed.",
                req.pack.display()
            )));
        }
        hide.push(PlannedHide { relative, hidden, for_mod: for_mod.to_string() });
    }
    // Hides the record holds whose mod is still on stay (their file is already renamed).
    for (relative, h) in &record.hidden {
        if seen.contains(&h.for_mod) && by_key.contains_key(&texture_key(relative)) && !hide.iter().any(|x| &x.relative == relative) {
            hide.push(PlannedHide { relative: relative.clone(), hidden: h.hidden.clone(), for_mod: h.for_mod.clone() });
        }
    }
    hide.sort_by(|a, b| a.relative.cmp(&b.relative));

    let mut not_textures = Vec::new();
    for m in &mods {
        for n in &m.not_textures {
            not_textures.push((m.name.clone(), n.clone()));
        }
    }
    record.placed.extend(adopted);
    Ok(ModsPlan {
        pack: req.pack.clone(),
        mods: mods.iter().map(|m| m.name.clone()).collect(),
        place,
        hide,
        already_there,
        not_textures,
        record,
        notes,
        record_damaged,
    })
}

/// What an apply did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModsReport {
    pub pack: PathBuf,
    pub placed: u64,
    /// Mod files already in place and unchanged.
    pub kept: u64,
    /// Mod files placed before that no turned-on mod has now, removed.
    pub removed: u64,
    pub hidden: u64,
    pub unhidden: u64,
    /// Files left as they are: a placed file the player changed, or a hidden
    /// file whose name the pack took again.
    pub left_alone: Vec<PathBuf>,
    /// One sentence each.
    pub notes: Vec<String>,
}

impl ModsReport {
    /// One paragraph a player can read.
    pub fn explain(&self) -> String {
        let mut s = format!(
            "Texture mods in {}: {} file(s) placed, {} unchanged, {} removed; {} pack file(s) hidden, {} given their name back.",
            self.pack.display(),
            self.placed,
            self.kept,
            self.removed,
            self.hidden,
            self.unhidden
        );
        if !self.left_alone.is_empty() {
            s.push_str(&format!(" {} file(s) the launcher did not place were left as they are.", self.left_alone.len()));
        }
        for n in &self.notes {
            s.push(' ');
            s.push_str(n);
        }
        s
    }
}

/// The launcher's lock in the pack folder's parent, removed when dropped.
pub(crate) struct LauncherLock(PathBuf);

impl Drop for LauncherLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether the process named in a lock still runs and wrote it (Linux and Windows ask the
/// system; Windows also refuses a reused number by the lock's time; elsewhere it counts as
/// running, so the lock stays).
fn holder_running(pid: u32, started: Option<&str>) -> bool {
    crate::platform::lock_holder_running(pid, started)
}

pub(crate) fn take_pack_lock(pack: &Path) -> Result<LauncherLock> {
    use std::io::Write;
    let replacements = pack.parent().map(Path::to_path_buf).unwrap_or_default();
    let path = pack_lock_path(&replacements, &pack_base_of(pack));
    for _ in 0..2 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                let body = serde_json::json!({"holder": LOCK_HOLDER, "pid": std::process::id(), "started": crate::utc_now_iso()});
                f.write_all(body.to_string().as_bytes()).map_err(|e| io(&path, e))?;
                return Ok(LauncherLock(path));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match lock_holder(&path) {
                // A lock whose process is gone may be taken over.
                Some((_, pid, started)) if !holder_running(pid, started.as_deref()) => std::fs::remove_file(&path).map_err(|e| io(&path, e))?,
                holder => {
                    return Err(refused(format!(
                        "{} holds the texture pack's lock ({}), so the launcher changes no mod file now; nothing was changed.",
                        holder.map(|(h, pid, _)| format!("{h} (process {pid})")).unwrap_or_else(|| "Another program".into()),
                        path.display()
                    )))
                }
            },
            Err(e) => return Err(io(&path, e)),
        }
    }
    Err(refused(format!("{} could not be taken.", path.display())))
}

/// Bring the pack folder to the plan, placing, removing and renaming only
/// what the launcher records. `_lock` is proof this process holds the
/// single-instance lock (so no game is running).
pub fn apply_mods(_lock: &Supervisor, plan: &ModsPlan) -> Result<ModsReport> {
    apply_mods_unlocked(plan)
}

pub(crate) fn apply_mods_unlocked(plan: &ModsPlan) -> Result<ModsReport> {
    // The downloader may have started between the plan and now: the lock
    // is taken, or nothing is changed.
    let _held = take_pack_lock(&plan.pack)?;
    let mut report = ModsReport { pack: plan.pack.clone(), notes: plan.notes.clone(), ..Default::default() };
    let mut record = plan.record.clone();
    record.schema = MODS_SCHEMA.to_string();
    if plan.record_damaged {
        // A damaged record: kept beside, under a name the launcher never reads.
        let _ = std::fs::rename(plan.pack.join(MODS_RECORD), plan.pack.join(format!("{MODS_RECORD}.damaged")));
    }
    record.mods = plan.mods.clone();

    // Claim every new path and hide before changing anything.
    for f in &plan.place {
        if !record.placed.contains_key(&f.relative) && std::fs::symlink_metadata(plan.pack.join(&f.relative)).is_err() {
            record.placed.insert(
                f.relative.clone(),
                Placed { bytes: None, modified_ns: None, source: f.source.clone(), source_bytes: None, source_modified_ns: None, from_mod: f.from_mod.clone() },
            );
        }
    }
    for h in &plan.hide {
        record.hidden.entry(h.relative.clone()).or_insert_with(|| Hidden { hidden: h.hidden.clone(), for_mod: h.for_mod.clone() });
    }
    write_record(&plan.pack, &record)?;

    let result = apply_steps(plan, &mut record, &mut report);
    // Whatever happened, the record says what the folder now holds.
    write_record(&plan.pack, &record)?;
    result.map(|()| report)
}

fn apply_steps(plan: &ModsPlan, record: &mut ModsRecord, report: &mut ModsReport) -> Result<()> {
    // 1. Mod files.
    for f in &plan.place {
        let dest = plan.pack.join(&f.relative);
        let source_stamp = stamp(&f.source);
        if std::fs::symlink_metadata(&dest).is_ok() {
            let Some(p) = record.placed.get(&f.relative).cloned() else {
                report.left_alone.push(dest);
                continue;
            };
            if p.bytes.is_none() {
                // Only claimed: an apply stopped after (or while) copying it.
                if same_bytes(&dest, &f.source) {
                    // The whole copy is there: adopted as placed.
                    if let Some((bytes, modified)) = stamp(&dest) {
                        record.placed.insert(
                            f.relative.clone(),
                            Placed {
                                bytes: Some(bytes),
                                modified_ns: Some(modified),
                                source: f.source.clone(),
                                source_bytes: source_stamp.map(|s| s.0),
                                source_modified_ns: source_stamp.map(|s| s.1),
                                from_mod: f.from_mod.clone(),
                            },
                        );
                        report.kept += 1;
                        continue;
                    }
                } else if is_partial_copy(&dest, &f.source) {
                    // Part of a copy: removed, and placed again below.
                    std::fs::remove_file(&dest).map_err(|e| io(&dest, e))?;
                } else {
                    report.left_alone.push(dest);
                    record.placed.remove(&f.relative);
                    continue;
                }
            } else if !still_placed(&dest, &p) {
                report.left_alone.push(dest);
                record.placed.remove(&f.relative);
                continue;
            } else if p.source == f.source && source_stamp.map(|(b, t)| (Some(b), Some(t))) == Some((p.source_bytes, p.source_modified_ns)) {
                report.kept += 1;
                continue;
            } else {
                std::fs::remove_file(&dest).map_err(|e| io(&dest, e))?;
            }
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        std::fs::copy(&f.source, &dest).map_err(|e| io(&dest, e))?;
        let (bytes, modified) = stamp(&dest).ok_or_else(|| refused(format!("{} was not placed", dest.display())))?;
        record.placed.insert(
            f.relative.clone(),
            Placed {
                bytes: Some(bytes),
                modified_ns: Some(modified),
                source: f.source.clone(),
                source_bytes: source_stamp.map(|s| s.0),
                source_modified_ns: source_stamp.map(|s| s.1),
                from_mod: f.from_mod.clone(),
            },
        );
        report.placed += 1;
    }

    // 2. Pack files a mod's texture replaces.
    for h in &plan.hide {
        let (from, to) = (plan.pack.join(&h.relative), plan.pack.join(&h.hidden));
        let from_there = std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_file());
        let to_there = std::fs::symlink_metadata(&to).is_ok();
        if from_there && !to_there {
            std::fs::rename(&from, &to).map_err(|e| io(&from, e))?;
            report.hidden += 1;
        } else if from_there && to_there && same_bytes(&from, &to) {
            // The pack put the same file back under its own name (a
            // re-install): the visible copy goes, the hidden one stays.
            std::fs::remove_file(&from).map_err(|e| io(&from, e))?;
            report.hidden += 1;
            report.notes.push(format!("{} was in the pack again beside its hidden copy (the same bytes); the hidden copy is kept.", h.relative));
        } else if from_there && to_there {
            // The pack has another file under its own name again: the hide no
            // longer holds, and neither file is the launcher's.
            report.left_alone.push(from);
            record.hidden.remove(&h.relative);
            report.notes.push(format!("{} is in the pack again beside its hidden copy; both are left as they are.", h.relative));
        } else if !to_there {
            record.hidden.remove(&h.relative);
        }
    }

    // 3. What the record holds that no turned-on mod wants now.
    let wanted: BTreeSet<&str> = plan.place.iter().map(|f| f.relative.as_str()).collect();
    let stale: Vec<String> = record.placed.keys().filter(|k| !wanted.contains(k.as_str())).cloned().collect();
    for relative in stale {
        let p = record.placed.remove(&relative).expect("listed");
        let path = plan.pack.join(&relative);
        let claimed_copy = p.bytes.is_none() && is_partial_copy(&path, &p.source);
        if still_placed(&path, &p) || claimed_copy || seeded("remove-changed") {
            remove_placed(&plan.pack, &path)?;
            report.removed += 1;
        } else if std::fs::symlink_metadata(&path).is_ok() {
            report.left_alone.push(path);
        }
    }
    let keep_hidden: BTreeSet<&str> = plan.hide.iter().map(|h| h.relative.as_str()).collect();
    let stale: Vec<String> = record.hidden.keys().filter(|k| !keep_hidden.contains(k.as_str())).cloned().collect();
    for relative in stale {
        let h = record.hidden.remove(&relative).expect("listed");
        let (name, hidden) = (plan.pack.join(&relative), plan.pack.join(&h.hidden));
        let hidden_there = std::fs::symlink_metadata(&hidden).is_ok_and(|m| m.is_file());
        let name_there = std::fs::symlink_metadata(&name).is_ok();
        if hidden_there && !name_there && !seeded("no-unhide") {
            std::fs::rename(&hidden, &name).map_err(|e| io(&hidden, e))?;
            report.unhidden += 1;
        } else if hidden_there {
            report.left_alone.push(hidden);
        } else {
            report.notes.push(format!("The pack no longer has {relative}, which the launcher had hidden; nothing to give back."));
        }
    }
    Ok(())
}

/// The texture mods for a launch, planned and applied, never stopping it:
/// anything that keeps a mod from being applied is one sentence, and the
/// game then starts with the pack folder as it is. `_lock` is proof this
/// process holds the single-instance lock.
pub fn apply_for_launch(_lock: &Supervisor, req: &ModsRequest) -> (Option<ModsReport>, Vec<String>) {
    apply_for_launch_unlocked(req)
}

pub(crate) fn apply_for_launch_unlocked(req: &ModsRequest) -> (Option<ModsReport>, Vec<String>) {
    match plan_mods(req).and_then(|plan| apply_mods_unlocked(&plan)) {
        Ok(report) => (Some(report), Vec::new()),
        Err(e) => (None, vec![format!("The texture mods were not applied this time, and the game starts with its texture pack as it is: {e}")]),
    }
}

/// The hides a damaged record (with no readable copy) held, found again in
/// the folder: each pack file under its disabled name (`-<name>`, not under
/// user-customs) whose own name is free and whose texture a mod in the mods
/// folder replaces. The apply then gives back every one no turned-on mod
/// wants, so none stays hidden for good.
fn recover_hides(pack: &Path, mods_root: &Path) -> BTreeMap<String, Hidden> {
    let mut by_key: BTreeMap<String, String> = BTreeMap::new();
    for name in crate::jsgme::deluxe_mod_names(mods_root).unwrap_or_default() {
        if let Ok(m) = read_deluxe_mod(mods_root, &name) {
            for f in &m.files {
                by_key.entry(texture_key(&f.relative)).or_insert_with(|| m.name.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    for (relative, _) in real_files(pack) {
        let name = file_name(&relative);
        let Some(plain_name) = name.strip_prefix('-') else { continue };
        if plain_name.is_empty() || downloader_skips(&relative) {
            continue;
        }
        let plain = match relative.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{plain_name}"),
            None => plain_name.to_string(),
        };
        if std::fs::symlink_metadata(pack.join(&plain)).is_ok() || !is_clean_key(&plain) {
            continue;
        }
        if let Some(m) = by_key.get(&texture_key(&plain)) {
            out.insert(plain, Hidden { hidden: relative.clone(), for_mod: m.clone() });
        }
    }
    out
}

/// Whether `part` holds the first bytes of `source` (all of them, or fewer):
/// what a copy from `source` that stopped half way leaves.
fn is_partial_copy(part: &Path, source: &Path) -> bool {
    use std::io::Read;
    let (Some((n, _)), Some((m, _))) = (stamp(part), stamp(source)) else { return false };
    if n > m {
        return false;
    }
    let (Ok(fa), Ok(fb)) = (std::fs::File::open(part), std::fs::File::open(source)) else { return false };
    let (mut ra, mut rb) = (std::io::BufReader::new(fa), std::io::BufReader::new(fb).take(n));
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let Ok(k) = ra.read(&mut ba) else { return false };
        if k == 0 {
            return true;
        }
        if rb.read_exact(&mut bb[..k]).is_err() || ba[..k] != bb[..k] {
            return false;
        }
    }
}

/// The mods a session applies, from the launcher's settings: `None` when the
/// version's pack folder is not installed (the session then starts without
/// textures and says so).
pub fn session_request(
    settings: &crate::settings::Settings,
    emulator_data: &Path,
    serial: &str,
    version: &str,
) -> Result<Option<ModsRequest>> {
    let replacements = replacements_dir(emulator_data, serial);
    let base = pack_base_for(settings, version);
    let Some(pack) = find_pack_folder(&replacements, &base)? else { return Ok(None) };
    Ok(Some(ModsRequest { pack, mods_root: mods_root(settings, emulator_data, serial, &base), mods: settings.texture_mods.clone() }))
}

/// The texture pack folder PenguinScreen2 is to load for the image it
/// starts, chosen by the image's SHA-256: the kept version recorded with
/// that hash, that version's pack base ([`pack_base_for`]), and the one
/// folder of that base. Several Deluxe versions share one executable CRC
/// (0.6 and 0.6.1 are both `3293EB6A`), so the CRC, and the conversion file
/// it selects, cannot tell them apart; the hash can. `None` when the hash is
/// not a recorded version or its pack is not installed.
pub fn launch_pack_for_image(
    known: &[crate::game_profile::KnownVersion],
    settings: &crate::settings::Settings,
    emulator_data: &Path,
    serial: &str,
    sha256: &str,
) -> Result<Option<String>> {
    let mut entry = known.iter().find(|k| k.sha256.eq_ignore_ascii_case(sha256));
    if seeded("pack-by-crc") {
        entry = entry.and_then(|e| known.iter().find(|k| k.crc.is_some() && k.crc == e.crc));
    }
    let Some(version) = entry.and_then(|k| k.version.clone()) else {
        return Ok(None);
    };
    let base = pack_base_for(settings, &version);
    Ok(find_pack_folder(&replacements_dir(emulator_data, serial), &base)?.map(|p| name_of(&p)))
}

/// The option PenguinScreen2 is to take for the exact pack folder at launch,
/// winning over the conversion file's `textures.pack`. Passed only to a
/// PenguinScreen2 numbered 1.0 or later ([`accepts_texture_pack_option`]);
/// it is in PenguinScreen2's development code and not yet in a public release.
pub const TEXTURE_PACK_OPTION: &str = "-texturepack";

/// Whether the PenguinScreen2 build at `runtime` accepts
/// [`TEXTURE_PACK_OPTION`]. An older build stops with "Unknown parameter" and
/// the game does not start, so the option is passed only when this says yes:
/// a release or release candidate numbered 1.0 or later, read from the
/// build's own metainfo (`1.0rc3` counts). A dev build, an
/// older one, or one whose version cannot be read gets no option.
pub fn accepts_texture_pack_option(runtime: &Path) -> bool {
    crate::ps2_version::runtime_version(runtime).is_1_0_or_later()
}

/// The arguments that tell PenguinScreen2 which pack folder to load at
/// launch: [`TEXTURE_PACK_OPTION`] and the folder, only when the build
/// accepts it ([`accepts_texture_pack_option`]); otherwise nothing, and the
/// conversion file's `textures.pack` decides.
pub fn launch_pack_args(pack_folder: Option<&str>) -> Vec<String> {
    launch_pack_args_for(pack_folder, false)
}

/// [`launch_pack_args`] when whether the build accepts the option is known.
pub fn launch_pack_args_for(pack_folder: Option<&str>, accepted: bool) -> Vec<String> {
    match pack_folder {
        Some(folder) if accepted => vec![TEXTURE_PACK_OPTION.to_string(), folder.to_string()],
        _ => Vec::new(),
    }
}

/// The value the launcher's conversion file gives `textures.pack` for a
/// version: the pack's base name, so the folder's `--v` part can follow pack
/// updates. TODO(PenguinScreen2 base-name match): PenguinScreen2 today
/// loads `textures.pack` only when it is a whole folder name
/// (`<base>--v<version>`) and ignores a base name; the base-name match is
/// planned in PenguinScreen2. Until it is, a written file's pack line is ignored and
/// the pack folder found by PenguinScreen2's own scan decides; no change here.
pub fn conversion_pack_value(base: &str) -> String {
    base.to_string()
}

/// The JSGME `MODS/` folder: the one the texture downloader keeps beside the
/// pack in use ([`default_mods_dir`]), so the mods offered and applied are
/// always that pack's own. Only a folder named outright on the command line
/// (`texture_mods_dir`) replaces it. An earlier setting (1.0.0's "Texture pack
/// folder") read the mods from another install's folder: the Mods page then
/// listed, and Play applied, mods that did not belong to the pack in use.
pub fn mods_root(settings: &crate::settings::Settings, emulator_data: &Path, serial: &str, base: &str) -> PathBuf {
    match &settings.texture_mods_dir {
        Some(dir) => dir.clone(),
        None => default_mods_dir(emulator_data, serial, base),
    }
}

/// Retire the composed pack folders an earlier launcher build made beside
/// the downloader's (each a folder of links to an installed pack, marked by
/// [`PLACED_MARKER`]): PenguinScreen2 loads no pack while a second folder
/// of that name is there. What that build placed (a link to a file outside
/// `replacements`, or a file of the size and time it recorded) is removed;
/// a folder that still holds anything else is renamed
/// `launcher-kept_<name>`, a name the emulator does not load, so those files
/// are kept. One sentence per folder.
pub fn retire_composed_folders(replacements: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    struct OldPlaced {
        #[serde(default)]
        bytes: Option<u64>,
        #[serde(default)]
        modified_ns: Option<u128>,
        source: PathBuf,
    }
    #[derive(Deserialize)]
    struct OldRecord {
        schema: String,
        placed: BTreeMap<String, OldPlaced>,
    }
    let mut notes = Vec::new();
    let Ok(entries) = std::fs::read_dir(replacements) else { return notes };
    for entry in entries.flatten() {
        let folder = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) || !is_pack_folder_name(&name_of(&folder)) {
            continue;
        }
        let Ok(raw) = std::fs::read(folder.join(PLACED_MARKER)) else { continue };
        let Ok(old) = serde_json::from_slice::<OldRecord>(&raw) else {
            notes.push(format!("{} has an earlier launcher's record the launcher cannot read; it is left as it is.", folder.display()));
            continue;
        };
        if old.schema != "mdl.ps2.composed-pack.v1" {
            continue;
        }
        for (relative, p) in &old.placed {
            if !is_clean_key(relative) {
                continue;
            }
            let Ok(path) = path_inside(&folder, relative) else { continue };
            let linked = same_file(&path, &p.source) && !lies_inside(&p.source, replacements);
            let stamped = matches!((p.bytes, p.modified_ns, stamp(&path)), (Some(b), Some(t), Some((nb, nt))) if b == nb && t == nt);
            if linked || stamped {
                let _ = remove_placed(&folder, &path);
            }
        }
        for own in [RECORD_TMP, PLACED_MARKER] {
            let _ = std::fs::remove_file(folder.join(own));
        }
        remove_empty_dirs(&folder);
        if !folder.exists() {
            notes.push(format!("The pack folder an earlier launcher build composed, {}, was removed.", name_of(&folder)));
            continue;
        }
        let aside = kept_aside_path(replacements, &name_of(&folder));
        if std::fs::rename(&folder, &aside).is_ok() {
            notes.push(format!(
                "The pack folder an earlier launcher build composed, {}, held files it did not place, so it was renamed {} \
                 (a folder PenguinScreen2 does not load) and they are kept there.",
                name_of(&folder),
                name_of(&aside)
            ));
        }
    }
    notes
}


/// The emulator's rule for a pack folder name:
/// `^[a-z0-9]+(?:-[a-z0-9]+)*--v[0-9][0-9a-z.\-]*$`.
pub fn is_pack_folder_name(name: &str) -> bool {
    let Some((pack, version)) = name.split_once("--v") else { return false };
    let pack_ok = !pack.is_empty()
        && pack
            .split('-')
            .all(|run| !run.is_empty() && run.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
    let version_ok = version.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && version
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    pack_ok && version_ok
}

/// `<pack>--v<version>`, refused unless the emulator will load it.
pub fn pack_folder_name(pack: &str, version: &str) -> Result<String> {
    let name = format!("{pack}--v{version}");
    if !is_pack_folder_name(&name) {
        return Err(refused(format!(
            "{name:?} is not a folder name PenguinScreen2 loads a texture pack from. The pack name \
             is lowercase letters, digits and single hyphens, and the version starts with a digit \
             and holds only lowercase letters, digits, dots and hyphens."
        )));
    }
    Ok(name)
}

/// `<serial textures folder>/replacements` ([`serial_textures_dir`]): where
/// the pack folders are. `emulator_data` is the launcher's emulator data root
/// (`<-datapath>/PenguinScreen2`).
pub fn replacements_dir(emulator_data: &Path, serial: &str) -> PathBuf {
    serial_textures_dir(emulator_data, serial).join("replacements")
}


fn file_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}

/// The key PenguinScreen2 files a replacement texture under, from its file
/// name: the hashes and region of the name as numbers, with bit 14 of the
/// last field cleared (the old TCC bit, which the emulator strips) and the
/// extension ignored (`.png` and `.dds` are both loaded). The emulator keeps
/// the FIRST file it finds for a key, so two files of one key are one texture.
/// A name the emulator does not parse is keyed by its lowercase name.
pub fn texture_key(relative: &str) -> String {
    let name = file_name(relative).to_ascii_lowercase();
    let Some((stem, _)) = name.rsplit_once('.').filter(|(s, e)| !s.is_empty() && matches!(*e, "png" | "dds")) else {
        return name;
    };
    let (base, mip) = match stem.rsplit_once("-mip") {
        Some((b, m)) if !m.is_empty() && m.bytes().all(|c| c.is_ascii_digit()) => (b, Some(m)),
        _ => (stem, None),
    };
    match texture_name_key(base) {
        Some(k) => match mip {
            Some(m) => format!("{k}-mip{m}"),
            None => k,
        },
        None => stem.to_string(),
    }
}

/// `<tex0>[-<clut>][-r<w>x<h> | -r<region>]-<bits>`, every part hex but the
/// new region's decimal width and height.
fn texture_name_key(base: &str) -> Option<String> {
    let parts: Vec<&str> = base.split('-').collect();
    let (last, rest) = parts.split_last()?;
    if rest.is_empty() || rest.len() > 3 {
        return None;
    }
    let bits = u32::from_str_radix(last, 16).ok()? & !(1 << 14);
    let mut out = Vec::with_capacity(parts.len());
    for (i, part) in rest.iter().enumerate() {
        let region = part.strip_prefix('r').filter(|_| i > 0);
        out.push(match region {
            Some(r) => match r.split_once('x') {
                Some((w, h)) => format!("r{}x{}", w.parse::<u32>().ok()?, h.parse::<u32>().ok()?),
                None => format!("r{:x}", u64::from_str_radix(r, 16).ok()?),
            },
            None => format!("{:x}", u64::from_str_radix(part, 16).ok()?),
        });
    }
    out.push(format!("{bits:08x}"));
    Some(out.join("-"))
}


fn stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let ns = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), ns))
}


/// Whether a record key is a clean relative path inside the pack folder: not
/// empty, not absolute, no empty, `.` or `..` part, no backslash or drive, and
/// not the record's own file names.
pub fn is_clean_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('/')
        && !key.contains('\\')
        && !key.contains('\0')
        && !Path::new(key).is_absolute()
        && key.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        && key != PLACED_MARKER
        && key != RECORD_TMP
        && key != MODS_RECORD
        && key != MODS_RECORD_TMP
        && key != MODS_RECORD_COPY
        && key != MODS_RECORD_COPY_TMP
}


/// Whether two paths are one file on disk (a link of each other).
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Whether `path` lies inside `folder` (both resolved), so a link of it
/// proves nothing about what the launcher placed.
fn lies_inside(path: &Path, folder: &Path) -> bool {
    match (std::fs::canonicalize(path), std::fs::canonicalize(folder)) {
        (Ok(p), Ok(f)) => p.starts_with(f),
        // Unresolvable: never trusted as a source.
        _ => true,
    }
}


/// Remove a file the launcher placed, then each folder it emptied, up to and
/// never including `stop`.
fn remove_placed(stop: &Path, path: &Path) -> Result<u64> {
    std::fs::remove_file(path).map_err(|e| io(path, e))?;
    let mut removed_dirs = 0;
    let mut dir = path.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if d == stop || !d.starts_with(stop) {
            break;
        }
        if std::fs::remove_dir(&d).is_err() {
            break; // not empty: something the launcher did not place is in it
        }
        removed_dirs += 1;
        dir = d.parent().map(Path::to_path_buf);
    }
    Ok(removed_dirs)
}

/// `folder/relative` when every folder on the way there is a real folder, or
/// does not exist yet. `Err` names the first part that is a link (or a file
/// where a folder goes): nothing is ever read, written or removed through it.
fn path_inside(folder: &Path, relative: &str) -> std::result::Result<PathBuf, PathBuf> {
    let mut path = folder.to_path_buf();
    let parts: Vec<&str> = relative.split('/').collect();
    let mut checking = true;
    for (i, part) in parts.iter().enumerate() {
        path.push(part);
        if !checking || i + 1 == parts.len() {
            continue;
        }
        match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(path),
            Err(_) => checking = false,
        }
    }
    Ok(path)
}


/// Whether `path` is a real folder (not a link to one).
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}


/// Every regular file under `root`, by relative path. Links are never
/// followed or listed, and names that are not text are skipped.
pub(crate) fn real_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push((entry.path(), relative)),
                Ok(t) if t.is_file() => out.push((relative, entry.path())),
                _ => {}
            }
        }
    }
    out.sort();
    out
}


/// Whether two regular files hold the same bytes.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    match (stamp(a), stamp(b)) {
        (Some((x, _)), Some((y, _))) if x == y => {}
        _ => return false,
    }
    let (Ok(fa), Ok(fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut ra, mut rb) = (std::io::BufReader::new(fa), std::io::BufReader::new(fb));
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let Ok(n) = ra.read(&mut ba) else { return false };
        if n == 0 {
            return rb.read(&mut bb[..1]).is_ok_and(|m| m == 0);
        }
        if rb.read_exact(&mut bb[..n]).is_err() || ba[..n] != bb[..n] {
            return false;
        }
    }
}


/// Remove every empty real folder under `root`, deepest first, and `root`
/// itself when it empties. Never follows a link; a folder holding anything
/// stays.
fn remove_empty_dirs(root: &Path) {
    let mut dirs = vec![root.to_path_buf()];
    let mut i = 0;
    while i < dirs.len() {
        if let Ok(entries) = std::fs::read_dir(&dirs[i]) {
            for e in entries.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    dirs.push(e.path());
                }
            }
        }
        i += 1;
    }
    for d in dirs.iter().rev() {
        let _ = std::fs::remove_dir(d);
    }
}

/// The name an old pack folder that holds the player's files is moved to:
/// `launcher-kept_<old name>`, never a name PenguinScreen2 loads a pack from
/// (an underscore is never in one).
fn kept_aside_path(replacements: &Path, old: &str) -> PathBuf {
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("launcher-kept_{old}") } else { format!("launcher-kept_{old}_{n}") };
        let path = replacements.join(&name);
        if n >= 1000 || std::fs::symlink_metadata(&path).is_err() {
            return path;
        }
        n += 1;
    }
}


/// Where a player gets the texture downloader.
pub const DOWNLOADER_RELEASES: &str = "https://github.com/maddendeluxe/maddendeluxe-textures-downloader-v2/releases";

/// Said when the texture downloader is not set or not there.
pub fn downloader_missing(app: Option<&Path>) -> String {
    match app {
        Some(p) => format!(
            "The texture downloader is not at {}. Download it from {DOWNLOADER_RELEASES}, then choose it in Settings.",
            p.display()
        ),
        None => format!(
            "The texture downloader is not set up. Download it from {DOWNLOADER_RELEASES}, then choose it in Settings."
        ),
    }
}

/// The texture downloader's own command line for installing a pack straight
/// into PenguinScreen2's folder: `--target penguinscreen2 --textures-dir
/// <emulator data>/textures --ref <tag or main> [--pack-base <base>]`.
pub fn downloader_args(textures_dir: &Path, git_ref: &str, pack_base: Option<&str>) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> =
        vec!["--target".into(), "penguinscreen2".into(), "--textures-dir".into(), textures_dir.into(), "--ref".into(), git_ref.into()];
    if let Some(b) = pack_base {
        args.push("--pack-base".into());
        args.push(b.into());
    }
    args
}

/// Start the texture downloader as its own program, the way a player would,
/// and return without waiting for it. The launcher includes none of its code.
pub fn start_downloader(app: Option<&Path>) -> Result<u32> {
    start_downloader_with(app, &[])
}

/// [`start_downloader`] with its command line ([`downloader_args`]).
pub fn start_downloader_with(app: Option<&Path>, args: &[std::ffi::OsString]) -> Result<u32> {
    let Some(app) = app.filter(|p| p.is_file()) else {
        return Err(refused(downloader_missing(app)));
    };
    let mut cmd = std::process::Command::new(app);
    crate::child_env::apply(&mut cmd);
    let child = cmd
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| refused(format!("The texture downloader at {} could not be started: {e}", app.display())))?;
    Ok(child.id())
}


#[cfg(test)]
mod tests {
    use super::*;

    /// The downloader is started as a program of its own; when it is not
    /// there, the player is told where to get it.
    #[test]
    fn the_downloader_is_started_as_its_own_program_or_named_as_missing() {
        let e = start_downloader(Some(Path::new("/no/such/downloader"))).unwrap_err().to_string();
        assert!(e.contains(DOWNLOADER_RELEASES), "{e}");
        assert!(start_downloader(None).unwrap_err().to_string().contains("not set up"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("downloader");
            let mark = dir.path().join("started");
            std::fs::write(&app, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
            std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
            start_downloader(Some(&app)).unwrap();
            for _ in 0..100 {
                if mark.exists() { break; }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(mark.exists(), "the program was started");
        }
    }

    /// The emulator's own folder-name rule, case by case.
    #[test]
    fn only_a_name_the_emulator_loads_is_a_pack_folder() {
        for good in ["madden09deluxe--v5cbfe8f9", "my-pack--v1", "a--v0.1-beta", "madden09deluxe-0-6-1--v1"] {
            assert!(is_pack_folder_name(good), "{good}");
        }
        for bad in ["replacements", "user-customs", "Madden--v1", "pack--va1", "pack--v", "--v1", "a--b--v1", "pack--v1_x", "pack-v1"] {
            assert!(!is_pack_folder_name(bad), "{bad}");
        }
        assert!(pack_folder_name("madden09deluxe", "abc").is_err());
        assert!(is_pack_base("madden09deluxe-0-6-1") && !is_pack_base("madden09deluxe_0") && !is_pack_base(""));
        assert_eq!(hidden_path("a/b/c.png"), "a/b/-c.png");
        assert_eq!(hidden_path("c.png"), "-c.png");
        assert!(downloader_skips("- 1 2 user-customs/x.png") && downloader_skips(".launcher-mods.json"));
        assert!(!downloader_skips("teams/a.png") && !downloader_skips("launcher-mods.json"));
        let args = downloader_args(Path::new("/d/PenguinScreen2/textures"), "v0.6.1-beta", Some("madden09deluxe-0-6-1"));
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--target", "penguinscreen2", "--textures-dir", "/d/PenguinScreen2/textures", "--ref", "v0.6.1-beta", "--pack-base", "madden09deluxe-0-6-1"]);
        assert_eq!(pack_lock_path(Path::new("/r"), "madden09deluxe"), Path::new("/r/.madden09deluxe.lock"));
        assert_eq!(pack_base_of(Path::new("/r/madden09deluxe-0-6-1--v0.6.1-beta-alphafix")), "madden09deluxe-0-6-1");
    }

    /// W3: a pack lock whose process has ended is taken over, on Windows as
    /// on Linux (it never expired off Linux before); a running holder's lock
    /// is not.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_pack_lock_left_by_an_ended_process_is_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let replacements = dir.path().join("replacements");
        let pack = replacements.join("madden09deluxe");
        std::fs::create_dir_all(&pack).unwrap();
        let lock = pack_lock_path(&replacements, &pack_base_of(&pack));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let ended = child.id();
        child.wait().unwrap();
        std::fs::write(&lock, serde_json::json!({"holder": "the texture downloader", "pid": ended}).to_string()).unwrap();
        assert_eq!(live_lock_holder(&pack), None, "an ended holder does not hold the lock");
        drop(take_pack_lock(&pack).expect("a lock whose process ended is taken over"));
        std::fs::write(&lock, serde_json::json!({"holder": "the texture downloader", "pid": std::process::id()}).to_string()).unwrap();
        assert!(live_lock_holder(&pack).is_some(), "a running holder holds it");
        assert!(take_pack_lock(&pack).is_err(), "a running holder's lock is not taken");
        // The launcher's own lock names its time, which the downloader reads too.
        std::fs::remove_file(&lock).unwrap();
        let held = take_pack_lock(&pack).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&std::fs::read(&lock).unwrap()).unwrap();
        assert_eq!(body["holder"], LOCK_HOLDER);
        assert_eq!(body["pid"], std::process::id());
        assert!(crate::platform::rfc3339_unix_ms(body["started"].as_str().unwrap()).is_some(), "{body}");
        drop(held);
    }
}

#[cfg(all(test, unix))]
#[path = "penguinscreen2_check_tests.rs"]
mod check_tests;
