//! The work behind the PenguinScreen2 stages of first run
//! ([`crate::onboarding::Environment::penguinscreen2`]): checking the program and the
//! BIOS folder the player names, copying their memory cards in, and checking
//! the prepared settings file. The journal itself lives in
//! [`crate::onboarding`]; this module touches files.
//!
//! The player's own files are only read: the BIOS is copied into the
//! launcher's own folder, and so are the memory cards. A memory card already
//! in the launcher's folder is never replaced.

use std::path::{Path, PathBuf};

use crate::ini::IniDocument;
use crate::{Error, Result};

fn refused(message: impl Into<String>) -> Error {
    // A sentence for the player that names a path or a version, so not a
    // constant: carried the way the texture composer carries its own.
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into()))
}

/// The folder PenguinScreen2 adopts a BIOS from when its configured folder has
/// none (`~/PS2-BIOS`).
pub fn drop_folder() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("PS2-BIOS"))
}

/// The BIOS folder to offer first: PenguinScreen2's drop folder, when it
/// holds something.
pub fn suggested_bios_folder() -> Option<PathBuf> {
    drop_folder().filter(|d| has_files(d))
}

fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|it| it.flatten().any(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false)))
        .unwrap_or(false)
}

/// Check the PenguinScreen2 program the player chose: an existing file the
/// launcher may run, that is PenguinScreen2 (by what it holds, or by its
/// name when its bytes cannot say), with no portable-mode file beside it.
/// Returns it absolute.
pub fn check_emulator(path: &Path) -> Result<PathBuf> {
    let abs = std::path::absolute(path).map_err(|source| Error::Io { path: path.to_path_buf(), source })?;
    let meta = std::fs::metadata(&abs)
        .map_err(|_| refused(format!("There is no PenguinScreen2 program at {}.", abs.display())))?;
    if !meta.is_file() {
        return Err(refused(format!(
            "{} is a folder. Choose {} itself.",
            abs.display(),
            crate::runtime::PENGUINSCREEN2_TO_CHOOSE
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(refused(format!(
                "{} cannot be run (it is not marked executable). Mark it executable in its properties, or run \
                 chmod +x on it, then choose it again.",
                abs.display()
            )));
        }
    }
    crate::runtime::refuse_unless_penguinscreen2(&abs)?;
    crate::runtime::refuse_portable_penguinscreen2(&abs)?;
    if let Some(note) = crate::ps2_version::texture_note(&crate::ps2_version::runtime_version(&abs)) {
        tracing::warn!("first run: {note}");
    }
    Ok(abs)
}

/// `std::fs::canonicalize`, in the plain form PenguinScreen2 reads from its
/// settings file. On Windows `canonicalize` answers a verbatim path
/// (`\\?\C:\...`, `\\?\UNC\server\share\...`); that prefix is taken off when
/// the plain path names the same file ([`plain_from_verbatim`]), and kept
/// otherwise. Elsewhere it is `canonicalize` itself.
pub(crate) fn canonical_plain(path: &Path) -> std::io::Result<PathBuf> {
    let real = std::fs::canonicalize(path)?;
    if cfg!(windows) {
        if let Some(plain) = real.to_str().and_then(plain_from_verbatim) {
            return Ok(PathBuf::from(plain));
        }
    }
    Ok(real)
}

/// The plain form of a verbatim Windows path, when it names the same file:
/// `\\?\C:\a\b` -> `C:\a\b`, `\\?\UNC\server\share\a` -> `\\server\share\a`.
/// `None` (keep the verbatim path) for any other prefix, a plain path of 260
/// characters or more, an empty, `.` or `..` component, a component ending
/// in a dot or a space, a character Windows refuses in a plain name, or a
/// reserved device name (`CON`, `NUL`, `COM1` ...), because Windows reads
/// each of those differently once the prefix is gone. The same rules as the
/// `dunce` crate, written here so the core takes no new dependency.
pub fn plain_from_verbatim(verbatim: &str) -> Option<String> {
    let (plain, rest) = if let Some(r) = verbatim.strip_prefix(r"\\?\UNC\") {
        (format!(r"\\{r}"), r)
    } else if let Some(r) = verbatim.strip_prefix(r"\\?\") {
        let b = r.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return None;
        }
        (r.to_string(), &r[3..])
    } else {
        return None;
    };
    if plain.len() >= 260 {
        return None;
    }
    let parts: Vec<&str> = rest.split('\\').collect();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            // Only a trailing separator (or a bare drive root) may be empty.
            if i + 1 == parts.len() && (i > 0 || rest.is_empty()) {
                continue;
            }
            return None;
        }
        if *part == "." || *part == ".." || part.ends_with('.') || part.ends_with(' ') {
            return None;
        }
        if part.chars().any(|c| (c as u32) < 32 || "<>:\"/|?*".contains(c)) {
            return None;
        }
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()
                && stem.as_bytes()[3] != b'0');
        if reserved {
            return None;
        }
    }
    Some(plain)
}

