//! The player's own PenguinScreen2 folder: the data folder PenguinScreen2
//! uses when it is opened from its own shortcut, with no `-datapath`.
//!
//! The launcher keeps the Deluxe texture pack there, and a conversion file for
//! a Deluxe version PenguinScreen2 has none for, so the plain emulator opens a
//! Deluxe disc the way the launcher's Play does: one shared copy of the pack,
//! in the player's own PenguinScreen2 folder. Everything
//! else stays in the launcher's own copy of the emulator's folder: its
//! settings file, memory cards, BIOS copy, cheats and game settings. The
//! launcher only ever writes `textures/<serial>` and its own conversion files
//! under `vrmods/<serial>` here, and never the player's settings file.
//!
//! Where the folder is, as PenguinScreen2 decides it with no portable marker
//! and no `-datapath` (`pcsx2/Pcsx2Config.cpp`, `EmuFolders::SetDataDirectory`):
//! Windows `<Documents>\PenguinScreen2` (the Documents known folder, which may
//! be moved); Linux `$XDG_CONFIG_HOME/PenguinScreen2`
//! when that is an absolute path, else `~/.config/PenguinScreen2`; macOS
//! `~/Library/Application Support/PenguinScreen2`.
//!
//! A portable PenguinScreen2 (data beside its program) or the Flatpak keeps its
//! data elsewhere: the player chooses that folder in Settings ([`choose`]),
//! and the launcher uses it in place of the usual one.
//!
//! The player's own settings file can move the textures folder
//! (`[Folders] Textures`) or the vr-mods folder (`[Folders] VRMods`), relative
//! to the data folder or absolute; the launcher reads both and follows them.

use std::path::{Path, PathBuf};

#[cfg(test)]
thread_local! {
    static OWN_ROOT_FOR_TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Stands in for the player's own PenguinScreen2 folder on this test's
/// thread. `None` (the default in tests) means "not known", so a test never
/// comes near the real folder.
#[cfg(test)]
pub(crate) fn set_own_root_for_test(root: Option<PathBuf>) {
    OWN_ROOT_FOR_TEST.with(|r| *r.borrow_mut() = root);
}

/// The usual folder: where PenguinScreen2 keeps its data when it is opened
/// from its own shortcut with no portable marker. `None` when it cannot be
/// worked out.
pub fn usual_data_root() -> Option<PathBuf> {
    #[cfg(test)]
    {
        OWN_ROOT_FOR_TEST.with(|r| r.borrow().clone())
    }
    #[cfg(not(test))]
    {
        default_data_root()
    }
}

/// The record of the folder the player chose in Settings ("Your PenguinScreen2
/// folder"): a portable PenguinScreen2 keeps its data beside its program, the
/// Flatpak in `~/.var/app/<id>/config/PenguinScreen2`, and neither is the usual
/// folder. Kept beside the
/// launcher's own copy of the emulator folder, so every caller that knows that
/// folder (`<copy>/PenguinScreen2`) finds the choice.
pub const CHOSEN_FILE: &str = "your-penguinscreen2-folder.json";

/// What [`CHOSEN_FILE`] holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Chosen {
    /// The folder the player chose; `None`: the usual folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// The player's folder the pack was in before the choice changed, until
    /// the pack has moved from it ([`clear_previous`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<PathBuf>,
    /// Why the last move of the pack into the player's folder did not happen,
    /// in a sentence for the player; cleared once it has moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_problem: Option<String>,
    /// The textures folder the player chose for the texture pack
    /// ([`choose_textures`]), in place of their PenguinScreen2's own textures
    /// folder; `None`: their PenguinScreen2's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub textures: Option<PathBuf>,
    /// The textures folder the pack was in before [`choose_textures`] (or a
    /// [`choose`] while a textures folder is chosen) changed the folder in
    /// use, until the pack has moved from it ([`clear_previous`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_textures: Option<PathBuf>,
}

fn chosen_path(emulator_data: &Path) -> Option<PathBuf> {
    emulator_data.parent().map(|p| p.join(CHOSEN_FILE))
}

