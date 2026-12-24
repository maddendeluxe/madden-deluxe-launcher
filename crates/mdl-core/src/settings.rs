//! Preferences a player can change whenever they like.
//!
//! Separate from [`crate::onboarding`] on purpose, and the distinction is the
//! whole reason this module exists.
//!
//! The onboarding journal is a RECORD OF WHAT HAPPENED during first run. It is
//! append-only, it latches once, and after that latch nothing is written to it
//! ever again: a journal that could still change would stop being evidence that
//! an irreversible step ran. That property is load-bearing and is pinned by a
//! test asserting the file is byte-identical after every refused write.
//!
//! But some of what first run asks is a PREFERENCE, not a historical fact.
//! Button art is the clear case: it is asked once because a new player needs an
//! answer before they play, and it has to stay changeable forever afterwards.
//! Reading it back out of the journal would have meant either re-walking a nine
//! stage wizard to change an icon set, or reopening the journal for writes and
//! losing the property that makes it evidence.
//!
//! So first run SEEDS this file and this file is the authority from then on.
//!
//! What belongs here: anything a settings screen would offer. What does not:
//! anything whose value is a claim about the past, such as which stages ran,
//! how many bytes a migration copied, or that preparation finished.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::{DataDir, Platform};
use crate::{Error, Result};

/// The error every refusal here uses.
///
/// Each module keeps its own rather than sharing one, so a message can say what
/// it means in the vocabulary of the thing that refused.
fn invalid(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, message))
}

/// The schema every settings file is written as.
///
/// `mdl.*`, like the launcher's other Madden-era stores (for example
/// `mdl.ps2.pack-mods.v1`).
const SETTINGS_SCHEMA: &str = "mdl.settings.v1";
const SETTINGS_FILE: &str = "settings.json";

/// Where the settings file lives.
pub fn settings_path(platform: &Platform) -> Result<PathBuf> {
    Ok(platform
        .paths
        .data_root()?
        .join(DataDir::Config.relative())
        .join(SETTINGS_FILE))
}

/// The preferences, as stored.
///
/// Every field is optional and absent means "never set". That is not the same
/// as a default: the launcher can then tell the difference between a player who
/// chose Xbox and a player who has never been asked, and only the second one
/// gets asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub schema: String,
    /// Whether ordinary updates are applied without asking. First run seeds
    /// it; this is what a launch reads, so it can be changed afterwards
    /// without re-walking the wizard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_updates: Option<bool>,

    // The three paths a person can override, kept HERE rather than in the
    // window alone. They used to live only in the interface's own storage,
    // which the core cannot read, so a Play shortcut resolved a different
    // emulator from the one the Play button used and nothing said so. Absent
    // means "find it", which is the normal state and the shipped one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_exe: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_dir: Option<PathBuf>,
    /// The texture downloader application, which the launcher only starts as
    /// its own program (a PlayStation 2 game's textures come from it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_downloader: Option<PathBuf>,
    /// The JSGME mods the player turned on, by the name of each mod's folder
    /// in the pack's `MODS/` folder
    /// ([`crate::mods::penguinscreen2::mods_root`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texture_mods: Vec<String>,
    /// The JSGME `MODS/` folder, named outright (`mdlctl textures use
    /// --mods-dir`; the window never sets it). Unset: the one the texture
    /// downloader keeps beside the pack in use, `<serial>/<pack base>/MODS`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_mods_dir: Option<PathBuf>,
    /// Which texture pack (by base name) each kept Deluxe version uses, by
    /// version. A version not listed uses `madden09deluxe-<version slug>`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub texture_packs: std::collections::BTreeMap<String, String>,
    /// The graphics set the player chose in Settings, by name
    /// ([`crate::graphics::Preset::id`]). Unset, or a name this launcher does
    /// not know: the default set ([`crate::graphics::DEFAULT`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics: Option<String>,
    /// Whether texture updates (and moving a pack to another Deluxe version)
    /// run by themselves in the background. `None` (never chosen) is yes. A
    /// first install is always offered first, whatever this says: it is about
    /// 3 GB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_texture_updates: Option<bool>,
}

/// One of the three overridable paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSetting {
    Runtime,
    Game,
    UserDir,
}