/// Check the BIOS folder the player chose: an existing folder holding a file
/// PenguinScreen2 would take as a BIOS ([`crate::ps2_bios`], the emulator's
/// own test), with no control character in its name (the name is written
/// into a settings file line). Returns it absolute, links resolved, which is
/// the form the launcher writes into `[Folders] Bios`.
pub fn check_bios_folder(folder: &Path) -> Result<PathBuf> {
    let real = canonical_plain(folder)
        .map_err(|_| refused(format!("There is no folder at {}.", folder.display())))?;
    if !real.is_dir() {
        return Err(refused(format!("{} is a file. Choose the folder that holds your BIOS.", real.display())));
    }
    if real.to_string_lossy().chars().any(char::is_control) {
        return Err(refused(format!(
            "The folder name {:?} holds a control character (such as a line break), which cannot be written into the \
             emulator's settings. Move the BIOS to a folder with a plain name and choose that one.",
            real.display().to_string()
        )));
    }
    if !has_files(&real) {
        return Err(refused(format!(
            "{} is empty. Choose the folder that holds your own PlayStation 2 BIOS file.",
            real.display()
        )));
    }
    if crate::ps2_bios::find_bios(&real).is_none() {
        return Err(refused(format!(
            "{} holds no PlayStation 2 BIOS that PenguinScreen2 would use (a BIOS file is 4 to 8 MB and sits in the \
             folder itself, not in a folder inside it). Choose the folder that holds your own BIOS file.",
            real.display()
        )));
    }
    Ok(real)
}

/// The launcher's own BIOS folder inside its managed PenguinScreen2 folder.
pub fn managed_bios_dir(managed: &Path) -> PathBuf {
    managed.join("PenguinScreen2").join("bios")
}

/// Copy the BIOS PenguinScreen2 would take from the player's folder (the
/// file [`crate::ps2_bios::find_bios`] finds there) into the launcher's own
/// BIOS folder `to`, and return `to`, absolute, for `[Folders] Bios`.
///
/// PenguinScreen2 writes `<bios>.nvm` and `<bios>.mec` beside the BIOS it
/// boots, so the player's folder, which another emulator of theirs may use,
/// is only read. The same BIOS chosen again is kept as it
/// is. Any other BIOS file in `to` (a copy of one chosen before, or a file
/// someone put there by hand) is moved, never deleted, into the folder
/// beside it, `<to>-set-aside` ([`set_aside_dir`]), so the emulator, which
/// takes the first BIOS in the folder, takes this one; the settings files the
/// emulator wrote beside it stay.
pub fn copy_bios(player_folder: &Path, to: &Path) -> Result<PathBuf> {
    let from = check_bios_folder(player_folder)?;
    let chosen = crate::ps2_bios::find_bios(&from)
        .ok_or_else(|| refused(format!("{} holds no PlayStation 2 BIOS.", from.display())))?;
    let name = chosen.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    std::fs::create_dir_all(to).map_err(|source| Error::Io { path: to.to_path_buf(), source })?;
    let own = canonical_plain(to).map_err(|source| Error::Io { path: to.to_path_buf(), source })?;
    if own == from {
        // The launcher's own folder chosen again: it already holds the BIOS.
        return Ok(own);
    }
    let dest = own.join(&name);
    let same = std::fs::symlink_metadata(&dest).map(|m| m.is_file()).unwrap_or(false)
        && std::fs::read(&dest).ok() == std::fs::read(&chosen).ok();
    if !same {
        let part = own.join(format!(".{}.part", name.to_string_lossy()));
        let _ = std::fs::remove_file(&part);
        let copied = (|| -> std::io::Result<()> {
            let mut target = std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
            let mut source = std::fs::File::open(&chosen)?;
            std::io::copy(&mut source, &mut target)?;
            target.sync_all()?;
            std::fs::rename(&part, &dest)
        })();
        if let Err(source) = copied {
            let _ = std::fs::remove_file(&part);
            return Err(Error::Io { path: dest, source });
        }
    }
    let aside = set_aside_dir(&own);
    for entry in std::fs::read_dir(&own).map_err(|source| Error::Io { path: own.clone(), source })?.flatten() {
        let path = entry.path();
        let plain_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
        if path != dest && plain_file && crate::ps2_bios::is_bios(&path) {
            std::fs::create_dir_all(&aside).map_err(|source| Error::Io { path: aside.clone(), source })?;
            let name = entry.file_name();
            let mut target = aside.join(&name);
            let mut n = 1;
            while std::fs::symlink_metadata(&target).is_ok() {
                target = aside.join(format!("{}.{n}", name.to_string_lossy()));
                n += 1;
            }
            std::fs::rename(&path, &target).map_err(|source| Error::Io { path: path.clone(), source })?;
        }
    }
    Ok(own)
}