/// The choice as recorded; the default (the usual folder) when there is no
/// record or it cannot be read.
pub fn read_chosen(emulator_data: &Path) -> Chosen {
    chosen_path(emulator_data)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_chosen(emulator_data: &Path, chosen: &Chosen) -> crate::Result<()> {
    let Some(path) = chosen_path(emulator_data) else {
        return Err(crate::Error::player(NO_LAUNCHER_FOLDER));
    };
    if chosen == &Chosen::default() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(crate::Error::Io { path, source: e }),
            _ => Ok(()),
        };
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|source| crate::Error::Io { path: dir.to_path_buf(), source })?;
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(chosen).unwrap_or_default();
    std::fs::write(&tmp, text).map_err(|source| crate::Error::Io { path: tmp.clone(), source })?;
    std::fs::rename(&tmp, &path).map_err(|source| crate::Error::Io { path: path.clone(), source })
}

/// The player's own PenguinScreen2 data folder: the one they chose in
/// Settings, else the usual one; `None` when neither is known. The folder need
/// not exist yet. `emulator_data` is the launcher's own copy
/// (`<copy>/PenguinScreen2`), beside which the choice is kept.
pub fn own_data_root(emulator_data: &Path) -> Option<PathBuf> {
    if crate::mods::penguinscreen2::seeded("chosen-ignored") {
        return usual_data_root();
    }
    read_chosen(emulator_data).folder.or_else(usual_data_root)
}

/// The player's folder the pack was in before the choice changed, while it
/// has not moved yet.
pub fn previous_data_root(emulator_data: &Path) -> Option<PathBuf> {
    read_chosen(emulator_data).previous
}

/// Where the pack for `serial` sat before a choice changed the textures
/// folder in use, while it is still there: `(folder, words for it)`. The
/// textures folder chosen before ([`Chosen::previous_textures`]) first, then
/// the textures folder of the earlier PenguinScreen2 folder
/// ([`Chosen::previous`]).
pub fn previous_pack_dir(emulator_data: &Path, serial: &str) -> Option<(PathBuf, &'static str)> {
    let record = read_chosen(emulator_data);
    let candidates = [
        record.previous_textures.map(|t| (t.join(serial), "the textures folder it was in before")),
        record.previous.map(|root| (textures_root_of(&root).join(serial), "your earlier PenguinScreen2 folder")),
    ];
    candidates.into_iter().flatten().find(|(dir, _)| crate::mods::penguinscreen2::holds_pack(dir))
}

/// Whether a textures folder is chosen for the pack ([`choose_textures`]).
pub fn textures_chosen(emulator_data: &Path) -> bool {
    read_chosen(emulator_data).textures.is_some()
}

/// Said when the textures folder chosen does not exist.
pub const NO_SUCH_TEXTURES_FOLDER: &str = "There is no folder there. Choose a folder that exists: the texture pack goes in the game's own folder inside it.";

/// Said when the textures folder chosen is the game's own folder inside a
/// textures folder, or a folder inside that.
pub const IS_A_GAME_FOLDER: &str = "That folder is the game's own folder inside a textures folder (it is named after the game's disc), or a folder inside it. Choose the textures folder above it, the one that holds or will hold the game's own folder.";

/// Said when the textures folder chosen is inside the launcher's own copy of
/// the emulator folder.
pub const TEXTURES_IN_THE_LAUNCHERS_COPY: &str = "That folder is inside the launcher's own copy of PenguinScreen2's folder. Choose a folder of your own, or use your PenguinScreen2's folder.";

/// Choose the textures folder the texture pack goes in (`Some`), in place of
/// the player's own PenguinScreen2 textures folder, or go back to that one
/// (`None`). The texture downloader installs there and the launcher's
/// PenguinScreen2 loads from there (both read
/// [`crate::mods::penguinscreen2::textures_root_in_use`]); the player's own
/// settings file is never written. A folder that does not exist, one inside a
/// game's own folder (`<textures>/<serial>/...`) or inside the launcher's own
/// copy is refused; the player's own PenguinScreen2 textures folder counts as
/// going back. When the folder in use changes, the folder the pack sits in is
/// remembered, and the next Play moves the pack from it
/// ([`crate::mods::penguinscreen2::move_to_own_folder`]). Only a pack of the
/// launcher's counts ([`crate::mods::penguinscreen2::holds_pack`]): a folder
/// that holds only other things, such as a pack in the layout PCSX2 uses, has
/// nothing to move, and the choice takes effect at once. Returns one sentence
/// for the player.
pub fn choose_textures(emulator_data: &Path, folder: Option<&Path>, serial: &str) -> crate::Result<String> {
    choose_textures_with(emulator_data, folder, serial).map(|choice| choice.sentence())
}