/// Record, or clear, one path a person set.
///
/// An empty string clears it, because "find it yourself" has to be
/// expressible: a box emptied in the interface must not leave the old value
/// behind on disk.
pub fn set_path(path: &Path, which: PathSetting, value: &str) -> Result<Option<PathBuf>> {
    let mut settings = Settings::load(path)?;
    let cleaned = value.trim();
    let next = if cleaned.is_empty() {
        None
    } else {
        Some(crate::session::user_path(cleaned))
    };
    match which {
        PathSetting::Runtime => settings.runtime_exe = next.clone(),
        PathSetting::Game => settings.game_path = next.clone(),
        PathSetting::UserDir => settings.user_dir = next.clone(),
    }
    settings.save(path)?;
    Ok(next)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SETTINGS_SCHEMA.to_string(),
            automatic_updates: None,
            runtime_exe: None,
            game_path: None,
            user_dir: None,
            texture_downloader: None,
            texture_mods: Vec::new(),
            texture_mods_dir: None,
            texture_packs: Default::default(),
            graphics: None,
            automatic_texture_updates: None,
        }
    }
}

impl Settings {
    /// Read the settings, or empty ones when there is no file yet.
    ///
    /// A missing file is the normal state before first run and is not an error.
    /// A file that cannot be parsed IS an error rather than a silent reset: a
    /// player who set something and had it quietly forgotten would have no way
    /// to know why the game looks different.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = match std::fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(Error::Io {
                    path: path.to_path_buf(),
                    source,
                })
            }
        };
        let settings: Settings = serde_json::from_slice(&raw).map_err(|e| {
            invalid(format!(
                "{} is not a readable {SETTINGS_SCHEMA} file: {e}. Nothing was \
                 changed. Delete it to start from defaults, which loses only \
                 the preferences it held.",
                path.display()
            ))
        })?;
        if settings.schema != SETTINGS_SCHEMA {
            return Err(invalid(format!(
                "{} is schema {}, and this launcher reads {SETTINGS_SCHEMA}.",
                path.display(),
                settings.schema
            )));
        }
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| invalid(format!("could not encode the settings: {e}")))?;
        write_replacing(path, &bytes)
    }
}

/// Write `bytes` to `path` so that a reader finds either the whole old file or
/// the whole new one, never part of either.
///
/// The bytes go to a new file in the same folder, which is flushed and then
/// renamed over `path`. Each save has its own temporary name, so two saves at
/// the same moment each rename a complete file and the last one wins. A save
/// that fails part way (a full disk) leaves `path` as it was. Writing in place
/// instead, as this did before, emptied the file first, and a failed or
/// concurrent save lost every setting.
///
/// The one exception: a folder that does not allow a new file while the file
/// itself is writable. There the temporary file cannot be created, and the
/// save writes in place as it always did, rather than refusing.
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<()> {
    let io = |source: std::io::Error| Error::Io {
        path: path.to_path_buf(),
        source,
    };
    match write_temp_beside(path, bytes) {
        Ok(temp) => rename_replacing(&temp, path).map_err(|source| {
            let _ = std::fs::remove_file(&temp);
            io(source)
        }),
        Err(TempFile::NotCreated(e)) => {
            tracing::warn!(
                "settings: no temporary file could be made beside {} ({e}); writing it in place",
                path.display()
            );
            std::fs::write(path, bytes).map_err(io)
        }
        Err(TempFile::NotWritten(source)) => Err(io(source)),
    }
}

/// How many times a save's rename is tried on Windows, and the pause between
/// tries: 5 tries over 400 ms.
const RENAME_TRIES: u32 = 5;
const RENAME_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// Rename the save's temporary file over the settings file. On Windows the
/// rename fails while another program (a virus scan, an editor, the
/// emulator reading its own file) holds the target open without delete
/// sharing; that clears in moments, so a sharing or access error is tried
/// again, [`RENAME_TRIES`] times in all, before the error is returned.
fn rename_replacing(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_with_retry(from, to, RENAME_TRIES, RENAME_PAUSE, |e| cfg!(windows) && is_sharing_error(e), |a, b| {
        std::fs::rename(a, b)
    })
}