/// Where [`copy_bios`] moves another BIOS file it finds in the launcher's
/// BIOS folder: the folder beside it, named `<folder name>-set-aside`, so the
/// emulator does not see it and nothing is deleted.
pub fn set_aside_dir(own: &Path) -> PathBuf {
    let name = own.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "bios".into());
    own.with_file_name(format!("{name}-set-aside"))
}

/// Folders a player's existing PlayStation 2 memory cards are likely in, that
/// exist and hold a card.
pub fn suggested_card_folders() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    [config.join("PenguinScreen2").join("memcards"), config.join("PCSX2").join("memcards")]
        .into_iter()
        .filter(|d| !cards_in(d).is_empty())
        .collect()
}

/// The memory card files in a folder (`*.ps2` that are files, or links to
/// files), by name.
pub fn cards_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = card_names(dir).into_iter().filter(|n| dir.join(n).is_file()).collect();
    out.sort();
    out
}

/// Every `*.ps2` name in a folder, whatever it is.
fn card_names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.to_ascii_lowercase().ends_with(".ps2"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// What [`copy_cards`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardCopy {
    /// Copied in (a card that is a link is copied from the file it points to).
    pub copied: Vec<String>,
    /// Already in the launcher's folder as a card, left as they were.
    pub kept: Vec<String>,
    /// Not copied, each with why: a folder card, a link to nothing, or a
    /// name the launcher's folder already holds as something that is not a
    /// card file (a link, a folder).
    pub not_copied: Vec<String>,
}

/// The card files PenguinScreen2 puts in its two slots, read from the
/// launcher's settings file under `managed` (`[MemoryCards] Slot1_Filename`
/// and `Slot2_Filename`), or the emulator's defaults (`Mcd001.ps2`,
/// `Mcd002.ps2`) where it names none.
pub fn slot_cards(managed: &Path) -> [String; 2] {
    let ini = managed.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini");
    let doc = IniDocument::parse(&std::fs::read_to_string(ini).unwrap_or_default());
    let slot = |n: usize| {
        doc.get("MemoryCards", &format!("Slot{n}_Filename"))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Mcd{n:03}.ps2"))
    };
    [slot(1), slot(2)]
}

/// The cards among `copied` that PenguinScreen2 will not load, because no
/// slot names them. Compared the way the emulator opens them (an exact name).
pub fn not_in_a_slot(copied: &[String], slots: &[String; 2]) -> Vec<String> {
    copied.iter().filter(|c| !slots.contains(c)).cloned().collect()
}