/// What [`choose_textures_with`] did, for the sentence the caller wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexturesChoice {
    /// The folder now chosen; `None`: the player's PenguinScreen2's own.
    pub chosen: Option<PathBuf>,
    /// The player's PenguinScreen2's own textures folder, when known.
    pub theirs: Option<PathBuf>,
    /// An installed pack moves to the folder at the next Play.
    pub pack_moves: bool,
}

impl TexturesChoice {
    /// What changed, without the standing reminder that PenguinScreen2 opened
    /// on its own does not look in a chosen folder (the window shows that
    /// beside the folder for as long as it is true).
    pub fn short(&self) -> String {
        let moves = if self.pack_moves { " The texture pack moves there the next time you press Play." } else { "" };
        match (&self.chosen, &self.theirs) {
            (Some(c), _) => format!(
                "The texture pack now goes in {}: the texture downloader installs there and Play loads it from there.{moves}",
                c.display()
            ),
            (None, Some(t)) => format!(
                "The texture pack goes in your PenguinScreen2's own textures folder, {}, so PenguinScreen2 opened on its own \
                 finds it too.{moves}",
                t.display()
            ),
            (None, None) => "The launcher could not work out your PenguinScreen2 folder; the texture pack stays where it is.".to_string(),
        }
    }

    /// [`Self::short`], and for a chosen folder that it is not the player's
    /// PenguinScreen2's own.
    pub fn sentence(&self) -> String {
        match (&self.chosen, &self.theirs) {
            (Some(_), Some(t)) => format!(
                "{} This is not your PenguinScreen2's own textures folder ({}), so PenguinScreen2 opened on its own does not \
                 show the Deluxe textures; Play in the launcher does.",
                self.short(),
                t.display()
            ),
            _ => self.short(),
        }
    }
}

/// [`choose_textures`], returning what was done.
pub fn choose_textures_with(emulator_data: &Path, folder: Option<&Path>, serial: &str) -> crate::Result<TexturesChoice> {
    let theirs = own_data_root(emulator_data).map(|root| textures_root_of(&root));
    let chosen = match folder {
        Some(f) => {
            let real = crate::first_run_ps2::canonical_plain(f).map_err(|_| crate::Error::player(NO_SUCH_TEXTURES_FOLDER))?;
            if !real.is_dir() {
                return Err(crate::Error::player(NO_SUCH_TEXTURES_FOLDER));
            }
            if real.ancestors().any(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case(serial))) {
                return Err(crate::Error::player(IS_A_GAME_FOLDER));
            }
            let copy = emulator_data.parent().and_then(|p| crate::first_run_ps2::canonical_plain(p).ok());
            if copy.is_some_and(|c| real.starts_with(&c)) {
                return Err(crate::Error::player(TEXTURES_IN_THE_LAUNCHERS_COPY));
            }
            // Their PenguinScreen2's own textures folder is no choice at all.
            if theirs.as_deref().is_some_and(|t| same_folder(t, &real)) {
                None
            } else {
                Some(real)
            }
        }
        None => None,
    };
    // Where the pack sits now (the launcher's own copy is moved from at Play
    // whatever is chosen, so it needs no record).
    let now = crate::mods::penguinscreen2::serial_textures_dir(emulator_data, serial);
    let launcher = crate::mods::penguinscreen2::launcher_serial_textures_dir(emulator_data, serial);
    let mut record = read_chosen(emulator_data);
    record.textures = chosen.clone();
    let next = chosen.clone().or_else(|| theirs.clone());
    let pack_moves = !same_folder(&now, &launcher)
        && crate::mods::penguinscreen2::holds_pack(&now)
        && !next.as_deref().is_some_and(|n| same_folder(&now, &n.join(serial)));
    if pack_moves {
        record.previous_textures = now.parent().map(Path::to_path_buf);
        record.previous = None;
    } else if next.as_deref().is_some_and(|n| same_folder(&now, &n.join(serial))) {
        // The pack is already where the choice points.
        record.previous_textures = None;
        record.previous = None;
    }
    write_chosen(emulator_data, &record)?;
    Ok(TexturesChoice { chosen, theirs, pack_moves })
}