/// A Windows error a held file gives: access denied (5), a sharing violation
/// (32) or a lock violation (33).
fn is_sharing_error(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// `rename`, tried up to `tries` times while `again` says its error may clear,
/// with `pause` between tries; any other error, or the last one, is returned.
fn rename_with_retry(
    from: &Path,
    to: &Path,
    tries: u32,
    pause: std::time::Duration,
    again: impl Fn(&std::io::Error) -> bool,
    mut rename: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut left = tries.max(1);
    loop {
        match rename(from, to) {
            Err(e) if left > 1 && again(&e) => {
                left -= 1;
                std::thread::sleep(pause);
            }
            done => return done,
        }
    }
}

/// Why [`write_temp_beside`] gave no file.
enum TempFile {
    /// It could not be created, so nothing was written.
    NotCreated(std::io::Error),
    /// It was created and the write failed; it has been removed.
    NotWritten(std::io::Error),
}

/// Write `bytes` to a new, uniquely named file beside `target` and flush it.
fn write_temp_beside(target: &Path, bytes: &[u8]) -> std::result::Result<PathBuf, TempFile> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| SETTINGS_FILE.to_string());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = target.with_file_name(format!(
        ".{name}.{}.{nanos}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(TempFile::NotCreated)?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return Err(TempFile::NotWritten(e));
    }
    Ok(temp)
}

/// Whether to update without asking: the setting, else first run's answer,
/// else automatic.
///
/// The default when nobody has answered is `true`. First run always asks, so
/// this only applies to an install that predates the question.
pub fn automatic_updates(settings_file: &Path, from_first_run: Option<bool>) -> Result<bool> {
    Ok(Settings::load(settings_file)?
        .automatic_updates
        .or(from_first_run)
        .unwrap_or(true))
}

/// Whether texture updates run by themselves: the setting, else yes.
pub fn automatic_texture_updates(settings: &Settings) -> bool {
    settings.automatic_texture_updates.unwrap_or(true)
}

/// Record whether texture updates run by themselves.
pub fn set_automatic_texture_updates(path: &Path, automatic: bool) -> Result<()> {
    let mut settings = Settings::load(path)?;
    settings.automatic_texture_updates = Some(automatic);
    settings.save(path)
}