/// One sentence for the player about cards that were not copied, or that
/// were copied but sit in no slot. `None` when there is nothing to say.
pub fn cards_sentence(copy: &CardCopy, slots: &[String; 2]) -> Option<String> {
    let mut parts = Vec::new();
    let unused = not_in_a_slot(&copy.copied, slots);
    if !unused.is_empty() {
        parts.push(format!(
            "Copied but not in a slot, so PenguinScreen2 will not load them: {} (its slots use {} and {}; rename a \
             card to one of those names in {} to use it).",
            unused.join(", "),
            slots[0],
            slots[1],
            "the launcher's memory card folder"
        ));
    }
    if !copy.kept.is_empty() {
        parts.push(format!(
            "Not copied, because a card of the same name was already in the launcher's memory card folder (it was \
             left as it was): {}.",
            copy.kept.join(", ")
        ));
    }
    if !copy.not_copied.is_empty() {
        parts.push(format!("Not copied: {}.", copy.not_copied.join("; ")));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// The launcher's memory card folder inside its managed PenguinScreen2 folder.
pub fn managed_cards_dir(managed: &Path) -> PathBuf {
    managed.join("PenguinScreen2").join("memcards")
}

/// Copy every `*.ps2` card from `from` into `to`. A card of the same name
/// already in `to` is never replaced: it is named in `kept`. The source is only
/// read. Folder-type cards (a folder per card) are not copied.
pub fn copy_cards(from: &Path, to: &Path) -> Result<CardCopy> {
    let from_real = canonical_plain(from)
        .map_err(|_| refused(format!("There is no folder at {}.", from.display())))?;
    let names = cards_in(&from_real);
    let others: Vec<String> = card_names(&from_real).into_iter().filter(|n| !names.contains(n)).collect();
    if names.is_empty() {
        return Err(refused(format!("{} holds no memory cards (.ps2 files).", from_real.display())));
    }
    std::fs::create_dir_all(to).map_err(|source| Error::Io { path: to.to_path_buf(), source })?;
    if canonical_plain(to).ok().as_deref() == Some(from_real.as_path()) {
        return Err(refused("Those are already the launcher's own memory cards."));
    }
    let mut out = CardCopy::default();
    for name in others {
        let why = match std::fs::symlink_metadata(from_real.join(&name)) {
            Ok(m) if m.is_dir() => "a folder card, which the launcher does not copy",
            Ok(m) if m.file_type().is_symlink() => "a link to nothing",
            _ => "not a file",
        };
        out.not_copied.push(format!("{name} ({why})"));
    }
    for name in names {
        let dest = to.join(&name);
        // create_new: fails rather than replaces, even if a card appears
        // between the check and the copy; it never follows a link at `dest`.
        let mut target = match std::fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let is_card = std::fs::symlink_metadata(&dest).map(|m| m.is_file()).unwrap_or(false);
                if is_card {
                    out.kept.push(name);
                } else {
                    out.not_copied.push(format!(
                        "{name} (the launcher's folder already holds that name as a link or a folder, left as it is)"
                    ));
                }
                continue;
            }
            Err(source) => return Err(Error::Io { path: dest, source }),
        };
        let src = from_real.join(&name);
        let mut source = std::fs::File::open(&src).map_err(|source| Error::Io { path: src.clone(), source })?;
        if let Err(e) = std::io::copy(&mut source, &mut target).and_then(|_| target.sync_all()) {
            drop(target);
            let _ = std::fs::remove_file(&dest);
            return Err(Error::Io { path: dest, source: e });
        }
        out.copied.push(name);
    }
    Ok(out)
}