/// Said when the launcher's own copy of the emulator folder has no folder
/// above it to keep the choice in.
pub const NO_LAUNCHER_FOLDER: &str = "The launcher's own PenguinScreen2 folder could not be found, so your choice was not kept.";

/// Said when the folder chosen is not a PenguinScreen2 data folder.
pub const NOT_A_PENGUINSCREEN2_FOLDER: &str = "That folder is not a PenguinScreen2 data folder: it has no inis folder holding PenguinScreen2.ini. Choose the folder that holds your PenguinScreen2 settings, the one with an inis folder in it (for a portable copy, its own folder or the PenguinScreen2 folder beside it), after opening PenguinScreen2 there once.";

/// Said when the folder chosen is the launcher's own copy of the emulator folder.
pub const IS_THE_LAUNCHERS_OWN_COPY: &str = "That folder is the launcher's own copy of PenguinScreen2's folder, not yours. Choose the folder your own PenguinScreen2 uses.";

/// Choose the player's own PenguinScreen2 folder (`Some`), or go back to the
/// usual one (`None`). A folder is refused unless it holds
/// `inis/PenguinScreen2.ini` and is not the launcher's own copy. When the
/// folder in use changes, the folder the pack sits in is remembered as
/// `previous`, and the next Play moves the pack from it
/// ([`crate::mods::penguinscreen2::move_to_own_folder`]). Returns one
/// sentence for the player.
pub fn choose(emulator_data: &Path, folder: Option<&Path>, serial: &str) -> crate::Result<String> {
    let chosen = match folder {
        Some(f) => {
            // The plain form on Windows (C:\..., not the long \\?\ form): it is shown to the
            // player and compared with the launcher's own folder in the same form.
            let real = crate::first_run_ps2::canonical_plain(f).map_err(|_| crate::Error::player(NOT_A_PENGUINSCREEN2_FOLDER))?;
            if !real.join("inis").join("PenguinScreen2.ini").is_file() {
                return Err(crate::Error::player(NOT_A_PENGUINSCREEN2_FOLDER));
            }
            let copy = emulator_data.parent().and_then(|p| crate::first_run_ps2::canonical_plain(p).ok());
            if copy.is_some_and(|c| real.starts_with(&c)) {
                return Err(crate::Error::player(IS_THE_LAUNCHERS_OWN_COPY));
            }
            Some(real)
        }
        None => None,
    };
    let mut record = read_chosen(emulator_data);
    let now = record.folder.clone().or_else(usual_data_root);
    let next = chosen.clone().or_else(usual_data_root);
    if same_folder_opt(now.as_deref(), next.as_deref()) {
        // Also forget an earlier folder that is this same folder in another
        // spelling (a record kept in Windows' long \\?\ form before).
        if record.previous.as_deref().is_some_and(|p| next.as_deref().is_some_and(|n| same_folder(p, n))) {
            record.previous = None;
        }
        record.folder = chosen;
        write_chosen(emulator_data, &record)?;
        return Ok("That is already the PenguinScreen2 folder the launcher uses.".to_string());
    }
    // Where the pack sits now: an earlier folder it has not left yet, else the
    // folder in use until now.
    let holds = |root: &Path| crate::mods::penguinscreen2::holds_pack(&own_folder(root, "Textures", "textures").join(serial));
    let pack_at = match record.previous.clone() {
        Some(prev) if holds(&prev) => Some(prev),
        _ => now.clone().filter(|n| holds(n)),
    };
    // A textures folder chosen for the pack ([`choose_textures`]) stays the
    // folder in use: the pack does not follow the PenguinScreen2 folder.
    if record.textures.is_none() {
        record.previous = pack_at.filter(|p| !next.as_deref().is_some_and(|n| same_folder(p, n)));
    }
    record.folder = chosen;
    write_chosen(emulator_data, &record)?;
    // The launcher's own conversion files leave the folder no longer in use
    // (the next Play writes them in the new one); the player's files stay.
    if let Some(old) = now.filter(|o| o.as_path() != emulator_data) {
        if let Err(e) = crate::mods::ps2_conversion::remove_all_own(&old, serial) {
            tracing::warn!("your earlier PenguinScreen2 folder: {e}");
        }
    }
    if let Some(t) = &record.textures {
        return Ok(match &next {
            Some(n) => format!(
                "The launcher now uses the PenguinScreen2 folder {}. The texture pack stays in the textures folder you \
                 chose for it, {}.",
                n.display(),
                t.display()
            ),
            None => format!(
                "The launcher could not work out your usual PenguinScreen2 folder. The texture pack stays in the textures \
                 folder you chose for it, {}.",
                t.display()
            ),
        });
    }
    Ok(match (&next, &record.previous) {
        (Some(n), Some(_)) => format!(
            "The launcher now uses the PenguinScreen2 folder {}. The texture pack moves there the next time you press Play.",
            n.display()
        ),
        (Some(n), None) => format!("The launcher now uses the PenguinScreen2 folder {}.", n.display()),
        (None, _) => "The launcher could not work out your usual PenguinScreen2 folder; the texture pack stays where it is.".to_string(),
    })
}