/// Record whether updates are automatic. Returns what it was.
pub fn set_automatic_updates(path: &Path, automatic: bool) -> Result<Option<bool>> {
    let mut settings = Settings::load(path)?;
    let was = settings.automatic_updates;
    settings.automatic_updates = Some(automatic);
    settings.save(path)?;
    Ok(was)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// W3: the save's rename is tried again while its error may clear, at
    /// most the given number of times; any other error is returned at once.
    #[test]
    fn the_rename_is_tried_again_only_while_its_error_may_clear() {
        let (a, b) = (Path::new("a"), Path::new("b"));
        let pause = std::time::Duration::ZERO;
        let mut calls = 0;
        let done = rename_with_retry(a, b, 5, pause, is_sharing_error, |_, _| {
            calls += 1;
            if calls < 3 { Err(std::io::Error::from_raw_os_error(32)) } else { Ok(()) }
        });
        assert!(done.is_ok());
        assert_eq!(calls, 3, "two sharing violations, then the rename");
        let mut calls = 0;
        let done = rename_with_retry(a, b, 5, pause, is_sharing_error, |_, _| {
            calls += 1;
            Err(std::io::Error::from_raw_os_error(5))
        });
        assert_eq!(done.unwrap_err().raw_os_error(), Some(5));
        assert_eq!(calls, 5, "bounded: five tries in all");
        let mut calls = 0;
        let done = rename_with_retry(a, b, 5, pause, is_sharing_error, |_, _| {
            calls += 1;
            Err(std::io::Error::from_raw_os_error(2))
        });
        assert_eq!(done.unwrap_err().raw_os_error(), Some(2));
        assert_eq!(calls, 1, "an error that will not clear is returned at once");
    }

    /// W3 on Windows: a save while another program holds the settings file
    /// open without delete sharing (as a virus scan does) waits for it to
    /// let go, within the retry, instead of failing.
    #[cfg(windows)]
    #[test]
    fn a_save_waits_for_a_program_that_holds_the_file_briefly() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        Settings::default().save(&path).unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE, no FILE_SHARE_DELETE.
        let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(&path).unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(held);
        });
        let mut changed = Settings::default();
        changed.texture_mods_dir = Some(dir.path().join("textures"));
        changed.save(&path).expect("the save waits for the holder within the retry");
        holder.join().unwrap();
        assert_eq!(Settings::load(&path).unwrap().texture_mods_dir, Some(dir.path().join("textures")));
    }

    #[test]
    fn a_missing_file_reads_as_nothing_set() {
        // The normal state before first run. Absent is not an error and is not
        // a default: nothing has been chosen, and the launcher has to be able
        // to tell that from a player choosing Xbox.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings, Settings::default());
        assert!(!path.exists(), "reading must not create the file");
    }

    #[test]
    fn an_unreadable_settings_file_is_an_error_not_a_silent_reset() {
        // A player who set something and had it quietly forgotten would have no
        // way to know why the game looks different. The message says what to do
        // and what it costs.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, b"{ not json").unwrap();

        let err = Settings::load(&path).unwrap_err().to_string();
        assert!(err.contains("Nothing was changed"), "{err}");
        assert!(
            err.contains("Delete it"),
            "the message must say how to recover: {err}"
        );
    }

    #[test]
    fn a_file_from_a_future_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, br#"{"schema":"mdl.settings.v2"}"#).unwrap();
        let err = Settings::load(&path).unwrap_err().to_string();
        assert!(err.contains("mdl.settings.v1"), "{err}");
    }

    #[test]
    fn a_path_can_be_set_cleaned_and_cleared_again() {
        // The box in the interface is a person typing, so Explorer's quotes
        // come with it, and emptying the box has to mean "find it yourself"
        // rather than leaving the old value on disk.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);

        let got = set_path(&path, PathSetting::Runtime, "  \"C:\\rt\\pscreen2-qt.exe\"  ").unwrap();
        assert_eq!(got, Some(PathBuf::from("C:\\rt\\pscreen2-qt.exe")));
        assert_eq!(Settings::load(&path).unwrap().runtime_exe, got);

        set_path(&path, PathSetting::Game, "C:\\g\\Madden09Deluxe.iso").unwrap();
        set_path(&path, PathSetting::UserDir, "C:\\u").unwrap();
        let all = Settings::load(&path).unwrap();
        assert_eq!(all.game_path, Some(PathBuf::from("C:\\g\\Madden09Deluxe.iso")));
        assert_eq!(all.user_dir, Some(PathBuf::from("C:\\u")));

        assert_eq!(set_path(&path, PathSetting::Runtime, "   ").unwrap(), None);
        let after = Settings::load(&path).unwrap();
        assert_eq!(after.runtime_exe, None, "an emptied box must clear it");
        assert_eq!(after.game_path, Some(PathBuf::from("C:\\g\\Madden09Deluxe.iso")), "and leave the others alone");
        set_path(&path, PathSetting::UserDir, "").unwrap();
        let cleared = Settings::load(&path).unwrap();
        assert_eq!(cleared.user_dir, None);
        assert_eq!(cleared.game_path, Some(PathBuf::from("C:\\g\\Madden09Deluxe.iso")));
    }

    #[test]
    fn texture_updates_run_by_themselves_unless_the_player_asks_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(automatic_texture_updates(&Settings::load(&path).unwrap()), "never chosen: by themselves");
        set_automatic_texture_updates(&path, false).unwrap();
        assert!(!automatic_texture_updates(&Settings::load(&path).unwrap()));
        set_automatic_texture_updates(&path, true).unwrap();
        assert!(automatic_texture_updates(&Settings::load(&path).unwrap()));
    }

    #[test]
    fn automatic_updates_prefers_the_setting_then_first_run_then_yes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);

        // Nobody has answered anywhere: automatic, deliberately.
        assert!(automatic_updates(&path, None).unwrap());
        // First run said no and nothing has overridden it.
        assert!(!automatic_updates(&path, Some(false)).unwrap());
        // The setting wins over first run, which is what makes it changeable.
        assert_eq!(set_automatic_updates(&path, true).unwrap(), None);
        assert!(automatic_updates(&path, Some(false)).unwrap());
        assert_eq!(set_automatic_updates(&path, false).unwrap(), Some(true));
        assert!(!automatic_updates(&path, Some(true)).unwrap());
    }

}