/// Check the prepared settings file says what first run decided: settings
/// version 1, no setup wizard, no stop prompt, and an absolute
/// `[Folders] Bios`. Returns one sentence per problem; empty means ready.
///
/// The BIOS folder is checked for being absolute and existing, not for being
/// the one first run chose: PenguinScreen2 may rewrite it with its drop
/// folder, and the launcher does not fight that.
pub fn check_prepared(managed: &Path) -> Vec<String> {
    let path = managed.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return vec![format!("The settings file {} was not written.", path.display())];
    };
    let doc = IniDocument::parse(&text);
    let mut problems = Vec::new();
    let want = |section: &str, key: &str, value: &str, problems: &mut Vec<String>| {
        let got = doc.get(section, key).map(str::trim).unwrap_or("");
        if !got.eq_ignore_ascii_case(value) {
            problems.push(format!("[{section}] {key} is {got:?}, not {value:?}."));
        }
    };
    want("UI", "SettingsVersion", "1", &mut problems);
    want("UI", "SetupWizardIncomplete", "false", &mut problems);
    want("UI", "ConfirmShutdown", "false", &mut problems);
    let bios = doc.get("Folders", "Bios").map(str::trim).unwrap_or("");
    if bios.is_empty() || !Path::new(bios).is_absolute() {
        problems.push(format!("[Folders] Bios is {bios:?}, not an absolute folder."));
    } else if !Path::new(bios).is_dir() {
        problems.push(format!("[Folders] Bios names {bios}, which is not a folder."));
    }
    problems
}

/// Build the chain's newest Deluxe version from the player's stock disc into
/// its own file (or reuse a matching one), and record it in the version store.
/// The stock disc is only read. Needs the network for the update chain and
/// the patch, and `xdelta3` on the search path.
pub fn build_deluxe(
    platform: &crate::Platform,
    profile: &'static crate::game_profile::GameProfile,
    stock: &Path,
    progress: impl Fn(&str),
) -> Result<crate::game_import::ChainImport> {
    let url = profile
        .update_chain_url
        .ok_or_else(|| refused(format!("{} has no update chain.", profile.title)))?;
    let chain = crate::update_chain::fetch(url)
        .map_err(|e| refused(format!("The Deluxe update chain could not be read: {e}")))?;
    let data = platform.paths.data_root()?;
    let supply = crate::game_import::PatchSupply { dir: None, download: true, xdelta: None };
    let done = crate::game_import::import_from_stock(profile, &chain, stock, None, &supply, &data, progress)
        .map_err(|e| refused(e.to_string()))?;
    crate::game_profile::record_version(
        &data,
        profile,
        crate::game_profile::KnownVersion {
            sha256: done.sha256.clone(),
            version: Some(done.version.clone()),
            serial: None,
            crc: None,
        },
    )?;
    Ok(done)
}

/// The launch request first run and the Play button make for a PenguinScreen2
/// game. `bios` is written as `[Folders] Bios` only when given: first run gives
/// it, Play does not, so a folder the emulator adopted later stays.
pub fn launch_request(
    profile: &'static crate::game_profile::GameProfile,
    emulator: &Path,
    image: &Path,
    bios: Option<&Path>,
    fullscreen: bool,
) -> crate::session::LaunchRequest {
    crate::session::LaunchRequest {
        runtime_exe: emulator.to_path_buf(),
        game_path: image.to_path_buf(),
        fullscreen,
        build: crate::runtime::GameBuild::Offline,
        mods_disabled: false,
        user_dir: None,
        profile,
        bios_dir: bios.map(Path::to_path_buf),
    }
}