/// Keep (or clear) the sentence saying why the pack has not moved into the
/// player's folder, for the window to show.
pub fn set_move_problem(emulator_data: &Path, problem: Option<String>) -> crate::Result<()> {
    let mut record = read_chosen(emulator_data);
    if record.move_problem != problem {
        record.move_problem = problem;
        write_chosen(emulator_data, &record)?;
    }
    Ok(())
}

/// Where the pack for `serial` sits while it is not yet in the player's own
/// PenguinScreen2 folder, and that folder: `Some((now, wanted))` when a pack
/// waits to move ([`crate::mods::penguinscreen2::move_to_own_folder`] runs
/// at Play), `None` when it is in place, there is none, or the player's folder
/// is not known.
pub fn pack_waiting(emulator_data: &Path, serial: &str) -> Option<(PathBuf, PathBuf)> {
    let wanted = own_textures_root(emulator_data)?.join(serial);
    let now = crate::mods::penguinscreen2::serial_textures_dir(emulator_data, serial);
    (!same_folder(&now, &wanted) && crate::mods::penguinscreen2::holds_pack(&now)).then_some((now, wanted))
}

/// Forget the earlier folder once the pack has moved from it.
pub fn clear_previous(emulator_data: &Path) -> crate::Result<()> {
    let mut record = read_chosen(emulator_data);
    let had = record.previous.take().is_some();
    if record.previous_textures.take().is_some() || had {
        write_chosen(emulator_data, &record)?;
    }
    Ok(())
}

/// Whether two paths name one folder: compared in their resolved form when
/// both exist (so `\\?\V:\x` and `V:\x`, or a link and its target, are one
/// folder), else as written.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    if crate::mods::penguinscreen2::seeded("spelling-differs") {
        return a == b;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn same_folder_opt(a: Option<&Path>, b: Option<&Path>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_folder(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// Whether a folder exists and holds anything.
pub(crate) fn holds_anything(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut e| e.next().is_some())
}

#[cfg(all(not(test), windows))]
fn default_data_root() -> Option<PathBuf> {
    documents_folder().map(|d| d.join("PenguinScreen2"))
}

#[cfg(all(not(test), target_os = "macos"))]
fn default_data_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from)?;
    Some(home.join("Library").join("Application Support").join("PenguinScreen2"))
}

#[cfg(all(not(test), unix, not(target_os = "macos")))]
fn default_data_root() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    linux_data_root(var("XDG_CONFIG_HOME"), var("HOME"))
}

/// PenguinScreen2's Linux rule: `$XDG_CONFIG_HOME/PenguinScreen2` when that
/// is absolute, else `$HOME/.config/PenguinScreen2`.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub(crate) fn linux_data_root(xdg_config_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    match xdg_config_home {
        Some(x) if x.is_absolute() => Some(x.join("PenguinScreen2")),
        _ => home.map(|h| h.join(".config").join("PenguinScreen2")),
    }
}

/// The Documents known folder, as PenguinScreen2 asks for it
/// (`SHGetKnownFolderPath(FOLDERID_Documents)`).
#[cfg(all(not(test), windows))]
#[allow(unsafe_code)]
fn documents_folder() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};
    let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the out pointer is valid; on success the string the shell
    // allocated is read up to its terminating zero and freed once.
    unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut raw);
        if hr < 0 || raw.is_null() {
            if !raw.is_null() {
                CoTaskMemFree(raw as *const core::ffi::c_void);
            }
            return None;
        }
        let mut len = 0usize;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let path = std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, len));
        CoTaskMemFree(raw as *const core::ffi::c_void);
        if len == 0 {
            None
        } else {
            Some(PathBuf::from(path))
        }
    }
}

/// A folder key of the player's own settings file, as PenguinScreen2 reads it:
/// the value when absolute, else the value under the data folder; the default
/// name under the data folder when the key is missing or empty. The settings
/// file is only read.
fn own_folder(data_root: &Path, key: &str, default: &str) -> PathBuf {
    let ini = data_root.join("inis").join("PenguinScreen2.ini");
    let value = std::fs::read_to_string(&ini)
        .ok()
        .and_then(|text| crate::ini::IniDocument::parse(&text).get("Folders", key).map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty());
    match value {
        Some(v) if Path::new(&v).is_absolute() => PathBuf::from(v),
        Some(v) => data_root.join(v),
        None => data_root.join(default),
    }
}

/// The textures folder of a PenguinScreen2 data folder (`[Folders] Textures`,
/// default `textures`).
pub fn textures_root_of(data_root: &Path) -> PathBuf {
    own_folder(data_root, "Textures", "textures")
}

/// The textures folder the texture pack goes in: the one the player chose for
/// it ([`choose_textures`]), else their PenguinScreen2's own
/// ([`penguinscreen2_textures_root`]); `None` when neither is known.
pub fn own_textures_root(emulator_data: &Path) -> Option<PathBuf> {
    if !crate::mods::penguinscreen2::seeded("textures-ignored") {
        if let Some(chosen) = read_chosen(emulator_data).textures {
            return Some(chosen);
        }
    }
    penguinscreen2_textures_root(emulator_data)
}

/// The player's own PenguinScreen2 textures folder, the one PenguinScreen2
/// opened from its own shortcut loads from (`[Folders] Textures`, default
/// `textures`), or `None` when their data folder is not known.
pub fn penguinscreen2_textures_root(emulator_data: &Path) -> Option<PathBuf> {
    own_data_root(emulator_data).map(|root| textures_root_of(&root))
}

/// The player's own vr-mods user folder (`[Folders] VRMods`, default
/// `vrmods`), or `None` when their data folder is not known.
pub fn own_vrmods_root(emulator_data: &Path) -> Option<PathBuf> {
    own_data_root(emulator_data).map(|root| own_folder(&root, "VRMods", "vrmods"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_linux_folder_follows_penguinscreen2s_rule() {
        let got = linux_data_root(Some(PathBuf::from("/x/conf")), Some(PathBuf::from("/nonexistent-home")));
        assert_eq!(got, Some(PathBuf::from("/x/conf/PenguinScreen2")));
        // A relative XDG_CONFIG_HOME is ignored, as PenguinScreen2 ignores it.
        let got = linux_data_root(Some(PathBuf::from("rel")), Some(PathBuf::from("/nonexistent-home")));
        assert_eq!(got, Some(PathBuf::from("/nonexistent-home/.config/PenguinScreen2")));
        assert_eq!(linux_data_root(None, None), None);
    }

    #[test]
    fn the_players_folder_keys_are_followed_and_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("PenguinScreen2");
        set_own_root_for_test(Some(root.clone()));
        let emu = dir.path().join("launcher").join("PenguinScreen2");
        // No settings file: the default names under the data folder.
        assert_eq!(own_textures_root(&emu), Some(root.join("textures")));
        assert_eq!(own_vrmods_root(&emu), Some(root.join("vrmods")));
        // Relative and absolute keys, as PenguinScreen2 reads them.
        let inis = root.join("inis");
        std::fs::create_dir_all(&inis).unwrap();
        let elsewhere = dir.path().join("big-disk").join("tex");
        let text = format!("[Folders]\nTextures = {}\nVRMods = my-mods\n", elsewhere.display());
        std::fs::write(inis.join("PenguinScreen2.ini"), &text).unwrap();
        assert_eq!(own_textures_root(&emu), Some(elsewhere));
        assert_eq!(own_vrmods_root(&emu), Some(root.join("my-mods")));
        assert_eq!(std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap(), text, "only read");
        // Not known: nothing.
        set_own_root_for_test(None);
        assert_eq!(own_textures_root(&emu), None);
        assert_eq!(own_vrmods_root(&emu), None);
    }
}