/// First run's preparation: copy the chosen BIOS into the launcher's own
/// folder ([`copy_bios`]), write the launcher's PenguinScreen2 settings file
/// (settings version, no wizard, no stop prompt, that BIOS folder, the pads)
/// and check it. Starts nothing. Returns the problems the check found; empty
/// means ready.
pub fn prepare(
    platform: &crate::Platform,
    profile: &'static crate::game_profile::GameProfile,
    emulator: &Path,
    image: &Path,
    bios: &Path,
) -> Result<Vec<String>> {
    let managed = crate::session::managed_penguinscreen2_dir(platform)?;
    let bios = copy_bios(bios, &managed_bios_dir(&managed))?;
    let req = launch_request(profile, emulator, image, Some(&bios), false);
    crate::session::Session::prepare(platform, &req)?;
    Ok(check_prepared(&managed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cards are copied in; one already in the launcher's folder is kept,
    /// byte for byte; the source is unchanged.
    #[test]
    fn a_card_already_in_the_launchers_folder_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("theirs");
        let to = dir.path().join("managed").join("PenguinScreen2").join("memcards");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("Mcd001.ps2"), b"their slot one").unwrap();
        std::fs::write(from.join("Mcd002.ps2"), b"their slot two").unwrap();
        std::fs::write(from.join("notes.txt"), b"not a card").unwrap();
        std::fs::create_dir_all(from.join("Folder.ps2")).unwrap();
        std::fs::write(to.join("Mcd001.ps2"), b"the launcher's card").unwrap();

        let done = copy_cards(&from, &to).unwrap();
        assert_eq!(done.copied, vec!["Mcd002.ps2".to_string()]);
        assert_eq!(done.kept, vec!["Mcd001.ps2".to_string()]);
        assert_eq!(done.not_copied.len(), 1, "the folder card is named: {:?}", done.not_copied);
        assert!(done.not_copied[0].starts_with("Folder.ps2"));
        assert_eq!(std::fs::read(to.join("Mcd001.ps2")).unwrap(), b"the launcher's card");
        assert_eq!(std::fs::read(to.join("Mcd002.ps2")).unwrap(), b"their slot two");
        assert!(!to.join("notes.txt").exists());
        assert_eq!(std::fs::read(from.join("Mcd001.ps2")).unwrap(), b"their slot one");

        // Again: nothing more is copied, nothing replaced.
        let again = copy_cards(&from, &to).unwrap();
        assert!(again.copied.is_empty());
        assert_eq!(again.kept.len(), 2);
        assert!(copy_cards(&to, &to).is_err(), "copying the launcher's own cards onto themselves is refused");
    }

    /// An empty or missing BIOS folder is refused with a sentence, and so is
    /// one whose files PenguinScreen2 would not take as a BIOS; a folder with
    /// a BIOS-shaped file is accepted, absolute.
    #[test]
    fn the_bios_folder_must_exist_and_hold_a_bios() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(check_bios_folder(&empty).unwrap_err().to_string().contains("is empty"));
        assert!(check_bios_folder(&dir.path().join("nope")).unwrap_err().to_string().contains("There is no folder"));
        std::fs::write(empty.join("SCPH-70012.bin"), vec![0u8; 16]).unwrap();
        assert!(check_bios_folder(&empty).unwrap_err().to_string().contains("holds no PlayStation 2 BIOS"));
        std::fs::write(empty.join("SCPH-70012.bin"), crate::ps2_bios::stand_in_image()).unwrap();
        let ok = check_bios_folder(&empty).unwrap();
        assert!(ok.is_absolute());
    }

    /// W3: the plain form of a verbatim path, and the cases kept verbatim.
    #[test]
    fn a_verbatim_path_is_made_plain_only_when_it_means_the_same() {
        for (v, p) in [
            (r"\\?\C:\PS2\My BIOS", r"C:\PS2\My BIOS"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\d:\a b\c.d\", r"d:\a b\c.d\"),
            (r"\\?\UNC\server\share\bios", r"\\server\share\bios"),
        ] {
            assert_eq!(plain_from_verbatim(v).as_deref(), Some(p), "{v}");
        }
        let long = format!(r"\\?\C:\{}", "a".repeat(260));
        for v in [
            r"C:\plain\already",
            r"\\?\Volume{0123}\x",
            r"\\?\C:\a\..\b",
            r"\\?\C:\a\.\b",
            r"\\?\C:\trailing.\b",
            r"\\?\C:\space \b",
            r"\\?\C:\a\\b",
            r"\\?\C:\bios\NUL",
            r"\\?\C:\bios\com1.txt",
            r"\\?\C:\bios\aux .bin",
            r"\\?\C:\a?b",
            r"\\?\C:\a/b",
            r"\\?\GLOBALROOT\Device\x",
            long.as_str(),
        ] {
            assert_eq!(plain_from_verbatim(v), None, "{v} stays verbatim");
        }
        assert!(plain_from_verbatim(r"\\?\C:\bios\COM0").is_some(), "COM0 is not a device name");
        assert!(plain_from_verbatim(r"\\?\C:\bios\console").is_some());
    }

    /// W3 on Windows: the BIOS folder the launcher writes into `[Folders]
    /// Bios` is a plain path, never a `\\?\` one (std's canonicalize answers
    /// verbatim there).
    #[cfg(windows)]
    #[test]
    fn the_bios_folder_is_written_as_a_plain_path_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let bios = dir.path().join("bios");
        std::fs::create_dir_all(&bios).unwrap();
        std::fs::write(bios.join("SCPH-70012.bin"), crate::ps2_bios::stand_in_image()).unwrap();
        let got = check_bios_folder(&bios).unwrap();
        assert!(!got.to_string_lossy().starts_with(r"\\?\"), "{}", got.display());
        assert!(got.is_absolute() && got.is_dir());
        let to = managed_bios_dir(&dir.path().join("managed"));
        let own = copy_bios(&bios, &to).unwrap();
        assert!(!own.to_string_lossy().starts_with(r"\\?\"), "{}", own.display());
    }

    /// The chosen BIOS file is copied into
    /// the launcher's own folder, which `[Folders] Bios` then names; the
    /// player's folder is only read, so the `.nvm` and `.mec` files
    /// PenguinScreen2 writes beside the BIOS it boots land in the launcher's
    /// folder. Choosing another BIOS later leaves one BIOS there.
    #[test]
    fn the_chosen_bios_is_copied_into_the_launchers_folder_and_the_players_is_only_read() {
        let dir = tempfile::tempdir().unwrap();
        let player = dir.path().join("my-bios");
        std::fs::create_dir_all(&player).unwrap();
        let image = crate::ps2_bios::stand_in_image();
        std::fs::write(player.join("SCPH-70012.bin"), &image).unwrap();
        std::fs::write(player.join("notes.txt"), b"mine").unwrap();
        let listing = |d: &Path| {
            let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        let before = listing(&player);
        let managed = dir.path().join("managed");
        let to = managed_bios_dir(&managed);

        let got = copy_bios(&player, &to).unwrap();
        assert_eq!(got, canonical_plain(&to).unwrap(), "[Folders] Bios names the launcher's own folder");
        assert_eq!(std::fs::read(got.join("SCPH-70012.bin")).unwrap(), image);
        assert!(!got.join("notes.txt").exists(), "only the BIOS file is copied");
        assert_eq!(listing(&player), before, "the player's folder is only read");
        assert_eq!(std::fs::read(player.join("SCPH-70012.bin")).unwrap(), image);

        // The emulator writes its BIOS settings beside the copy; choosing the
        // same BIOS again keeps them.
        std::fs::write(got.join("SCPH-70012.nvm"), b"settings").unwrap();
        assert_eq!(copy_bios(&player, &to).unwrap(), got);
        assert_eq!(std::fs::read(got.join("SCPH-70012.nvm")).unwrap(), b"settings");
        assert_eq!(listing(&player), before);

        // Another BIOS chosen later: it is the one BIOS in the launcher's folder.
        let other = dir.path().join("other-bios");
        std::fs::create_dir_all(&other).unwrap();
        let mut second = image.clone();
        second[0x140..0x14E].copy_from_slice(b"0160EC20010704");
        std::fs::write(other.join("SCPH-39001.bin"), &second).unwrap();
        assert_eq!(copy_bios(&other, &to).unwrap(), got);
        assert_eq!(std::fs::read(got.join("SCPH-39001.bin")).unwrap(), second);
        assert!(!got.join("SCPH-70012.bin").exists(), "one BIOS in the launcher's folder, so the emulator takes the chosen one");
        assert_eq!(crate::ps2_bios::find_bios(&got), Some(got.join("SCPH-39001.bin")));
        assert_eq!(std::fs::read(player.join("SCPH-70012.bin")).unwrap(), image, "the player's own BIOS stays");
        let aside = set_aside_dir(&got);
        assert_eq!(std::fs::read(aside.join("SCPH-70012.bin")).unwrap(), image, "the earlier copy is set aside, not deleted");

        // A BIOS file someone put in the launcher's folder by hand, with the
        // same name as one already set aside, is set aside too, under its own
        // name, and nothing is overwritten.
        let mut third = image.clone();
        third[0x140..0x14E].copy_from_slice(b"0170EC20010704");
        std::fs::write(got.join("SCPH-70012.bin"), &third).unwrap();
        assert_eq!(copy_bios(&other, &to).unwrap(), got);
        assert_eq!(crate::ps2_bios::find_bios(&got), Some(got.join("SCPH-39001.bin")));
        assert_eq!(std::fs::read(aside.join("SCPH-70012.bin")).unwrap(), image, "the first set-aside file is not overwritten");
        assert_eq!(std::fs::read(aside.join("SCPH-70012.bin.1")).unwrap(), third, "the hand-placed BIOS is kept");
    }

    /// A folder that is not a BIOS folder is refused by the copy as by the
    /// BIOS step, and nothing is made.
    #[test]
    fn a_folder_with_no_bios_is_refused_before_anything_is_copied() {
        let dir = tempfile::tempdir().unwrap();
        let player = dir.path().join("empty");
        std::fs::create_dir_all(&player).unwrap();
        std::fs::write(player.join("notes.txt"), b"mine").unwrap();
        let to = managed_bios_dir(&dir.path().join("managed"));
        assert!(copy_bios(&player, &to).is_err());
        assert!(!to.exists());
    }

    /// F8: the cards the emulator's slots name are read from the launcher's
    /// settings file (its defaults where it names none); a copied card no
    /// slot names is told to the player, and so is a card not copied.
    #[test]
    fn a_copied_card_no_slot_names_is_told_to_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let managed = dir.path();
        assert_eq!(slot_cards(managed), ["Mcd001.ps2".to_string(), "Mcd002.ps2".to_string()]);
        let inis = managed.join("PenguinScreen2").join("inis");
        std::fs::create_dir_all(&inis).unwrap();
        std::fs::write(inis.join("PenguinScreen2.ini"), "[MemoryCards]\nSlot1_Filename = MADDEN.PS2\n").unwrap();
        let slots = slot_cards(managed);
        assert_eq!(slots, ["MADDEN.PS2".to_string(), "Mcd002.ps2".to_string()]);
        let copy = CardCopy { copied: vec!["MADDEN.PS2".into(), "Mcd001.ps2".into()], kept: vec![], not_copied: vec![] };
        assert_eq!(not_in_a_slot(&copy.copied, &slots), vec!["Mcd001.ps2".to_string()]);
        let said = cards_sentence(&copy, &slots).unwrap();
        assert!(said.contains("not in a slot") && said.contains("Mcd001.ps2"), "{said}");
        let all_used = CardCopy { copied: vec!["MADDEN.PS2".into()], ..Default::default() };
        assert_eq!(cards_sentence(&all_used, &slots), None);
        let skipped = CardCopy { not_copied: vec!["Folder.ps2 (a folder card)".into()], ..Default::default() };
        assert!(cards_sentence(&skipped, &slots).unwrap().contains("Not copied: Folder.ps2"));
        let kept = CardCopy { kept: vec!["M09Deluxe.ps2".into()], ..Default::default() };
        let said = cards_sentence(&kept, &slots).unwrap();
        assert!(said.contains("already in the launcher's memory card folder") && said.contains("M09Deluxe.ps2"), "{said}");
    }

    /// The readiness check names each missing key, and passes on a file with
    /// all four.
    #[test]
    fn the_prepared_settings_file_is_checked_key_by_key() {
        let dir = tempfile::tempdir().unwrap();
        let managed = dir.path();
        assert_eq!(check_prepared(managed).len(), 1);
        let inis = managed.join("PenguinScreen2").join("inis");
        std::fs::create_dir_all(&inis).unwrap();
        std::fs::write(inis.join("PenguinScreen2.ini"), "[UI]\nSettingsVersion = 1\n[Folders]\nBios = bios\n").unwrap();
        let p = check_prepared(managed);
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p.iter().any(|s| s.contains("not an absolute folder")));
        let bios = dir.path().join("bios");
        std::fs::create_dir_all(&bios).unwrap();
        std::fs::write(
            inis.join("PenguinScreen2.ini"),
            format!(
                "[UI]\nSettingsVersion = 1\nSetupWizardIncomplete = false\nConfirmShutdown = false\n[Folders]\nBios = {}\n",
                bios.display()
            ),
        )
        .unwrap();
        assert_eq!(check_prepared(managed), Vec::<String>::new());
    }
}
