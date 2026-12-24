//! The Deluxe versions a player keeps, each a disc image and a texture
//! pack, and pruning old ones: the disc and its pack together.
//!
//! Each version the launcher builds from the stock disc is kept in its own
//! file (`<prefix> v<version>.iso` in the versions folder), and each names a
//! texture pack folder (`textures/<serial>/replacements/<base>--v<n>/`,
//! the base from the settings or [`default_pack_base`]). About 2 GB of disc
//! and 3.8 GB of pack each. Pruning a version removes its disc image and the
//! pack it names. It never removes the stock disc, the version being played,
//! or a pack another kept version names, and it always asks first: the CLI
//! prints [`PrunePlan::question`] and changes nothing without `--yes`.
//!
//! It never deletes a file that neither the launcher nor the texture
//! downloader placed. In a pack folder those are the files under
//! `user-customs` (the downloader never places or syncs a path there) that
//! the launcher's record does not list as its own. Beside it, the JSGME
//! `MODS/` folder may hold the player's own mods. The downloader records the
//! files its install put there in [`PACK_MODS_MANIFEST`] (path, size,
//! sha256): since 2026-12-09 (schema v2) every file it put in the side
//! folder; before that (v1) only those under `MODS/`, so with a v1 record
//! everything outside `MODS/` is the player's. Before anything is deleted
//! every entry of the side folder but the downloader's two records (`MODS/`,
//! `alternates/`, the memory card folder, loose files) is moved, as `MODS/`
//! always was, into `textures/<serial>/launcher-kept_<pack folder>/<side
//! folder name>/` under its own name (a folder PenguinScreen2 never loads
//! textures from); the pack folder's user-customs entries go to
//! `launcher-kept_<pack folder>/replacements/`, so the two never meet (a
//! side folder may have its own `replacements/`: JSGME makes one). Every
//! target is checked before anything moves. When the
//! record is usable (see [`TeamMods`]), a prune then deletes, in that moved
//! copy only, each listed file whose size and sha256 still match. Each is opened
//! through folders held open from the kept folder down, never through a
//! link, and hashed through that open handle. To delete it, its name is
//! first renamed to a private name in its held folder; only if what is then
//! at the private name is the file held (device and inode) and still hashes
//! the same is it unlinked, otherwise it is renamed back and kept. On any
//! doubt it is kept (see `held::Held::delete` for what is left open). A folder is removed only when it held a deleted file
//! and is now empty; folders the player made stay. When nothing is left the
//! kept folder is removed again. Without a usable record (none, unreadable,
//! for another install) the whole side folder is kept. The side folder
//! itself, its two records deleted, is removed only once it is empty. The
//! question says what is kept, and names what the side folder holds besides
//! `MODS/`.
//!
//! The pack folder itself is
//! handled the same way. Since 2026-12-10 the downloader records every file
//! its install put there in [`PACK_FOLDER_MANIFEST`] beside the install
//! record (path relative to the pack folder, size, sha256). When that record
//! is usable, each listed file outside user-customs whose size and sha256
//! still match is deleted in place through the same held private-name delete;
//! every other entry outside user-customs (a texture the player dropped in, a
//! team texture the player edited, a link, a name that is not text, a folder
//! the player made) is moved to `launcher-kept_<pack folder>/pack folder/` at
//! its own relative path. With no record (every install before it), or one
//! that cannot be used or is for another install (a sync to another commit or
//! version), the whole pack folder outside user-customs is set aside. The
//! launcher's own records at the pack folder's top and the files its mod
//! apply placed (in user-customs) are deleted, as before; the pack folder is
//! then removed only once it is empty.
//!
//! Deleting the team's files is built for unix and Windows (the Windows `held`
//! is at the end of this file). Elsewhere the record is not used: all is kept.

use std::path::{Path, PathBuf};

use crate::game_import::{version_file, versions_dir, STOCK_VERSION};
use crate::game_profile::GameProfile;
use crate::mods::penguinscreen2::{find_pack_folder, pack_base_for, pack_base_of, pack_side_dir, replacements_dir};

/// The downloader's install record in a pack's side folder; its presence
/// shows the side folder is the downloader's install of that pack.
pub const PACK_INSTALL_RECORD: &str = ".pack-install.json";

/// A pack's side folder (`textures/<serial>/<base>/`: MODS/, alternates/,
/// JSGME, the install record) when the downloader's record is in it.
pub fn pack_side_folder(pack: &Path) -> Option<PathBuf> {
    let side = pack_side_dir(pack.parent()?, &pack_base_of(pack));
    std::fs::symlink_metadata(side.join(PACK_INSTALL_RECORD)).is_ok_and(|m| m.is_file()).then_some(side)
}

/// The downloader's record of the files its install put under `MODS/`, in
/// the side folder beside [`PACK_INSTALL_RECORD`].
pub const PACK_MODS_MANIFEST: &str = ".pack-mods-manifest.json";
/// v1: the record lists only the files under `MODS/` (downloaders before
/// 2026-12-09); everything else in the side folder is the player's.
pub const PACK_MODS_MANIFEST_SCHEMA: &str = "mdl.ps2.pack-mods-manifest.v1";
/// v2: the record lists every file the install put in the side folder.
pub const PACK_SIDE_MANIFEST_SCHEMA: &str = "mdl.ps2.pack-mods-manifest.v2";

#[derive(serde::Deserialize)]
struct ManifestFile {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(serde::Deserialize)]
struct ModsManifest {
    schema: String,
    commit: String,
    version: String,
    files: Vec<ManifestFile>,
}

#[derive(serde::Deserialize)]
struct InstallRecord {
    commit: String,
    version: String,
    /// The release the pack was installed or last synced from (`main`, `v0.6.1-beta`).
    #[serde(default, rename = "gitRef")]
    git_ref: String,
}

/// What the downloader's install record in a side folder says: the commit the
/// pack's files were installed or last synced from, and the release (`gitRef`).
/// `None` when there is no record, or one that cannot be read.
pub fn installed_release(side: &Path) -> Option<(String, String)> {
    let path = side.join(PACK_INSTALL_RECORD);
    if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let record: InstallRecord = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
    Some((record.commit, record.git_ref))
}

/// The downloader's record of the files its install put in the pack folder
/// (`replacements/<base>--v<version>/`), in the side folder beside
/// [`PACK_INSTALL_RECORD`]; paths are relative to the pack folder.
pub const PACK_FOLDER_MANIFEST: &str = ".pack-folder-manifest.json";
pub const PACK_FOLDER_MANIFEST_SCHEMA: &str = "mdl.ps2.pack-folder-manifest.v1";
/// The downloader's records at the top of a side folder: deleted with it,
/// never set aside.
const SIDE_RECORDS: [&str; 3] = [PACK_INSTALL_RECORD, PACK_MODS_MANIFEST, PACK_FOLDER_MANIFEST];

/// Why a pack folder is set aside whole (outside user-customs).
pub const PACK_NO_RECORD: &str = "no record of the Deluxe team's texture files";
pub const PACK_RECORD_UNUSABLE: &str = "the record of the Deluxe team's texture files cannot be used";
pub const PACK_RECORD_OTHER_INSTALL: &str =
    "the record of the Deluxe team's texture files is for another install, such as one the downloader synced since";

/// Why a pack's whole `MODS/` folder is kept, the way it always was.
pub const MODS_NO_RECORD: &str = "no record of the Deluxe team's mod files";
pub const MODS_RECORD_UNUSABLE: &str = "the record of the Deluxe team's mod files cannot be used";
pub const MODS_RECORD_OTHER_INSTALL: &str = "the record of the Deluxe team's mod files is for another install";
/// Off unix and Windows the team's files are never deleted.
pub const MODS_NOT_ON_THIS_SYSTEM: &str = "deleting the Deluxe team's mod files is not built for this system yet";

/// A regular file at `relative` under `root`, reached without passing
/// through a link: every folder on the way is checked, so a link can never
/// lead a delete out of `root`.
#[cfg(any(unix, windows))]
fn file_inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    let parts: Vec<&str> = relative.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        path.push(part);
        let meta = std::fs::symlink_metadata(&path).ok()?;
        let last = i + 1 == parts.len();
        if (last && !meta.is_file()) || (!last && !meta.is_dir()) {
            return None;
        }
    }
    Some(path)
}

/// A manifest path that stays inside the side folder's `MODS/`.
#[cfg(any(unix, windows))]
fn safe_manifest_path(path: &str) -> bool {
    path.strip_prefix("MODS/").is_some()
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A v2 manifest path: a plain relative path inside the side folder, never
/// one of the downloader's own `.pack-*` records at its top (in any case).
#[cfg(any(unix, windows))]
fn safe_side_path(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        && !path.split('/').next().is_some_and(is_record_name)
}

/// One of the downloader's own names at the top of the side folder.
#[cfg(any(unix, windows))]
fn is_record_name(name: &str) -> bool {
    name.get(..6).is_some_and(|p| p.eq_ignore_ascii_case(".pack-"))
}

/// Why an entry of a pack or side folder stays where it is, never followed
/// into, moved or deleted by its name: on Windows a link of any kind (a reparse point, or a
/// path the system resolves to somewhere else, as Wine and Proton do with a
/// host symlink), a file another program has open so it cannot be moved, and
/// a name Windows' path rules read another way. Off Windows: never (the unix
/// prune moves a link as a link and has no such names).
#[cfg(windows)]
fn left_in_place(path: &Path) -> Option<&'static str> {
    held::left_in_place(path)
}

#[cfg(not(windows))]
fn left_in_place(_path: &Path) -> Option<&'static str> {
    None
}

// What a Windows prune kept in place while it ran, for [`PruneReport::notes`].
#[cfg(windows)]
thread_local! {
    static NOTES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(windows)]
fn note(line: String) {
    NOTES.with(|n| n.borrow_mut().push(line));
}

/// The note for an entry a Windows prune left where it is.
#[cfg(windows)]
fn stays_note(path: &Path, why: &str) -> String {
    format!("Left where it is, not moved or removed: {} ({why}).", path.display())
}

/// A listed file held open: "the file hashed is the file deleted".
#[cfg(unix)]
mod held {
    use rustix::fs::{fstat, openat, statat, unlinkat, AtFlags, Mode, OFlags, Stat, CWD};
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::Path;

    /// `dirs[0]` is the root, `dirs[i + 1]` the folder `parts[i]` inside
    /// `dirs[i]`; the last part is the file's own name, held as `file`.
    pub(super) struct Held {
        dirs: Vec<OwnedFd>,
        parts: Vec<String>,
        file: std::fs::File,
        /// The size and sha256 the file had when it was hashed.
        hashed: Option<(u64, String)>,
    }

    fn same(a: &Stat, b: &Stat) -> bool {
        a.st_dev == b.st_dev && a.st_ino == b.st_ino
    }

    /// Rename `from` to `to` in the folder `dir`, never over a name that is
    /// there (`RENAME_NOREPLACE`). Where the system has no such rename the
    /// call fails, and the caller keeps the file.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    fn rename_noreplace(dir: impl AsFd, from: &str, to: &str) -> rustix::io::Result<()> {
        rustix::fs::renameat_with(&dir, from, &dir, to, rustix::fs::RenameFlags::NOREPLACE)
    }

    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    fn rename_noreplace(_dir: impl AsFd, _from: &str, _to: &str) -> rustix::io::Result<()> {
        Err(rustix::io::Errno::NOSYS)
    }

    /// A name for the file while it is checked, in its own folder, that no
    /// other program is expected to use.
    fn private_name() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        format!(".mdl-prune-{}-{}-{nanos:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
    }

    /// Open `relative` (a name, after any folders) under `root`: each
    /// folder opened in the one before with no link followed (`O_NOFOLLOW`,
    /// `O_DIRECTORY`), the file too (`O_NOFOLLOW`, and `O_NONBLOCK` so a
    /// pipe put there cannot hang it), and it must be a regular file.
    pub(super) fn open(root: &Path, relative: &str) -> Option<Held> {
        let parts: Vec<String> = relative.split('/').map(str::to_string).collect();
        let (name, folders) = parts.split_last()?;
        let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut dirs = vec![openat(CWD, root, dir_flags, Mode::empty()).ok()?];
        for part in folders {
            let next = openat(dirs.last()?, part.as_str(), dir_flags, Mode::empty()).ok()?;
            dirs.push(next);
        }
        let file_flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let fd = openat(dirs.last()?, name.as_str(), file_flags, Mode::empty()).ok()?;
        let file = std::fs::File::from(fd);
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        Some(Held { dirs, parts, file, hashed: None })
    }

    impl Held {
        /// Hold the record's size and sha256 as the ones to match, without
        /// reading the file: [`Held::delete`] hashes it once, at its private
        /// name, against these.
        pub(super) fn expecting(mut self, size: u64, sha256: &str) -> Self {
            self.hashed = Some((size, sha256.to_ascii_lowercase()));
            self
        }

        /// The held file's size now, from its handle (no read).
        pub(super) fn size(&self) -> Option<u64> {
            self.file.metadata().ok().map(|m| m.len())
        }

        /// Size and sha256 of the held file, read through its handle from
        /// the start; the first result is kept for [`Held::delete`].
        pub(super) fn sha256(&mut self) -> Option<(u64, String)> {
            use sha2::{Digest, Sha256};
            use std::io::Seek;
            #[cfg(test)]
            super::HASH_READS.with(|c| c.set(c.get() + 1));
            self.file.seek(std::io::SeekFrom::Start(0)).ok()?;
            let mut hash = Sha256::new();
            let size = std::io::copy(&mut self.file, &mut hash).ok()?;
            let sum = (size, hex::encode(hash.finalize()));
            self.hashed.get_or_insert_with(|| sum.clone());
            Some(sum)
        }

        /// Whether every name on the path, from the root down, still names
        /// the folder or the file held open (device and inode, no link
        /// followed). `upto` is how many names to check from the top.
        fn still_there(&self, upto: usize) -> bool {
            for (i, part) in self.parts.iter().enumerate().take(upto) {
                let now = statat(&self.dirs[i], part.as_str(), AtFlags::SYMLINK_NOFOLLOW);
                let was = if i + 1 < self.parts.len() { fstat(&self.dirs[i + 1]) } else { fstat(&self.file) };
                match (now, was) {
                    (Ok(now), Ok(was)) if same(&now, &was) => {}
                    _ => return false,
                }
            }
            true
        }

        /// Delete the held file, only when every folder on its path still
        /// names what is held and the file is still the one hashed:
        /// Ok(false), and nothing deleted, otherwise. Then each folder on its
        /// path (never the first, the top folder such as `MODS`) that is now empty, from the file
        /// up, stopping at the first that is not.
        ///
        /// The file is not unlinked by its name: a check of the name and an
        /// unlink of the name are two calls, and another program could
        /// rename its own file over the name between them. Instead the name is first renamed to a private name in
        /// the held folder (no-replace); whatever was at the name is now at
        /// the private name, and only that is checked (device and inode
        /// against the held handle, then size and sha256 again through the
        /// handle) and unlinked. Anything else found there is renamed back
        /// (no-replace) and kept; if the name was taken again meanwhile it
        /// stays, kept, at the private name in the kept folder.
        ///
        /// What is left open (no unlink-if-inode call exists on Linux): a
        /// program that already had the file open can still write into it
        /// between the second hash and the unlink, and its bytes go with
        /// the file; and a program that renames something over the private
        /// name itself between its check and its unlink (it would have to
        /// guess the name) loses that.
        pub(super) fn delete(mut self) -> std::io::Result<bool> {
            let folders = self.parts.len() - 1;
            if !self.still_there(folders) {
                return Ok(false);
            }
            let Some(hashed) = self.hashed.clone() else { return Ok(false) };
            let name = self.parts.last().expect("a name").clone();
            let private = private_name();
            if rename_noreplace(self.dirs.last().expect("a folder"), &name, &private).is_err() {
                // Gone, or the name is taken, or no such rename here: keep.
                return Ok(false);
            }
            let dir = self.dirs.last().expect("a folder");
            let held = fstat(&self.file);
            let moved = statat(dir, private.as_str(), AtFlags::SYMLINK_NOFOLLOW);
            let ours = matches!((&moved, &held), (Ok(m), Ok(h)) if same(m, h));
            if !ours || self.sha256().as_ref() != Some(&hashed) {
                let dir = self.dirs.last().expect("a folder");
                let _ = rename_noreplace(dir, &private, &name);
                return Ok(false);
            }
            let dir = self.dirs.last().expect("a folder");
            if let Err(e) = unlinkat(dir, private.as_str(), AtFlags::empty()) {
                let _ = rename_noreplace(dir, &private, &name);
                return Err(e.into());
            }
            for i in (1..self.parts.len() - 1).rev() {
                let now = statat(&self.dirs[i], self.parts[i].as_str(), AtFlags::SYMLINK_NOFOLLOW);
                let held = fstat(&self.dirs[i + 1]);
                let gone = match (now, held) {
                    (Ok(now), Ok(held)) if same(&now, &held) => unlinkat(&self.dirs[i], self.parts[i].as_str(), AtFlags::REMOVEDIR).is_ok(),
                    _ => false,
                };
                if !gone {
                    break;
                }
            }
            Ok(true)
        }
    }
}

/// Whether the file at `relative` under `root` is still the one the
/// manifest lists: a regular file reached without a link, same size, same
/// sha256, hashed through the open file. Returns it, held open.
#[cfg(any(unix, windows))]
fn unchanged(root: &Path, relative: &str, size: u64, sha256: &str) -> Option<held::Held> {
    file_inside(root, relative)?;
    let mut held = held::open(root, relative)?;
    let (n, hex) = held.sha256()?;
    (n == size && hex.eq_ignore_ascii_case(sha256)).then_some(held)
}

/// One rule for a recorded name, shared by the question and the delete: a recorded path stands for the
/// file the system opens for it, and that file is named by the path the disk
/// spells. On Windows the open matches names without case, as NTFS does for
/// every program, so `teams/case.png` in the record opens `teams/CASE.PNG`,
/// and the question counts, the walk skips and the delete opens
/// `teams/CASE.PNG`, once. Elsewhere names are exact and this is the path as
/// recorded.
#[cfg(windows)]
fn disk_path(h: &held::Held, relative: &str) -> String {
    if crate::mods::penguinscreen2::seeded("win-prune-record-spelling") {
        return relative.to_string();
    }
    h.disk().to_string()
}

#[cfg(unix)]
fn disk_path(_h: &held::Held, relative: &str) -> String {
    relative.to_string()
}

/// Windows: a team file with the read-only attribute is never deleted (the
/// held delete is never forced), so the question counts it among what is
/// kept, not among what is deleted.
#[cfg(windows)]
fn kept_read_only(h: &held::Held) -> bool {
    h.read_only() && !crate::mods::penguinscreen2::seeded("win-prune-count-read-only")
}

#[cfg(unix)]
fn kept_read_only(_h: &held::Held) -> bool {
    false
}

/// Test seam: how many times a held file was hashed (read whole).
#[cfg(all(test, any(unix, windows)))]
thread_local! {
    static HASH_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test seam (Windows held): runs just after a held file is renamed to its
/// private name, with the file's own path.
#[cfg(all(test, windows))]
thread_local! {
    static AFTER_PRIVATE_RENAME: std::cell::RefCell<Option<Box<dyn FnMut(&Path)>>> = const { std::cell::RefCell::new(None) };
}

/// Test seam: runs between the hash and the delete of each team file.
#[cfg(all(test, any(unix, windows)))]
thread_local! {
    static BETWEEN_HASH_AND_DELETE: std::cell::RefCell<Option<Box<dyn FnMut(&Path, &str)>>> = const { std::cell::RefCell::new(None) };
}

/// Delete, under `root` (the kept folder holding what was moved from the
/// side folder), each of the team's files that is still unchanged; returns
/// the bytes freed.
#[cfg(any(unix, windows))]
fn delete_team_files(root: &Path, t: &TeamMods) -> Result<u64> {
    delete_listed(root, &t.files)
}

/// Delete, under `root`, each listed file (relative, size, sha256) that is
/// still unchanged, through the held private-name delete; returns the bytes
/// freed.
///
/// Each file is opened and held here but not hashed: [`held::Held::delete`] hashes it once, through the
/// same handle, after it is at its private name, and deletes it only if
/// that hash is the record's. A hash here too was a second read of every
/// file in the delete step that decided nothing the later one does not: it
/// was compared with the same record value, and anything that changed the
/// file after it was caught only by the later one (a2). The question's own
/// pass (in [`team_mods`] and [`pack_team`]) stays: it decides what the
/// question counts. A file whose size is not the record's is never renamed.
#[cfg(any(unix, windows))]
fn delete_listed(root: &Path, listed: &[(String, u64, String)]) -> Result<u64> {
    let mut freed = 0;
    for (relative, size, sha256) in listed {
        if file_inside(root, relative).is_none() {
            continue;
        }
        let Some(held) = held::open(root, relative) else { continue };
        if held.size() != Some(*size) {
            continue;
        }
        let held = held.expecting(*size, sha256);
        #[cfg(test)]
        BETWEEN_HASH_AND_DELETE.with(|h| {
            if let Some(hook) = h.borrow_mut().as_mut() {
                hook(root, relative.as_str())
            }
        });
        let path = root.join(relative);
        // Windows: a delete the system refuses keeps the file and the prune
        // goes on.
        #[cfg(windows)]
        let deleted = held.delete().unwrap_or_else(|e| {
            note(format!("Left where it is, not deleted: {} (the delete was refused: {e}).", path.display()));
            false
        });
        #[cfg(not(windows))]
        let deleted = held.delete().map_err(|e| io(&path, e))?;
        if deleted {
            freed += *size;
        }
    }
    Ok(freed)
}

/// Off unix and Windows nothing is deleted from the side folder: [`team_mods`]
/// never gives a usable record there, so this is never reached.
#[cfg(not(any(unix, windows)))]
fn delete_team_files(_root: &Path, _t: &TeamMods) -> Result<u64> {
    Ok(0)
}

#[cfg(not(any(unix, windows)))]
fn delete_listed(_root: &Path, _listed: &[(String, u64, String)]) -> Result<u64> {
    Ok(0)
}

/// The Deluxe team's files in a pack folder by the downloader's
/// [`PACK_FOLDER_MANIFEST`]: each listed file outside user-customs that is
/// still unchanged, relative to the pack folder, with its size and sha256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackTeam {
    pub files: Vec<(String, u64, String)>,
    pub bytes: u64,
    /// Windows: listed files still unchanged but read-only, so kept (set
    /// aside with the player's); 0 elsewhere.
    pub read_only: usize,
}

/// The team's files in `pack` by the record in `side`, or why the whole pack
/// folder (outside user-customs) is set aside: no side folder or record, a
/// record that cannot be read, of another schema, with a path that is not a
/// plain relative path (then none of it is trusted), or for another commit
/// or version than the install record. Off unix and Windows: never usable.
#[cfg(not(any(unix, windows)))]
fn pack_team(_pack: &Path, _side: Option<&Path>) -> std::result::Result<PackTeam, &'static str> {
    Err(MODS_NOT_ON_THIS_SYSTEM)
}

#[cfg(any(unix, windows))]
fn pack_team(pack: &Path, side: Option<&Path>) -> std::result::Result<PackTeam, &'static str> {
    let Some(side) = side else { return Err(PACK_NO_RECORD) };
    let regular = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    let manifest_path = side.join(PACK_FOLDER_MANIFEST);
    if std::fs::symlink_metadata(&manifest_path).is_err() {
        return Err(PACK_NO_RECORD);
    }
    if !std::fs::symlink_metadata(side).is_ok_and(|m| m.is_dir()) || !regular(&manifest_path) || !regular(&side.join(PACK_INSTALL_RECORD)) {
        return Err(PACK_RECORD_UNUSABLE);
    }
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let Some(manifest) = read(&manifest_path).and_then(|t| serde_json::from_str::<ModsManifest>(&t).ok()) else {
        return Err(PACK_RECORD_UNUSABLE);
    };
    let Some(record) = read(&side.join(PACK_INSTALL_RECORD)).and_then(|t| serde_json::from_str::<InstallRecord>(&t).ok()) else {
        return Err(PACK_RECORD_UNUSABLE);
    };
    let hex64 = |s: &str| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    let plain = |p: &str| !p.contains(['\\', ':', '\0']) && p.split('/').all(|part| !part.is_empty() && part != "." && part != "..");
    if manifest.schema != PACK_FOLDER_MANIFEST_SCHEMA || !manifest.files.iter().all(|f| plain(&f.path) && hex64(&f.sha256)) {
        return Err(PACK_RECORD_UNUSABLE);
    }
    if manifest.commit.is_empty() || !manifest.commit.eq_ignore_ascii_case(&record.commit) || manifest.version != record.version {
        return Err(PACK_RECORD_OTHER_INSTALL);
    }
    let mut files: Vec<(String, u64, String)> = Vec::new();
    let mut listed: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut bytes = 0;
    let mut read_only = 0;
    for f in manifest.files {
        // user-customs (and MODS, JSGME) is the player's by its own rule.
        if f.path.split('/').any(|part| users_folder(std::ffi::OsStr::new(part))) {
            continue;
        }
        // A team file a mod hid (the launcher's own hide rule, a `-` in
        // front of its name) is still the team's when its bytes are the
        // record's: under either
        // name it is deleted, and a changed one is still set aside.
        let hidden = crate::mods::penguinscreen2::hidden_path(&f.path);
        for path in [f.path.clone(), hidden] {
            if listed.contains(&path) {
                continue;
            }
            if let Some(held) = unchanged(pack, &path, f.size, &f.sha256) {
                let path = disk_path(&held, &path);
                let ro = kept_read_only(&held);
                drop(held);
                if listed.contains(&path) {
                    continue;
                }
                listed.insert(path.clone());
                if ro {
                    read_only += 1;
                    continue;
                }
                bytes += f.size;
                files.push((path, f.size, f.sha256.clone()));
            }
        }
    }
    Ok(PackTeam { files, bytes, read_only })
}

/// A file only the launcher writes at the top of a pack folder: its mods
/// record, its copy and their temporary names, and an earlier build's marker.
fn launcher_own(name: &std::ffi::OsStr) -> bool {
    use crate::mods::penguinscreen2 as ps2;
    [ps2::MODS_RECORD, ps2::MODS_RECORD_TMP, ps2::MODS_RECORD_COPY, ps2::MODS_RECORD_COPY_TMP, ps2::PLACED_MARKER, ps2::RECORD_TMP]
        .iter()
        .any(|n| name == *n)
}

/// Every entry of a pack folder outside user-customs (and `MODS`, `JSGME`)
/// that is not one of `team` (paths relative to the pack folder) nor the
/// launcher's own record at its top: each file, link (never followed), other
/// non-folder, name that is not text, and empty folder, relative, sorted.
fn pack_leaves(pack: &Path, team: &std::collections::BTreeSet<&str>) -> Vec<PathBuf> {
    pack_walk(pack, team).0
}

/// [`pack_leaves`], and apart from them each entry that stays where it is
/// ([`left_in_place`], with why): never followed into, moved or deleted.
fn pack_walk(pack: &Path, team: &std::collections::BTreeSet<&str>) -> (Vec<PathBuf>, Vec<(PathBuf, &'static str)>) {
    let mut out = Vec::new();
    let mut stays = Vec::new();
    let mut stack = vec![(pack.to_path_buf(), PathBuf::new())];
    while let Some((dir, relative)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut any = false;
        for e in entries.flatten() {
            any = true;
            let name = e.file_name();
            if users_folder(&name) {
                continue;
            }
            let rel = relative.join(&name);
            let kind = e.file_type();
            let own = matches!(&kind, Ok(t) if t.is_file()) && relative.as_os_str().is_empty() && launcher_own(&name);
            let team_file = rel_text(&rel).is_some_and(|r| team.contains(&*r));
            if !own && !team_file {
                if let Some(why) = left_in_place(&e.path()) {
                    stays.push((rel, why));
                    continue;
                }
            }
            match kind {
                Ok(t) if t.is_dir() => stack.push((e.path(), rel)),
                _ if own => {}
                _ if team_file => {}
                _ => out.push(rel),
            }
        }
        if !any && !relative.as_os_str().is_empty() {
            out.push(relative);
        }
    }
    out.sort();
    stays.sort();
    (out, stays)
}

/// After the moves: delete what is left in a pack folder that is the
/// launcher's (the files its mod apply placed and that are still as placed,
/// its records at the top), then each empty folder from the bottom up (never
/// through a link), then the pack folder if that leaves it empty. Returns
/// the bytes freed and whether the pack folder is gone.
///
/// `placed` is [`placed_listed`] read before anything moved: it compares
/// each placed file with its source (the sources are in the side folder the
/// prune has set aside by now) and holds its size and sha256 then. Each is
/// deleted only through [`delete_listed`], which hashes it again at delete
/// time, so a copy edited since is kept.
fn clear_pack(pack: &Path, placed: &[(String, u64, String)]) -> Result<(u64, bool)> {
    let mut freed = 0;
    let mut theirs: Vec<PathBuf> = Vec::new();
    if crate::mods::penguinscreen2::seeded("prune-placed-by-name") {
        theirs.extend(placed.iter().map(|(r, _, _)| pack.join(r)));
    } else {
        freed += delete_listed(pack, placed)?;
    }
    if let Ok(entries) = std::fs::read_dir(pack) {
        theirs.extend(entries.flatten().filter(|e| launcher_own(&e.file_name())).map(|e| e.path()));
    }
    for path in theirs {
        if let Ok(m) = std::fs::symlink_metadata(&path) {
            if m.is_file() {
                // Windows: a file the system resolves elsewhere (a host
                // symlink under Wine) is never deleted by its name.
                #[cfg(windows)]
                if let Some(why) = left_in_place(&path) {
                    note(stays_note(&path, why));
                    continue;
                }
                #[cfg(windows)]
                if let Err(e) = std::fs::remove_file(&path) {
                    note(format!("Left where it is, not removed: {} (it could not be removed: {e}).", path.display()));
                    continue;
                }
                #[cfg(not(windows))]
                std::fs::remove_file(&path).map_err(|e| io(&path, e))?;
                freed += m.len();
            }
        }
    }
    // Folders, deepest first.
    let mut dirs = Vec::new();
    let mut stack = vec![pack.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) && left_in_place(&e.path()).is_none() {
                dirs.push(e.path());
                stack.push(e.path());
            }
        }
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = std::fs::remove_dir(&d);
    }
    Ok((freed, std::fs::remove_dir(pack).is_ok()))
}

/// The Deluxe team's files in a pack's side folder, by the downloader's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMods {
    /// The side folder (`textures/<serial>/<base>/`).
    pub side: PathBuf,
    /// Listed files still unchanged since install, relative to the side
    /// folder, each with its size and sha256: a prune deletes these.
    pub files: Vec<(String, u64, String)>,
    pub bytes: u64,
    /// Everything else in `MODS/` (files, links, anything but a folder): the
    /// player's, kept.
    pub yours: usize,
    /// Empty folders in `MODS/`: the player's, kept.
    pub empty_folders: usize,
    /// The same two counts for the rest of the side folder (its top level,
    /// `alternates/`, the memory card folder, ...), never counting the
    /// downloader's two records.
    pub yours_beside: usize,
    pub empty_folders_beside: usize,
    /// Whether the record covers the whole side folder (v2), or only `MODS/`
    /// (v1: everything beside `MODS/` is then the player's).
    pub whole_side: bool,
    /// Windows: listed files still unchanged but read-only, so kept (among
    /// `yours` / `yours_beside`); 0 elsewhere.
    pub read_only: usize,
}

/// The team's files in `side` by its manifest, or why the whole side folder
/// is kept: the manifest is missing, unreadable, of another schema, for
/// another commit or version than the install record, or names a path
/// outside what its schema covers (then none of it is trusted). Off unix and
/// Windows: never usable.
#[cfg(not(any(unix, windows)))]
fn team_mods(_side: &Path) -> std::result::Result<TeamMods, &'static str> {
    Err(MODS_NOT_ON_THIS_SYSTEM)
}

#[cfg(any(unix, windows))]
fn team_mods(side: &Path) -> std::result::Result<TeamMods, &'static str> {
    let regular = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    let manifest_path = side.join(PACK_MODS_MANIFEST);
    if std::fs::symlink_metadata(&manifest_path).is_err() {
        return Err(MODS_NO_RECORD);
    }
    if !std::fs::symlink_metadata(side).is_ok_and(|m| m.is_dir()) || !regular(&manifest_path) || !regular(&side.join(PACK_INSTALL_RECORD)) {
        return Err(MODS_RECORD_UNUSABLE);
    }
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let Some(manifest) = read(&manifest_path).and_then(|t| serde_json::from_str::<ModsManifest>(&t).ok()) else {
        return Err(MODS_RECORD_UNUSABLE);
    };
    let Some(record) = read(&side.join(PACK_INSTALL_RECORD)).and_then(|t| serde_json::from_str::<InstallRecord>(&t).ok()) else {
        return Err(MODS_RECORD_UNUSABLE);
    };
    let hex64 = |s: &str| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    let whole_side = match manifest.schema.as_str() {
        PACK_MODS_MANIFEST_SCHEMA => false,
        PACK_SIDE_MANIFEST_SCHEMA => true,
        _ => return Err(MODS_RECORD_UNUSABLE),
    };
    let path_ok = |p: &str| if whole_side { safe_side_path(p) } else { safe_manifest_path(p) };
    if !manifest.files.iter().all(|f| path_ok(&f.path) && hex64(&f.sha256)) {
        return Err(MODS_RECORD_UNUSABLE);
    }
    // A pack that ships its own record and manifest could make them agree on
    // the commit; the version must agree too (the downloader also refuses
    // such a pack, and undoes an install whose record it could not write).
    if manifest.commit.is_empty() || !manifest.commit.eq_ignore_ascii_case(&record.commit) || manifest.version != record.version {
        return Err(MODS_RECORD_OTHER_INSTALL);
    }
    let mut files = Vec::new();
    let mut bytes = 0;
    let mut read_only = 0;
    let mut kept_ro: Vec<String> = Vec::new();
    for f in manifest.files {
        if files.iter().any(|(p, _, _)| p == &f.path) {
            continue;
        }
        if let Some(held) = unchanged(side, &f.path, f.size, &f.sha256) {
            let path = disk_path(&held, &f.path);
            let ro = kept_read_only(&held);
            drop(held);
            if files.iter().any(|(p, _, _)| p == &path) || kept_ro.contains(&path) {
                continue;
            }
            if ro {
                read_only += 1;
                kept_ro.push(path);
                continue;
            }
            bytes += f.size;
            files.push((path, f.size, f.sha256));
        }
    }
    let mods = crate::jsgme::DELUXE_MODS_DIR;
    let (mut yours, mut empty_folders, mut yours_beside, mut empty_folders_beside) = (0, 0, 0, 0);
    let mut stack = vec![(side.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let in_mods = prefix == mods || prefix.starts_with(&format!("{mods}/"));
        let mut any = false;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if prefix.is_empty() && SIDE_RECORDS.contains(&name.as_str()) && regular(&e.path()) {
                continue;
            }
            any = true;
            let top = prefix.is_empty();
            let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let here_in_mods = in_mods || relative == mods;
            // Windows: an entry that stays where it is is never followed
            // into; at the top it is not moved (the question names it apart),
            // below it moves with its folder, as the player's.
            let team_file = e.file_name().to_str().is_some() && files.iter().any(|(p, _, _)| p == &relative);
            let stays = !team_file && left_in_place(&e.path()).is_some();
            match e.file_type() {
                _ if stays && top => {}
                _ if stays && here_in_mods => yours += 1,
                _ if stays => yours_beside += 1,
                Ok(t) if t.is_dir() => stack.push((e.path(), relative)),
                _ if team_file => {}
                _ if here_in_mods => yours += 1,
                _ => yours_beside += 1,
            }
        }
        if !any && !prefix.is_empty() && prefix != mods {
            if in_mods {
                empty_folders += 1;
            } else {
                empty_folders_beside += 1;
            }
        }
    }
    Ok(TeamMods { side: side.to_path_buf(), files, bytes, yours, empty_folders, yours_beside, empty_folders_beside, whole_side, read_only })
}
use crate::platform::{Error, Result};
use crate::supervisor::Supervisor;

fn refused(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message))
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

/// One kept version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptVersion {
    pub version: String,
    pub disc: PathBuf,
    pub disc_bytes: u64,
    /// The disc's modified time when it was listed: with `disc_bytes`, what
    /// a prune checks the disc it deletes against (a disc swapped for another file was deleted).
    pub disc_modified: Option<std::time::SystemTime>,
    /// The pack base name it uses.
    pub pack_base: String,
    /// Its pack folder, when installed.
    pub pack: Option<PathBuf>,
    pub pack_bytes: u64,
    /// Why the pack folder could not be told (several of its name, a link).
    pub pack_problem: Option<String>,
}

/// Bytes under `root`, never following a link.
pub fn folder_bytes(root: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// The version a kept disc file holds: the recorded name whose file it is,
/// else the name in the file name.
pub fn version_of(data_root: &Path, profile: &GameProfile, file: &Path) -> Option<String> {
    if let Ok(known) = crate::game_profile::known_versions(data_root, profile) {
        for v in known {
            if let Some(name) = v.version {
                if version_file(data_root, profile, &name) == file {
                    return Some(name);
                }
            }
        }
    }
    let name = file.file_name()?.to_str()?;
    let rest = name.strip_prefix(&format!("{} v", profile.version_file_prefix))?;
    rest.strip_suffix(".iso").filter(|v| !v.is_empty()).map(str::to_string)
}

/// Every kept Deluxe version's disc, by version name, without reading its
/// pack, so it is cheap enough for each window refresh. The
/// stock disc is not a version to play.
pub fn kept_discs(data_root: &Path, profile: &GameProfile) -> Result<Vec<(String, PathBuf)>> {
    let dir = versions_dir(data_root, profile);
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(&dir, e)),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_file() || path.extension().is_none_or(|x| x != "iso") {
            continue;
        }
        let Some(version) = version_of(data_root, profile, &path) else { continue };
        if version.eq_ignore_ascii_case(STOCK_VERSION) {
            continue;
        }
        out.push((version, path));
    }
    out.sort();
    Ok(out)
}

/// The disc of kept version `version`, for the player to play from now on.
pub fn choose_version(data_root: &Path, profile: &GameProfile, version: &str) -> Result<PathBuf> {
    let kept = kept_discs(data_root, profile)?;
    kept.iter().find(|(v, _)| v == version).map(|(_, d)| d.clone()).ok_or_else(|| {
        refused(if kept.is_empty() {
            "No Deluxe version is kept.".to_string()
        } else {
            format!(
                "Deluxe {version} is not kept. Kept: {}.",
                kept.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>().join(", ")
            )
        })
    })
}

/// Every kept version, by version name.
pub fn kept_versions(
    data_root: &Path,
    profile: &GameProfile,
    settings: &crate::settings::Settings,
    emulator_data: &Path,
) -> Result<Vec<KeptVersion>> {
    let dir = versions_dir(data_root, profile);
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(&dir, e)),
    };
    let replacements = replacements_dir(emulator_data, profile.game_id);
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_file() || path.extension().is_none_or(|x| x != "iso") {
            continue;
        }
        let Some(version) = version_of(data_root, profile, &path) else { continue };
        let pack_base = pack_base_for(settings, &version);
        let (pack, pack_problem) = match find_pack_folder(&replacements, &pack_base) {
            Ok(p) => (p, None),
            Err(e) => (None, Some(e.to_string())),
        };
        let pack_bytes = pack.as_deref().map(|p| folder_bytes(p) + pack_side_folder(p).as_deref().map(folder_bytes).unwrap_or(0)).unwrap_or(0);
        out.push(KeptVersion {
            version,
            disc: path,
            disc_bytes: meta.len(),
            disc_modified: meta.modified().ok(),
            pack_base,
            pack,
            pack_bytes,
            pack_problem,
        });
    }
    out.sort_by(|a, b| a.version.cmp(&b.version));
    Ok(out)
}

/// The player's files kept from one pack a prune removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptAside {
    pub pack: PathBuf,
    /// Where they go: `textures/<serial>/launcher-kept_<pack folder>/`.
    pub aside: PathBuf,
    /// Entries in the pack folder's user-customs (relative to the pack
    /// folder) that the launcher did not place: files, links (never
    /// followed), names that are not text, and empty folders; moved as they
    /// are to `<aside>/replacements/`.
    pub files: Vec<PathBuf>,
    /// The pack's JSGME `MODS/` folder beside it, when it holds anything;
    /// moved to `<aside>/MODS`.
    pub mods: Option<PathBuf>,
    /// The pack's side folder, when it holds anything besides the
    /// downloader's two records: each of its entries (`MODS/` among them)
    /// is moved to `<side_aside>/<name>`.
    pub side: Option<PathBuf>,
    /// Where the side folder's entries go: `<aside>/<side folder name>`
    /// (never `<aside>/replacements`, which holds the pack folder's).
    pub side_aside: PathBuf,
    /// With `side`: the Deluxe team's files in it by the downloader's
    /// record, deleted from the moved copy once the side folder's entries
    /// are set aside, so only the rest is kept (and nothing when nothing
    /// else is there); or why the whole side folder is kept.
    pub team_mods: Option<std::result::Result<TeamMods, &'static str>>,
    /// The Deluxe team's files in the pack folder (outside user-customs) by
    /// the downloader's [`PACK_FOLDER_MANIFEST`], deleted in place; or why the
    /// whole pack folder outside user-customs is set aside.
    pub pack_team: std::result::Result<PackTeam, &'static str>,
    /// What else is in the pack folder outside user-customs, set aside: the
    /// player's files (and links, names that are not text), and empty folders.
    pub pack_yours: usize,
    pub pack_empty_folders: usize,
    /// Where they go: `<aside>/pack folder/`, at their own relative paths.
    pub pack_aside: PathBuf,
    /// The bytes of the files among them (part of `bytes`).
    pub pack_aside_bytes: u64,
    /// What is kept: the player's files, not the team's.
    pub bytes: u64,
    /// Windows only (empty elsewhere): entries of the pack folder and the
    /// side folder that stay where they are, never followed, moved or
    /// deleted, with why (see [`left_in_place`]); the folders holding them
    /// stay too.
    pub in_place: Vec<(PathBuf, &'static str)>,
}

/// What a prune would remove, worked out before anything is removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrunePlan {
    pub versions: Vec<KeptVersion>,
    /// Pack folders removed with them.
    pub packs: Vec<PathBuf>,
    /// Packs kept because a version that stays names them: (pack, that version).
    pub packs_kept: Vec<(PathBuf, String)>,
    /// The player's files in those packs, kept.
    pub kept: Vec<KeptAside>,
    /// The side folder of each pack removed, deleted with it, and what it
    /// holds besides `MODS/` and the downloader's two records.
    pub sides: Vec<SideFolder>,
    pub bytes: u64,
}

/// A pack's side folder (`textures/<serial>/<base>/`): its entries are set
/// aside like `MODS/`, its records deleted, and it is removed once empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideFolder {
    pub pack: PathBuf,
    pub side: PathBuf,
    /// Its top-level entries besides `MODS` and the two records, sorted; a
    /// folder's name ends in '/'.
    pub others: Vec<String>,
}

/// How many of a side folder's other entries the question names.
const SIDE_NAMED: usize = 6;
/// How many entries left where they are the question names.
const IN_PLACE_NAMED: usize = 20;

fn side_folder(pack: &Path) -> Option<SideFolder> {
    let side = pack_side_folder(pack)?;
    let mut others: Vec<String> = std::fs::read_dir(&side)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == crate::jsgme::DELUXE_MODS_DIR || SIDE_RECORDS.contains(&name.as_str()) {
                return None;
            }
            let folder = e.file_type().is_ok_and(|t| t.is_dir());
            Some(if folder { format!("{name}/") } else { name })
        })
        .collect();
    others.sort();
    Some(SideFolder { pack: pack.to_path_buf(), side, others })
}

/// Whether `name` at the top of `side` is one of the downloader's records,
/// as a regular file: deleted with the side folder, never set aside.
fn side_record(side: &Path, name: &std::ffi::OsStr) -> bool {
    SIDE_RECORDS.iter().any(|r| name == *r) && std::fs::symlink_metadata(side.join(name)).is_ok_and(|m| m.is_file())
}

/// The player's files in a pack folder and its side folder: what a prune of
/// that pack keeps.
fn players_files(pack: &Path) -> Option<KeptAside> {
    let placed = crate::mods::penguinscreen2::launcher_placed(pack);
    let mut files = Vec::new();
    let mut bytes = 0;
    let (users, users_stay) = users_walk(pack);
    let mut in_place: Vec<(PathBuf, &'static str)> = users_stay.into_iter().map(|(r, why)| (pack.join(r), why)).collect();
    for relative in users {
        let placed_here = rel_text(&relative).is_some_and(|r| placed.contains(&*r));
        if !placed_here {
            bytes += std::fs::symlink_metadata(pack.join(&relative)).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
            files.push(relative);
        }
    }
    let side = pack_side_folder(pack).filter(|s| {
        std::fs::symlink_metadata(s).is_ok_and(|x| x.is_dir())
            && std::fs::read_dir(s).is_ok_and(|d| d.flatten().any(|e| !side_record(s, &e.file_name())))
    });
    let mods = side.as_deref().map(|s| s.join(crate::jsgme::DELUXE_MODS_DIR)).filter(|m| {
        std::fs::symlink_metadata(m).is_ok_and(|x| x.is_dir()) && std::fs::read_dir(m).is_ok_and(|mut d| d.next().is_some())
    });
    let team_mods = side.as_deref().map(team_mods);
    let team_bytes = match &team_mods {
        Some(Ok(t)) => t.bytes,
        _ => 0,
    };
    if let Some(s) = side.as_deref() {
        let records: u64 = SIDE_RECORDS
            .iter()
            .filter(|n| side_record(s, std::ffi::OsStr::new(n)))
            .map(|n| std::fs::symlink_metadata(s.join(n)).map(|m| m.len()).unwrap_or(0))
            .sum();
        bytes += folder_bytes(s).saturating_sub(records).saturating_sub(team_bytes);
        // Windows: the side folder's own entries that stay where they are.
        #[cfg(windows)]
        for e in std::fs::read_dir(s).into_iter().flatten().flatten() {
            if !side_record(s, &e.file_name()) {
                if let Some(why) = left_in_place(&e.path()) {
                    in_place.push((e.path(), why));
                }
            }
        }
    }
    let pack_team = pack_team(pack, pack_side_folder(pack).as_deref());
    let team: std::collections::BTreeSet<&str> = match &pack_team {
        Ok(t) => t.files.iter().map(|(p, _, _)| p.as_str()).collect(),
        Err(_) => Default::default(),
    };
    let (mut pack_yours, mut pack_empty_folders, mut pack_aside_bytes) = (0, 0, 0);
    let (leaves, pack_stay) = pack_walk(pack, &team);
    in_place.extend(pack_stay.into_iter().map(|(r, why)| (pack.join(r), why)));
    for rel in leaves {
        match std::fs::symlink_metadata(pack.join(&rel)) {
            Ok(m) if m.is_dir() => pack_empty_folders += 1,
            Ok(m) => {
                pack_yours += 1;
                pack_aside_bytes += if m.is_file() { m.len() } else { 0 };
            }
            Err(_) => {}
        }
    }
    drop(team);
    bytes += pack_aside_bytes;
    let pack_team_files = pack_team.as_ref().map_or(0, |t| t.files.len());
    if files.is_empty() && side.is_none() && pack_yours == 0 && pack_empty_folders == 0 && pack_team_files == 0 && in_place.is_empty() {
        return None;
    }
    let textures = pack.parent()?.parent()?;
    let name = pack.file_name()?.to_string_lossy().into_owned();
    let mut aside = textures.join(format!("launcher-kept_{name}"));
    let mut n = 2;
    while std::fs::symlink_metadata(&aside).is_ok() && n < 1000 {
        aside = textures.join(format!("launcher-kept_{name}_{n}"));
        n += 1;
    }
    let side_aside = aside.join(side_aside_name(side.as_deref().unwrap_or(pack)));
    let pack_aside = aside.join(PACK_ASIDE);
    Some(KeptAside {
        pack: pack.to_path_buf(),
        aside,
        files,
        mods,
        side,
        side_aside,
        team_mods,
        pack_team,
        pack_yours,
        pack_empty_folders,
        pack_aside,
        pack_aside_bytes,
        bytes,
        in_place,
    })
}

/// The subfolder of the kept folder the pack folder's entries outside
/// user-customs go to. A side folder is named by its pack base, which never
/// holds a space, so the two never meet.
const PACK_ASIDE: &str = "pack folder";

/// The subfolder of the kept folder the side folder's entries go to: its
/// own name, never `replacements` (that holds the pack folder's
/// user-customs entries) nor [`PACK_ASIDE`].
fn side_aside_name(side: &Path) -> std::ffi::OsString {
    match side.file_name() {
        Some(n) if !n.to_string_lossy().eq_ignore_ascii_case("replacements") && !n.to_string_lossy().eq_ignore_ascii_case(PACK_ASIDE) => {
            n.to_os_string()
        }
        _ => "side folder".into(),
    }
}

/// A folder name whose whole contents are the player's by the user-customs
/// rule: it holds `user-customs`, or is `MODS` or `JSGME`.
fn users_folder(name: &std::ffi::OsStr) -> bool {
    let n = name.to_string_lossy();
    n.contains("user-customs") || n == "MODS" || n == "JSGME"
}

/// Every entry in a pack folder the player may own: inside a folder whose
/// name holds `user-customs` (or is `MODS` or `JSGME`), each file, link
/// (never followed), other non-folder, and empty folder, whatever its name
/// (a name that is not text too), relative to the pack folder, sorted; and
/// apart from them each entry that stays where it is ([`left_in_place`],
/// with why).
fn users_walk(pack: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, &'static str)>) {
    let theirs = users_folder;
    let mut out = Vec::new();
    let mut stays = Vec::new();
    // (folder, relative, inside a user-customs folder)
    let mut stack = vec![(pack.to_path_buf(), PathBuf::new(), false)];
    while let Some((dir, relative, inside)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut any = false;
        for e in entries.flatten() {
            any = true;
            let name = e.file_name();
            let rel = relative.join(&name);
            let here = inside || theirs(&name);
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if here || is_dir {
                if let Some(why) = left_in_place(&e.path()) {
                    // Outside user-customs [`pack_walk`] names it.
                    if here {
                        stays.push((rel, why));
                    }
                    continue;
                }
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), rel, here)),
                _ if here => out.push(rel),
                _ => {}
            }
        }
        if !any && inside {
            out.push(relative);
        }
    }
    out.sort();
    stays.sort();
    (out, stays)
}

fn same_path(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c(a) == c(b)
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
}

impl PrunePlan {
    /// The question asked before anything is removed: each version, what of
    /// it goes, and the space freed.
    pub fn question(&self) -> String {
        let mut s = String::from("Remove these Deluxe versions?\n");
        for v in &self.versions {
            let pack = match &v.pack {
                Some(p) if self.packs.contains(p) => format!(
                    "and its texture pack {} with its mods folder ({})",
                    p.display(),
                    gb(v.pack_bytes)
                ),
                Some(p) => format!("(its texture pack {} stays: another kept version uses it)", p.display()),
                None => "(no texture pack installed for it)".to_string(),
            };
            s.push_str(&format!("  {}: the disc {} ({}) {pack}\n", v.version, v.disc.display(), gb(v.disc_bytes)));
            if let Some(f) = v.pack.as_ref().and_then(|p| self.sides.iter().find(|f| &f.pack == p)) {
                if f.others.is_empty() {
                    s.push_str(&format!("    Its folder {} is removed once it is empty; it holds nothing besides MODS.\n", f.side.display()));
                } else {
                    let mut named = f.others.iter().take(SIDE_NAMED).cloned().collect::<Vec<_>>().join(", ");
                    if f.others.len() > SIDE_NAMED {
                        named.push_str(&format!(" and {} more", f.others.len() - SIDE_NAMED));
                    }
                    s.push_str(&format!(
                        "    Its folder {} is removed once it is empty; besides MODS it holds {named}, sorted the same way as MODS.\n",
                        f.side.display()
                    ));
                }
            }
            if let Some(k) = v.pack.as_ref().and_then(|p| self.kept.iter().find(|k| &k.pack == p)) {
                let mut what = Vec::new();
                if !k.files.is_empty() {
                    what.push(format!("{} file(s) of yours in its user-customs", k.files.len()));
                }
                let in_mods = |p: &str| p.starts_with(&format!("{}/", crate::jsgme::DELUXE_MODS_DIR));
                match (&k.side, &k.team_mods) {
                    (Some(_), Some(Ok(t))) => {
                        let team_in_mods = t.files.iter().filter(|(p, _, _)| in_mods(p)).count();
                        let team_beside = t.files.len() - team_in_mods;
                        if team_beside == 0 {
                            s.push_str(&format!(
                                "    {team_in_mods} of the Deluxe team's mod files in its MODS folder are deleted: the texture downloader installed them and they are unchanged.\n"
                            ));
                        } else {
                            s.push_str(&format!(
                                "    {team_in_mods} of the Deluxe team's mod files in its MODS folder and {team_beside} of the team's other files beside it are deleted: the texture downloader installed them and they are unchanged.\n"
                            ));
                        }
                        if t.yours > 0 {
                            what.push(format!("{} file(s) of yours in its MODS folder", t.yours));
                        }
                        if t.empty_folders > 0 {
                            what.push(format!("{} empty folder(s) of yours in its MODS folder", t.empty_folders));
                        }
                        if t.yours_beside > 0 && t.whole_side {
                            what.push(format!("{} file(s) of yours beside its MODS folder", t.yours_beside));
                        } else if t.yours_beside > 0 {
                            what.push(format!(
                                "{} file(s) beside its MODS folder (the record lists only MODS, so they may be yours)",
                                t.yours_beside
                            ));
                        }
                        if t.empty_folders_beside > 0 {
                            what.push(format!("{} empty folder(s) of yours beside its MODS folder", t.empty_folders_beside));
                        }
                    }
                    (Some(_), Some(Err(why))) => {
                        if k.mods.is_some() {
                            what.push(format!("its MODS folder, whole ({why}; your own mods may be in it)"));
                        }
                        if self.sides.iter().any(|f| f.pack == k.pack && !f.others.is_empty()) {
                            what.push(format!("everything else in its folder, whole ({why}; your own files may be in it)"));
                        }
                    }
                    (Some(_), None) => what.push("its folder (your own mods and files may be in it)".to_string()),
                    (None, _) => {}
                }
                match &k.pack_team {
                    Ok(t) => {
                        if !t.files.is_empty() {
                            s.push_str(&format!(
                                "    {} of the Deluxe team's texture files in its texture pack folder are deleted: the texture downloader installed them and they are unchanged.\n",
                                t.files.len()
                            ));
                        }
                        if k.pack_yours > 0 {
                            what.push(format!("{} file(s) of yours in its texture pack folder outside user-customs", k.pack_yours));
                        }
                        if k.pack_empty_folders > 0 {
                            what.push(format!("{} empty folder(s) of yours in its texture pack folder", k.pack_empty_folders));
                        }
                    }
                    Err(why) => {
                        if k.pack_yours > 0 || k.pack_empty_folders > 0 {
                            what.push(format!("its texture pack folder outside user-customs, whole ({why}; your own textures may be in it)"));
                        }
                    }
                }
                if what.is_empty() && k.in_place.is_empty() {
                    s.push_str("    Nothing of yours is in it, so nothing is kept.\n");
                } else if what.is_empty() {
                    // Only entries left where they are (Windows): the line below names them.
                } else {
                    s.push_str(&format!("    Kept, not removed: {} ({}), moved first to {}\n", what.join(" and "), gb(k.bytes), k.aside.display()));
                }
                // A new line: an install
                // with no usable record (every install before the downloader
                // wrote one) keeps its whole pack folder; say how much, and that
                // the player may delete it.
                if k.pack_team.is_err() && (k.pack_yours > 0 || k.pack_empty_folders > 0) {
                    s.push_str(&format!(
                        "    Of that, {} is its texture pack folder set aside whole in {}; once you have taken out any textures of your own, you can delete that folder.\n",
                        gb(k.pack_aside_bytes),
                        k.pack_aside.display()
                    ));
                }
                // A new line (2026-12-10, Windows only): team files kept
                // because they are read-only (counted among the kept above).
                let ro = k.pack_team.as_ref().map_or(0, |t| t.read_only)
                    + match &k.team_mods {
                        Some(Ok(t)) => t.read_only,
                        _ => 0,
                    };
                if ro > 0 {
                    s.push_str(&format!(
                        "    Of what is kept, {ro} are the Deluxe team's files marked read-only: a read-only file is never deleted.\n"
                    ));
                }
                // A new line (2026-12-10, Windows only): what stays where it is.
                if !k.in_place.is_empty() {
                    let mut named =
                        k.in_place.iter().take(IN_PLACE_NAMED).map(|(p, why)| format!("{} ({why})", p.display())).collect::<Vec<_>>().join(", ");
                    if k.in_place.len() > IN_PLACE_NAMED {
                        named.push_str(&format!(" and {} more", k.in_place.len() - IN_PLACE_NAMED));
                    }
                    s.push_str(&format!(
                        "    Left where they are, not moved or removed ({}): {named}. The folders that hold them stay.\n",
                        k.in_place.len()
                    ));
                }
            }
        }
        s.push_str(&format!("This frees {}. Your stock disc is never removed.", gb(self.bytes)));
        s
    }
}

/// Work out a prune of `names`. Refuses, before anything changes, a name
/// that is not a kept version, the stock disc, and the version being
/// played (`playing`: the image the launcher starts).
pub fn plan_prune(kept: &[KeptVersion], names: &[String], playing: Option<&Path>, stock: Option<&Path>) -> Result<PrunePlan> {
    if names.is_empty() {
        return Err(refused("Name the versions to remove.".into()));
    }
    let mut versions = Vec::new();
    for name in names {
        if name.eq_ignore_ascii_case(STOCK_VERSION) {
            return Err(refused("The stock disc is never removed: every Deluxe version is built from it.".into()));
        }
        let Some(v) = kept.iter().find(|v| &v.version == name) else {
            return Err(refused(format!(
                "{name:?} is not a kept version. Kept: {}.",
                kept.iter().map(|v| v.version.as_str()).collect::<Vec<_>>().join(", ")
            )));
        };
        if stock.is_some_and(|s| same_path(s, &v.disc)) {
            return Err(refused(format!("{} is your stock disc, which is never removed.", v.disc.display())));
        }
        if playing.is_some_and(|p| same_path(p, &v.disc)) && !crate::mods::penguinscreen2::seeded("allow-playing") {
            return Err(refused(format!(
                "Version {name} is the one the launcher plays, so it is not removed. Choose another version to play first."
            )));
        }
        if let Some(why) = &v.pack_problem {
            return Err(refused(format!("Version {name}'s texture pack cannot be told apart: {why}")));
        }
        if !versions.iter().any(|x: &KeptVersion| x.version == v.version) {
            versions.push(v.clone());
        }
    }
    let staying: Vec<&KeptVersion> = kept.iter().filter(|k| !versions.iter().any(|v| v.version == k.version)).collect();
    let mut packs = Vec::new();
    let mut packs_kept = Vec::new();
    let mut bytes = 0;
    for v in &versions {
        bytes += v.disc_bytes;
        let Some(pack) = &v.pack else { continue };
        if let Some(other) = staying
            .iter()
            .find(|s| s.pack.as_ref().is_some_and(|p| same_path(p, pack)))
            .filter(|_| !crate::mods::penguinscreen2::seeded("shared-pack"))
        {
            packs_kept.push((pack.clone(), other.version.clone()));
        } else if !packs.contains(pack) {
            packs.push(pack.clone());
            bytes += v.pack_bytes;
        }
    }
    let kept: Vec<KeptAside> = packs.iter().filter_map(|p| players_files(p)).collect();
    let sides: Vec<SideFolder> = packs.iter().filter_map(|p| side_folder(p)).collect();
    bytes = bytes.saturating_sub(kept.iter().map(|k| k.bytes).sum());
    Ok(PrunePlan { versions, packs, packs_kept, kept, sides, bytes })
}

/// What a prune removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub discs: Vec<PathBuf>,
    pub packs: Vec<PathBuf>,
    pub bytes: u64,
    /// Windows only (empty elsewhere): what the prune kept where it was, or
    /// under a new visible name, while it ran, one line each.
    pub notes: Vec<String>,
}

/// A prune that stopped part-way: why, and what it had already done (the
/// discs and packs removed, the bytes freed, and on Windows the notes), so
/// the player is told both (an error after files had moved dropped every note).
#[derive(Debug)]
pub struct PruneStopped {
    pub error: Error,
    pub done: PruneReport,
}

impl std::fmt::Display for PruneStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl From<PruneStopped> for Error {
    fn from(s: PruneStopped) -> Error {
        s.error
    }
}

/// Remove what the plan names: only after the player said yes. `_lock`
/// proves no game is running. Refused while the texture downloader holds its
/// lock beside a pack, and for a pack folder that is a link.
pub fn apply_prune(_lock: &Supervisor, plan: &PrunePlan) -> std::result::Result<PruneReport, PruneStopped> {
    prune_unlocked(plan)
}

/// [`apply_prune`] without the lock, for tests and callers that hold it
/// another way; a stop gives only its error.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn apply_prune_unlocked(plan: &PrunePlan) -> Result<PruneReport> {
    prune_unlocked(plan).map_err(Error::from)
}

pub(crate) fn prune_unlocked(plan: &PrunePlan) -> std::result::Result<PruneReport, PruneStopped> {
    #[cfg(windows)]
    NOTES.with(|n| n.borrow_mut().clear());
    let mut report = PruneReport::default();
    let result = apply_prune_inner(plan, &mut report);
    #[cfg(windows)]
    {
        report.notes = NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()));
    }
    match result {
        Ok(()) => Ok(report),
        Err(error) if crate::mods::penguinscreen2::seeded("prune-drop-notes-on-error") => {
            Err(PruneStopped { error, done: PruneReport::default() })
        }
        Err(error) => Err(PruneStopped { error, done: report }),
    }
}

/// The launcher's placed files in `pack` ([`crate::mods::penguinscreen2::launcher_placed`],
/// read before anything moves), each with its size and sha256 now, hashed
/// through the open file. [`clear_pack`] deletes each only through
/// [`delete_listed`], which hashes it again at its private name, so a copy
/// the player edits while the prune runs is kept.
#[cfg(any(unix, windows))]
fn placed_listed(pack: &Path) -> Vec<(String, u64, String)> {
    crate::mods::penguinscreen2::launcher_placed(pack)
        .into_iter()
        .filter_map(|rel| {
            file_inside(pack, &rel)?;
            let mut held = held::open(pack, &rel)?;
            let rel = disk_path(&held, &rel);
            let (size, sha256) = held.sha256()?;
            Some((rel, size, sha256))
        })
        .collect()
}

#[cfg(not(any(unix, windows)))]
fn placed_listed(_pack: &Path) -> Vec<(String, u64, String)> {
    Vec::new()
}

/// Whether the disc a prune is about to delete is still the one listed: a
/// regular file of the listed size and modified time.
fn disc_as_listed(v: &KeptVersion, meta: &std::fs::Metadata) -> bool {
    crate::mods::penguinscreen2::seeded("prune-disc-no-compare")
        || (meta.len() == v.disc_bytes && v.disc_modified.is_none_or(|t| meta.modified().ok() == Some(t)))
}

const DISC_CHANGED: &str = "is not the file listed when the question was asked (its size or time changed), so nothing is moved or removed.";

/// Test seam: set (or clear) the hook that runs between the hash and the
/// delete of each listed file.
#[cfg(all(test, unix))]
pub(crate) fn hook_between_hash_and_delete(f: Option<Box<dyn FnMut(&Path, &str)>>) {
    BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = f);
}

/// Windows: a move that cannot be done leaves its source where it is, with a
/// note, and the prune goes on (a held file or an odd name stopped it part-way). Elsewhere the error
/// stops the prune, as it always did.
fn move_or_keep(from: &Path, to: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if let Some(why) = left_in_place(from) {
            note(stays_note(from, why));
            return Ok(());
        }
        if let Some(parent) = to.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                note(format!("Left where it is, not moved or removed: {} ({} could not be made: {e}).", from.display(), parent.display()));
                return Ok(());
            }
        }
        if std::fs::symlink_metadata(to).is_ok() {
            note(format!("Left where it is, not moved or removed: {} ({} is already there).", from.display(), to.display()));
            return Ok(());
        }
        if let Err(e) = std::fs::rename(from, to) {
            if crate::mods::penguinscreen2::seeded("win-prune-stop-on-move") {
                return Err(io(from, e));
            }
            note(format!("Left where it is, not moved or removed: {} (it could not be moved: {e}).", from.display()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(refused(format!("{} is already there, so nothing more is moved or removed.", to.display())));
        }
        std::fs::rename(from, to).map_err(|e| io(from, e))
    }
}

fn apply_prune_inner(plan: &PrunePlan, report: &mut PruneReport) -> Result<()> {
    for pack in &plan.packs {
        // A lock whose process is gone is taken over, as an apply does.
        let holder = crate::mods::penguinscreen2::live_lock_holder(pack);
        if let Some(holder) = holder {
            return Err(refused(format!(
                "The texture pack {} is locked by {holder} (the texture downloader installing or updating it), so nothing \
                 is removed now.",
                pack.display()
            )));
        }
        if !std::fs::symlink_metadata(pack).is_ok_and(|m| m.is_dir()) {
            return Err(refused(format!("{} is not a folder (or is a link), so nothing is removed.", pack.display())));
        }
        // Windows: a pack or side folder the system resolves elsewhere (a
        // host symlink under Wine or Proton) is a link too.
        #[cfg(windows)]
        for folder in std::iter::once(pack.clone()).chain(pack_side_folder(pack)) {
            if matches!(left_in_place(&folder), Some(held::STAYS_LINK | held::STAYS_ELSEWHERE)) {
                return Err(refused(format!("{} is not a folder (or is a link), so nothing is removed.", folder.display())));
            }
        }
    }
    // Windows: every disc opened for delete before anything moves (a disc another program had open stopped the prune after the packs were pruned). Held until it is
    // deleted, so no program can take it between the check and the delete.
    // Each is checked against the disc listed (size and modified time)
    // through the held handle.
    #[cfg(windows)]
    let discs = plan
        .versions
        .iter()
        .map(|v| held::hold_disc(&v.disc, |m| disc_as_listed(v, m)).map_err(|why| refused(format!("The disc {} {why}", v.disc.display()))))
        .collect::<Result<Vec<_>>>()?;
    // Elsewhere each disc is checked by its name before anything moves.
    #[cfg(not(windows))]
    for v in &plan.versions {
        match std::fs::symlink_metadata(&v.disc) {
            Ok(m) if m.is_file() && disc_as_listed(v, &m) => {}
            Ok(m) if m.is_file() => return Err(refused(format!("The disc {} {DISC_CHANGED}", v.disc.display()))),
            Ok(_) => return Err(refused(format!("The disc {} is not a file, so nothing is moved or removed.", v.disc.display()))),
            Err(e) => return Err(io(&v.disc, e)),
        }
    }
    let _locks = plan.packs.iter().map(|p| crate::mods::penguinscreen2::take_pack_lock(p)).collect::<Result<Vec<_>>>()?;
    // The launcher's placed files in each pack, read now: each is compared
    // with its source in the side folder, which is set aside below, and
    // hashed, so its delete can tell it is still the file read now.
    let placed: std::collections::BTreeMap<&Path, Vec<(String, u64, String)>> =
        plan.packs.iter().map(|p| (p.as_path(), placed_listed(p))).collect();
    // Every move, worked out and checked before anything moves: each source
    // still there, each target free. The pack folder's entries go to
    // `<aside>/replacements/`, the side folder's to `<aside>/<side name>/`,
    // so the two can never take the same name.
    struct Moves<'a> {
        k: &'a KeptAside,
        side: Option<&'a Path>,
        list: Vec<(PathBuf, PathBuf)>,
        side_names: Vec<std::ffi::OsString>,
    }
    let mut all = Vec::new();
    for k in &plan.kept {
        let mut list: Vec<(PathBuf, PathBuf)> =
            k.files.iter().map(|r| (k.pack.join(r), k.aside.join("replacements").join(r))).collect();
        let side = k.side.as_deref().filter(|s| std::fs::symlink_metadata(s).is_ok_and(|m| m.is_dir()));
        let mut side_names = Vec::new();
        if let Some(side) = side {
            for e in std::fs::read_dir(side).map_err(|e| io(side, e))? {
                let name = e.map_err(|e| io(side, e))?.file_name();
                if !side_record(side, &name) {
                    list.push((side.join(&name), k.side_aside.join(&name)));
                    side_names.push(name);
                }
            }
        }
        // Windows: check every entry before anything moves or is deleted;
        // what must stay where it is is left out, with a note.
        #[cfg(windows)]
        list.retain(|(from, _)| match left_in_place(from) {
            Some(why) => {
                note(stays_note(from, why));
                false
            }
            None => true,
        });
        all.push(Moves { k, side, list, side_names });
    }
    for m in &all {
        if std::fs::symlink_metadata(&m.k.pack_aside).is_ok() {
            return Err(refused(format!("{} is already there, so nothing is moved or removed.", m.k.pack_aside.display())));
        }
        for (from, to) in &m.list {
            if std::fs::symlink_metadata(from).is_err() {
                return Err(refused(format!("{} is gone since the question was asked, so nothing is moved or removed.", from.display())));
            }
            if std::fs::symlink_metadata(to).is_ok() {
                return Err(refused(format!("{} is already there, so nothing is moved or removed.", to.display())));
            }
        }
    }
    // Windows: the held discs are deleted before anything moves (a disc marked read-only after it was held refused its delete only after the packs were set aside). A delete
    // refused here stops the prune with nothing moved. After this nothing
    // on Windows stops the prune: a move or delete that cannot be done is
    // left where it is, with a note. Elsewhere a move can stop the prune, so
    // the discs are still deleted after the moves, as before: a stop then
    // leaves the version listed, never a pack whose disc is gone.
    #[cfg(windows)]
    let discs_last = if crate::mods::penguinscreen2::seeded("win-prune-discs-last") {
        Some(discs)
    } else {
        delete_held_discs(plan, discs, report)?;
        None
    };
    // The player's files first, so a failure leaves everything in place.
    for m in &all {
        let k = m.k;
        for (from, to) in &m.list {
            // A target that appeared since the check: refused, never replaced.
            move_or_keep(from, to)?;
        }
        if m.side.is_some() {
            if let Some(Ok(t)) = &k.team_mods {
                // In the moved copy only: each of the team's files the
                // plan found, hashed again through its open handle and
                // deleted only if it is still the file hashed.
                report.bytes += delete_team_files(&k.side_aside, t)?;
                // A top folder that held a team file and is now empty goes
                // (MODS/, alternates/, ...); a folder the player made stays.
                for name in &m.side_names {
                    let top = name.to_string_lossy();
                    if t.files.iter().any(|(p, _, _)| p.starts_with(&format!("{top}/"))) {
                        let _ = std::fs::remove_dir(k.side_aside.join(name));
                    }
                }
            }
            // Nothing left: nothing set aside (each only if empty).
            let _ = std::fs::remove_dir(&k.side_aside);
        }
        // The pack folder outside user-customs: the team's files still
        // unchanged are deleted in place (each hashed again through its held
        // handle); a top folder that held one and is now empty goes; then
        // everything else there is set aside at its own relative path.
        if std::fs::symlink_metadata(&k.pack).is_ok_and(|m| m.is_dir()) {
            if let Ok(t) = &k.pack_team {
                report.bytes += delete_listed(&k.pack, &t.files)?;
                let tops: std::collections::BTreeSet<&str> = t.files.iter().filter_map(|(p, _, _)| p.split_once('/').map(|(top, _)| top)).collect();
                for top in tops {
                    let _ = std::fs::remove_dir(k.pack.join(top));
                }
            }
            let (leaves, _stay) = pack_walk(&k.pack, &Default::default());
            #[cfg(windows)]
            for (rel, why) in &_stay {
                note(stays_note(&k.pack.join(rel), why));
            }
            for rel in leaves {
                let (from, to) = (k.pack.join(&rel), k.pack_aside.join(&rel));
                move_or_keep(&from, &to)?;
            }
            let _ = std::fs::remove_dir(&k.pack_aside);
        }
        let _ = std::fs::remove_dir(&k.aside);
    }
    #[cfg(windows)]
    if let Some(discs) = discs_last {
        delete_held_discs(plan, discs, report)?;
    }
    #[cfg(not(windows))]
    for v in &plan.versions {
        std::fs::remove_file(&v.disc).map_err(|e| io(&v.disc, e))?;
        report.bytes += v.disc_bytes;
        report.discs.push(v.disc.clone());
    }
    for pack in &plan.packs {
        let side = pack_side_folder(pack);
        // A pack no kept entry covers (nothing of the player's or the team's
        // was found in it at the question) has its entries set aside here.
        if !plan.kept.iter().any(|k| &k.pack == pack) && !pack_leaves(pack, &Default::default()).is_empty() {
            let k = players_files(pack);
            if let Some(k) = k.filter(|k| std::fs::symlink_metadata(&k.pack_aside).is_err()) {
                for rel in pack_leaves(pack, &Default::default()) {
                    let (from, to) = (pack.join(&rel), k.pack_aside.join(&rel));
                    move_or_keep(&from, &to)?;
                }
            }
        }
        // What is left is the launcher's own (its records, the files its mod
        // apply placed) and emptied folders; the pack folder goes once empty
        // (it was remove_dir_all, which deleted the player's files outside
        // user-customs).
        let (bytes, gone) = clear_pack(pack, &placed[pack.as_path()])?;
        report.bytes += bytes;
        if gone {
            report.packs.push(pack.clone());
        }
        // The side folder: its entries were set aside above; the
        // downloader's two records for it are deleted, and the folder only if
        // that leaves it empty (anything put there since stays).
        if let Some(side) = side.filter(|s| std::fs::symlink_metadata(s).is_ok_and(|m| m.is_dir())) {
            for name in SIDE_RECORDS {
                let record = side.join(name);
                if side_record(&side, std::ffi::OsStr::new(name)) {
                    let bytes = std::fs::symlink_metadata(&record).map(|m| m.len()).unwrap_or(0);
                    #[cfg(windows)]
                    if let Some(why) = left_in_place(&record) {
                        note(stays_note(&record, why));
                        continue;
                    }
                    #[cfg(windows)]
                    if let Err(e) = std::fs::remove_file(&record) {
                        note(format!("Left where it is, not removed: {} (it could not be removed: {e}).", record.display()));
                        continue;
                    }
                    #[cfg(not(windows))]
                    std::fs::remove_file(&record).map_err(|e| io(&record, e))?;
                    report.bytes += bytes;
                }
            }
            if std::fs::remove_dir(&side).is_ok() {
                report.packs.push(side);
            }
        }
    }
    Ok(())
}

/// Test seam (Windows): runs once the discs are held, just before they are
/// marked for delete, with each disc's path.
#[cfg(all(test, windows))]
thread_local! {
    static BEFORE_DISC_MARK: std::cell::RefCell<Option<Box<dyn FnMut(&Path)>>> = const { std::cell::RefCell::new(None) };
}

/// Windows: delete the held discs, all or none. Each is first marked for
/// delete through its handle (it goes when the handle closes); a mark the
/// system refuses (a disc marked read-only since it was held) clears the
/// marks already set, so no disc goes and the prune stops with nothing
/// changed.
#[cfg(windows)]
fn delete_held_discs(plan: &PrunePlan, discs: Vec<held::Disc>, report: &mut PruneReport) -> Result<()> {
    for (i, (v, d)) in plan.versions.iter().zip(&discs).enumerate() {
        #[cfg(test)]
        BEFORE_DISC_MARK.with(|h| {
            if let Some(hook) = h.borrow_mut().as_mut() {
                hook(&v.disc)
            }
        });
        if let Err(status) = d.mark() {
            for (j, done) in discs[..i].iter().enumerate() {
                if !done.unmark() {
                    note(format!("The disc {} could not be kept after the prune stopped; it is removed.", plan.versions[j].disc.display()));
                }
            }
            let why = if status == Some(held::STATUS_CANNOT_DELETE) { held::DISC_READ_ONLY.to_string() } else { held::disc_refused(status) };
            return Err(refused(format!("The disc {} {why}", v.disc.display())));
        }
    }
    for (v, d) in plan.versions.iter().zip(discs) {
        d.close().map_err(|e| io(&v.disc, e))?;
        report.bytes += v.disc_bytes;
        report.discs.push(v.disc.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::penguinscreen2::pack_lock_path;
    use crate::game_profile::MADDEN09;

    struct Fx {
        _dir: tempfile::TempDir,
        data: PathBuf,
        emu: PathBuf,
        stock: PathBuf,
    }

    fn put(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![7u8; bytes]).unwrap();
    }

    /// Three kept versions, the stock disc beside them, and three packs:
    /// 0.6 and 0.6.1 use their own, 0.5 is set to use 0.6's.
    fn fx() -> (Fx, crate::settings::Settings) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let emu = dir.path().join("emu/PenguinScreen2");
        for (v, n) in [("0.5", 100), ("0.6", 200), ("0.6.1", 300)] {
            put(&version_file(&data, &MADDEN09, v), n);
        }
        let stock = dir.path().join("my discs/Madden NFL 09.iso");
        put(&stock, 50);
        let repl = replacements_dir(&emu, "SLUS-21770");
        put(&repl.join("madden09deluxe-0-6--v1/a/x.png"), 1000);
        put(&repl.join("madden09deluxe-0-6-1--v3/a/x.png"), 2000);
        put(&repl.join("my-pack--v1/y.png"), 5);
        put(&emu.join("textures/SLUS-21770/madden09deluxe-0-6-1/.pack-install.json"), 10);
        put(&emu.join("textures/SLUS-21770/madden09deluxe-0-6-1/MODS/m/replacements/- 1 2 user-customs/z.png"), 20);
        let mut s = crate::settings::Settings::default();
        s.texture_packs.insert("0.5".into(), "madden09deluxe-0-6".into());
        (Fx { _dir: dir, data, emu, stock }, s)
    }

    /// The window lists the kept discs (never the stock
    /// disc) and the player chooses one by its version.
    #[test]
    fn the_kept_discs_are_listed_and_one_is_chosen_by_version() {
        let (f, _) = fx();
        put(&version_file(&f.data, &MADDEN09, STOCK_VERSION), 10);
        put(&versions_dir(&f.data, &MADDEN09).join("notes.txt"), 1);
        let kept = kept_discs(&f.data, &MADDEN09).unwrap();
        let names: Vec<&str> = kept.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(names, ["0.5", "0.6", "0.6.1"], "no stock disc, no other file");
        assert_eq!(choose_version(&f.data, &MADDEN09, "0.6").unwrap(), version_file(&f.data, &MADDEN09, "0.6"));
        let e = choose_version(&f.data, &MADDEN09, "0.7").unwrap_err().to_string();
        assert!(e.contains("Deluxe 0.7 is not kept. Kept: 0.5, 0.6, 0.6.1."), "{e}");
        assert!(choose_version(&f.data, &MADDEN09, STOCK_VERSION).is_err(), "the stock disc is not a version to play");
        let empty = tempfile::tempdir().unwrap();
        assert!(kept_discs(empty.path(), &MADDEN09).unwrap().is_empty());
        let e = choose_version(empty.path(), &MADDEN09, "0.6").unwrap_err().to_string();
        assert!(e.contains("No Deluxe version is kept."), "{e}");
    }

    /// The list shows each kept version with its disc and pack sizes; a
    /// prune removes a version's disc and its pack together, keeps a pack
    /// another kept version names, and asks with the space freed.
    #[test]
    fn a_prune_removes_a_versions_disc_and_pack_together() {
        let (f, s) = fx();
        let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
        let names: Vec<&str> = kept.iter().map(|k| k.version.as_str()).collect();
        assert_eq!(names, ["0.5", "0.6", "0.6.1"]);
        let k061 = &kept[2];
        assert_eq!((k061.disc_bytes, k061.pack_bytes), (300, 2030), "the pack and its side folder");
        assert_eq!(kept[0].pack, kept[1].pack, "0.5 is set to use 0.6's pack");

        let plan = plan_prune(&kept, &["0.6.1".into()], Some(&kept[1].disc), Some(&f.stock)).unwrap();
        // The MODS folder (20 bytes) may hold the player's own mods: kept, so not freed.
        // Updated 2026-12-10: fx() has no record of the pack folder's files, so
        // its a/x.png (2000 bytes) may be the player's too: kept, not freed (was 2310).
        assert_eq!(plan.bytes, 310);
        assert!(plan.question().contains("0.6.1") && plan.question().contains("frees"), "{}", plan.question());
        assert!(plan.question().contains("MODS folder"), "{}", plan.question());
        assert!(plan.question().contains("its texture pack folder outside user-customs, whole"), "{}", plan.question());
        let r = apply_prune_unlocked(&plan).unwrap();
        assert_eq!(r.bytes, 310);
        assert!(!k061.disc.exists() && !k061.pack.as_ref().unwrap().exists());
        assert!(
            f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3/pack folder/a/x.png").exists(),
            "its pack folder's unrecorded file is kept aside"
        );
        assert!(!f.emu.join("textures/SLUS-21770/madden09deluxe-0-6-1").exists(), "its install record goes with it");
        assert!(
            f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3/madden09deluxe-0-6-1/MODS/m/replacements/- 1 2 user-customs/z.png").exists(),
            "its MODS folder is kept aside"
        );
        assert!(kept[1].disc.exists() && kept[1].pack.as_ref().unwrap().exists());
        assert!(f.stock.exists());
        assert!(replacements_dir(&f.emu, "SLUS-21770").join("my-pack--v1/y.png").exists(), "a pack no version names stays");

        // 0.6's pack is also 0.5's: pruning 0.6 keeps it, pruning both removes it.
        let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
        let one = plan_prune(&kept, &["0.6".into()], None, Some(&f.stock)).unwrap();
        assert!(one.packs.is_empty() && one.packs_kept.len() == 1, "{one:?}");
        assert_eq!(one.bytes, 200);
        let both = plan_prune(&kept, &["0.5".into(), "0.6".into()], None, Some(&f.stock)).unwrap();
        assert_eq!(both.packs.len(), 1);
        // Updated 2026-12-10 (2.14): 0.6's pack has no record, so its 1000 bytes are kept (was 1300).
        assert_eq!(both.bytes, 300);
    }

    /// Never the stock disc, never the version being played, never a name
    /// that is not kept; a downloader at work stops it; nothing is removed
    /// on a refusal.
    #[test]
    fn a_prune_refuses_the_stock_disc_the_played_version_and_a_busy_pack() {
        let (f, s) = fx();
        let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
        assert!(plan_prune(&kept, &["original".into()], None, Some(&f.stock)).is_err());
        assert!(plan_prune(&kept, &["0.9".into()], None, Some(&f.stock)).is_err());
        assert!(plan_prune(&kept, &[], None, None).is_err());
        let e = plan_prune(&kept, &["0.6.1".into()], Some(&kept[2].disc), Some(&f.stock)).unwrap_err();
        assert!(e.to_string().contains("plays"), "{e}");
        let e = plan_prune(&kept, &["0.6".into()], None, Some(&kept[1].disc)).unwrap_err();
        assert!(e.to_string().contains("stock"), "{e}");

        let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
        let lock = pack_lock_path(&replacements_dir(&f.emu, "SLUS-21770"), "madden09deluxe-0-6-1");
        std::fs::write(&lock, b"1").unwrap();
        assert!(apply_prune_unlocked(&plan).is_err());
        assert!(kept[2].disc.exists() && kept[2].pack.as_ref().unwrap().exists(), "nothing removed while the downloader runs");
        std::fs::remove_file(&lock).unwrap();
        assert!(apply_prune_unlocked(&plan).is_ok());
    }

    // ----------------------------------------------- the downloader's mods manifest
    //
    // These name the manifest, its fields and the question's words literally,
    // and look only at the files and the question, so the same tests compile
    // against the launcher before the manifest was read, and fail there.

    const COMMIT: &str = "0a171c87a3c926986e335d232d46bd11938a7077";
    /// The team's mod files the install put there (`z.png` is fx()'s, 20 bytes of 7).
    const TEAM: &[&str] = &["MODS/Team A/replacements/a.png", "MODS/Team B/b.png", "MODS/m/replacements/- 1 2 user-customs/z.png"];

    fn sha(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(bytes))
    }

    fn side(f: &Fx) -> PathBuf {
        f.emu.join("textures/SLUS-21770/madden09deluxe-0-6-1")
    }

    fn aside(f: &Fx) -> PathBuf {
        // 2026-12-09: the side folder's entries go to <kept>/<side folder name>/.
        f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3/madden09deluxe-0-6-1")
    }

    /// Every entry under `root` that is not a folder (a link is listed, never
    /// followed), relative.
    fn entries(root: &Path) -> std::collections::BTreeSet<String> {
        let mut out = std::collections::BTreeSet::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                if e.file_type().unwrap().is_dir() {
                    stack.push(e.path());
                } else {
                    out.insert(e.path().strip_prefix(root).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"));
                }
            }
        }
        out
    }

    /// fx() with the downloader's install record for COMMIT, the team's mod
    /// files in MODS, an alternates file, and (with `manifest`) a manifest
    /// for `commit` listing TEAM plus `extra` (path, bytes) entries.
    fn installed(manifest: bool, commit: &str, extra: &[(&str, &[u8])]) -> (Fx, crate::settings::Settings) {
        let (f, s) = fx();
        let side = side(&f);
        std::fs::write(
            side.join(".pack-install.json"),
            format!(
                "{{\"base\":\"madden09deluxe-0-6-1\",\"gitRef\":\"v0.6.1-beta\",\"commit\":\"{COMMIT}\",\"version\":\"0.6.1-beta\",\"folder\":\"madden09deluxe-0-6-1--v0.6.1-beta\"}}"
            ),
        )
        .unwrap();
        // 2026-12-10 (2.14): the downloader's record of the pack folder, listing fx()'s a/x.png,
        // so the pack folder's team file is deleted as before in every test built on this.
        std::fs::write(
            side.join(".pack-folder-manifest.json"),
            format!(
                "{{\"schema\":\"mdl.ps2.pack-folder-manifest.v1\",\"base\":\"madden09deluxe-0-6-1\",\"commit\":\"{COMMIT}\",\"version\":\"0.6.1-beta\",\"files\":[{{\"path\":\"a/x.png\",\"size\":2000,\"sha256\":\"{}\"}}]}}",
                sha(&[7u8; 2000])
            ),
        )
        .unwrap();
        std::fs::create_dir_all(side.join("MODS/Team A/replacements")).unwrap();
        std::fs::create_dir_all(side.join("MODS/Team B")).unwrap();
        std::fs::write(side.join(TEAM[0]), b"TEAM-A").unwrap();
        std::fs::write(side.join(TEAM[1]), b"TEAM-B").unwrap();
        put(&side.join("alternates/alt.png"), 4);
        if manifest {
            let mut files: Vec<String> = TEAM
                .iter()
                .map(|p| {
                    let bytes = std::fs::read(side.join(p)).unwrap();
                    format!("{{\"path\":{p:?},\"size\":{},\"sha256\":\"{}\"}}", bytes.len(), sha(&bytes))
                })
                .collect();
            for (p, bytes) in extra {
                files.push(format!("{{\"path\":{p:?},\"size\":{},\"sha256\":\"{}\"}}", bytes.len(), sha(bytes)));
            }
            std::fs::write(
                side.join(".pack-mods-manifest.json"),
                format!(
                    "{{\"schema\":\"mdl.ps2.pack-mods-manifest.v1\",\"base\":\"madden09deluxe-0-6-1\",\"commit\":\"{commit}\",\"version\":\"0.6.1-beta\",\"files\":[{}]}}",
                    files.join(",")
                ),
            )
            .unwrap();
        }
        (f, s)
    }

    fn prune_061(f: &Fx, s: &crate::settings::Settings) -> (PrunePlan, String) {
        let kept = kept_versions(&f.data, &MADDEN09, s, &f.emu).unwrap();
        let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
        let question = plan.question();
        apply_prune_unlocked(&plan).unwrap();
        assert!(!side(f).exists(), "the side folder goes, as before");
        (plan, question)
    }

    /// installed() with the record a downloader writes since 2026-12-09
    /// (v2): it also lists the side folder's alternates/alt.png. With the v1
    /// record installed() writes, alt.png (outside MODS) is the player's.
    fn installed_v2(extra: &[(&str, &[u8])]) -> (Fx, crate::settings::Settings) {
        let (f, s) = installed(true, COMMIT, extra);
        let m = side(&f).join(".pack-mods-manifest.json");
        let alt = format!("{{\"path\":\"alternates/alt.png\",\"size\":4,\"sha256\":\"{}\"}},", sha(&[7u8; 4]));
        let text = std::fs::read_to_string(&m)
            .unwrap()
            .replace("mdl.ps2.pack-mods-manifest.v1", "mdl.ps2.pack-mods-manifest.v2")
            .replace("\"files\":[", &format!("\"files\":[{alt}"));
        std::fs::write(&m, text).unwrap();
        (f, s)
    }

    /// Every team file unchanged: all deleted, nothing set aside, and all of
    /// it freed. (2026-12-09: the v2 record, which also lists alternates/.)
    #[test]
    fn mods_manifest_all_unchanged_deletes_them_and_keeps_nothing() {
        assert_eq!(sha(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "the test's own hash");
        let (f, s) = installed_v2(&[]);
        let before = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap()[2].clone();
        let (plan, q) = prune_061(&f, &s);
        assert!(q.contains("3 of the Deluxe team's mod files") && q.contains("Nothing of yours"), "{q}");
        assert!(!q.contains("Kept, not removed"), "{q}");
        assert!(!aside(&f).exists(), "nothing of the player's, so nothing set aside");
        assert_eq!(plan.bytes, before.disc_bytes + before.pack_bytes, "all of it is freed");
    }

    /// A file the player added to MODS (in a mod of their own and inside a
    /// team mod's folder) is kept; the team's files are deleted.
    #[test]
    fn mods_manifest_keeps_a_file_the_player_added() {
        let (f, s) = installed_v2(&[]);
        put(&side(&f).join("MODS/My Mod/replacements/mine.png"), 3);
        put(&side(&f).join("MODS/Team A/replacements/extra.png"), 3);
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("3 of the Deluxe team's mod files") && q.contains("2 file(s) of yours in its MODS folder"), "{q}");
        assert!(q.contains("launcher-kept_madden09deluxe-0-6-1--v3"), "{q}");
        let kept: Vec<String> = entries(&aside(&f)).into_iter().collect();
        assert_eq!(kept, ["MODS/My Mod/replacements/mine.png", "MODS/Team A/replacements/extra.png"]);
        assert!(!aside(&f).join("MODS/Team B").exists(), "a folder left empty is removed");
    }

    /// A team file the player changed (same size, other bytes) is theirs now: kept.
    #[test]
    fn mods_manifest_keeps_a_team_file_the_player_edited() {
        let (f, s) = installed_v2(&[]);
        std::fs::write(side(&f).join(TEAM[0]), b"EDIT-A").unwrap();
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("2 of the Deluxe team's mod files") && q.contains("1 file(s) of yours in its MODS folder"), "{q}");
        let kept: Vec<String> = entries(&aside(&f)).into_iter().collect();
        assert_eq!(kept, [TEAM[0]]);
        assert_eq!(std::fs::read(aside(&f).join(TEAM[0])).unwrap(), b"EDIT-A");
    }

    /// No manifest (every install before it): the whole MODS folder is set
    /// aside, as before, and the question says why.
    #[test]
    fn mods_manifest_missing_keeps_the_whole_mods_folder() {
        let (f, s) = installed(false, COMMIT, &[]);
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("its MODS folder, whole (no record of the Deluxe team's mod files"), "{q}");
        let kept: Vec<String> = entries(&aside(&f)).into_iter().collect();
        // 2026-12-09: the whole side folder is set aside, alternates/ too.
        let mut team: Vec<String> = TEAM.iter().map(|p| p.to_string()).chain(["alternates/alt.png".to_string()]).collect();
        team.sort();
        assert_eq!(kept, team);
    }

    /// A manifest for another commit than the install record: not used.
    #[test]
    fn mods_manifest_for_another_commit_is_not_used() {
        let (f, s) = installed(true, "1111111111111111111111111111111111111111", &[]);
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("is for another install"), "{q}");
        // 2026-12-09: 4, alternates/alt.png is kept with the side folder too (was 3).
        assert_eq!(entries(&aside(&f)).len(), 4, "the team's files are kept with the folder");
    }

    /// One path outside MODS/ (parent steps, absolute, a backslash, another
    /// folder) and none of the manifest is trusted: nothing outside is
    /// touched, the whole MODS folder is kept.
    #[test]
    fn mods_manifest_with_an_escaping_path_is_not_used() {
        let probe = fx().0;
        let abs = probe.emu.join("textures/SLUS-21770/escape.txt").to_string_lossy().into_owned();
        drop(probe);
        for bad in ["MODS/../../escape.txt", "MODS/Team A/../../../escape.txt", abs.as_str(), "MODS\\..\\..\\escape.txt", "alternates/alt.png", "MODS/./Team B/b.png"] {
            let bad_bytes: &[u8] = if bad == "alternates/alt.png" { &[7u8; 4] } else { b"ESC" };
            let (f, s) = installed(true, COMMIT, &[(bad, bad_bytes)]);
            let escape = f.emu.join("textures/SLUS-21770/escape.txt");
            std::fs::write(&escape, b"ESC").unwrap();
            let abs_here = escape.to_string_lossy().into_owned();
            if bad == abs {
                // Point it at this fixture's own file.
                let m = side(&f).join(".pack-mods-manifest.json");
                let text = std::fs::read_to_string(&m).unwrap().replace(&abs, &abs_here);
                std::fs::write(&m, text).unwrap();
            }
            let (_, q) = prune_061(&f, &s);
            assert!(q.contains("cannot be used"), "{bad}: {q}");
            assert!(escape.exists(), "{bad}: a file outside MODS was deleted");
            // 2026-12-09: 4, alternates/alt.png is kept with the side folder too (was 3).
            assert_eq!(entries(&aside(&f)).len(), 4, "{bad}: the team's files are kept with the folder");
        }
    }

    /// A link in MODS (to a folder or a file outside), listed with matching
    /// bytes, is never followed: what it points at stays, the link is kept
    /// as the player's, and the team's own files are still deleted.
    #[cfg(unix)]
    #[test]
    fn mods_manifest_never_follows_a_link() {
        let (f, s) = installed_v2(&[("MODS/Link Mod/o.png", b"OUT"), ("MODS/Team B/l.png", b"OUT")]);
        let outside = f._dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("o.png"), b"OUT").unwrap();
        std::os::unix::fs::symlink(&outside, side(&f).join("MODS/Link Mod")).unwrap();
        std::os::unix::fs::symlink(outside.join("o.png"), side(&f).join("MODS/Team B/l.png")).unwrap();
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("3 of the Deluxe team's mod files") && q.contains("2 file(s) of yours in its MODS folder"), "{q}");
        assert_eq!(std::fs::read(outside.join("o.png")).unwrap(), b"OUT", "a link was followed");
        let kept: Vec<String> = entries(&aside(&f)).into_iter().collect();
        assert_eq!(kept, ["MODS/Link Mod", "MODS/Team B/l.png"]);
        assert!(std::fs::symlink_metadata(aside(&f).join("MODS/Link Mod")).unwrap().file_type().is_symlink());
    }

    // ----------------------------------------------- four fixes from an independent review

    /// (b) A record and manifest the pack shipped itself can agree on the
    /// commit; a manifest whose version is not the install record's is not
    /// used, and the whole MODS folder is kept.
    #[test]
    fn mods_manifest_for_another_version_is_not_used() {
        let (f, s) = installed(true, COMMIT, &[]);
        let m = side(&f).join(".pack-mods-manifest.json");
        let text = std::fs::read_to_string(&m).unwrap().replace("\"version\":\"0.6.1-beta\"", "\"version\":\"9.9.9\"");
        assert!(text.contains("9.9.9"), "fixture: the version was changed");
        std::fs::write(&m, text).unwrap();
        let (_, q) = prune_061(&f, &s);
        assert!(q.contains("is for another install"), "{q}");
        // 2026-12-09: 4, alternates/alt.png is kept with the side folder too (was 3).
        assert_eq!(entries(&aside(&f)).len(), 4, "the team's files are kept with the folder");
    }

    /// (c) A folder the player made in MODS stays, empty or not, at the top
    /// or inside a team mod's folder; a team folder the prune emptied goes,
    /// up to MODS.
    #[test]
    fn mods_prune_keeps_the_players_empty_folders_and_removes_emptied_team_folders() {
        let (f, s) = installed(true, COMMIT, &[]);
        std::fs::create_dir_all(side(&f).join("MODS/Empty Mine")).unwrap();
        std::fs::create_dir_all(side(&f).join("MODS/Team A/Mine Too")).unwrap();
        let (_, q) = prune_061(&f, &s);
        let kept = aside(&f).join("MODS");
        assert!(kept.join("Empty Mine").is_dir(), "the player's empty folder was removed:\n{q}");
        assert!(kept.join("Team A/Mine Too").is_dir(), "the player's empty folder in a team folder was removed");
        assert!(!kept.join("Team A/replacements").exists(), "a team folder the prune emptied stays");
        assert!(!kept.join("Team B").exists() && !kept.join("m").exists(), "team folders the prune emptied stay");
        assert!(entries(&kept).is_empty(), "no file is kept: {:?}", entries(&kept));
        assert!(q.contains("2 empty folder(s) of yours in its MODS folder"), "{q}");
    }

    /// (d) The side folder is deleted with what it holds besides MODS; the
    /// question names those entries, a few, then how many more.
    #[test]
    fn the_question_names_what_the_side_folder_holds_besides_mods() {
        let (f, s) = installed(true, COMMIT, &[]);
        let side = side(&f);
        for name in ["09JSGME.exe", "JSGME README.txt", "Memcard and Max files for MODS/card.ps2", "my-notes.txt", "x1.txt", "x2.txt"] {
            put(&side.join(name), 2);
        }
        let (_, q) = prune_061(&f, &s);
        // 2026-12-09: the side folder is no longer deleted whole; it goes once empty.
        let line = q.lines().find(|l| l.contains("is removed once it is empty")).unwrap_or_else(|| panic!("no line about the side folder:\n{q}"));
        // Compared with '/' between parts: on Windows the question prints '\\'.
        assert!(line.replace('\\', "/").contains(&side.display().to_string().replace('\\', "/")), "{line}");
        for named in ["09JSGME.exe", "JSGME README.txt", "Memcard and Max files for MODS/", "alternates/", "my-notes.txt", "x1.txt"] {
            assert!(line.contains(named), "{named} not named: {line}");
        }
        assert!(line.contains("and 1 more") && !line.contains("x2.txt"), "{line}");
        assert!(!line.contains(".pack-") && !line.contains("holds MODS/") && !line.contains(", MODS/"), "{line}");
    }

    // RACE-TEST-START
    /// (a) The race: a deterministic stand-in for another program renaming
    /// folders in MODS while a prune runs. Between the hash and the delete a
    /// test hook swaps one team folder with a real folder of the player's and
    /// replaces another with a link to files of the team's exact bytes outside.
    /// Nothing swapped in is deleted, and the team's files moved away are kept.
    #[cfg(unix)]
    mod race {
        use super::*;

        #[test]
        fn a_folder_swapped_between_the_hash_and_the_delete_is_never_deleted_through() {
            let (f, s) = installed(true, COMMIT, &[]);
            let outside = f._dir.path().join("outside");
            std::fs::create_dir_all(outside.join("swap/replacements")).unwrap();
            std::fs::write(outside.join("swap/replacements/a.png"), b"PLAYER").unwrap();
            std::fs::create_dir_all(outside.join("victim")).unwrap();
            std::fs::write(outside.join("victim/b.png"), b"TEAM-B").unwrap();
            let o = outside.clone();
            let mut swaps = 0;
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |root: &Path, relative: &str| {
                    let mods = root.join("MODS");
                    if relative == TEAM[0] {
                        std::fs::rename(mods.join("Team A"), o.join("tmp")).unwrap();
                        std::fs::rename(o.join("swap"), mods.join("Team A")).unwrap();
                        std::fs::rename(o.join("tmp"), o.join("swap")).unwrap();
                        swaps += 1;
                    } else if relative == TEAM[1] {
                        std::fs::rename(mods.join("Team B"), o.join("real-b")).unwrap();
                        std::os::unix::fs::symlink(o.join("victim"), mods.join("Team B")).unwrap();
                        swaps += 1;
                    }
                    assert!(swaps <= 2);
                }))
            });
            let (_, q) = prune_061(&f, &s);
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            let kept = aside(&f).join("MODS");
            assert_eq!(std::fs::read(kept.join("Team A/replacements/a.png")).unwrap(), b"PLAYER", "the swapped-in file was deleted:\n{q}");
            assert_eq!(std::fs::read(outside.join("victim/b.png")).unwrap(), b"TEAM-B", "a file outside was deleted through a link");
            assert_eq!(std::fs::read(outside.join("swap/replacements/a.png")).unwrap(), b"TEAM-A", "the team file moved away: kept on doubt");
            assert_eq!(std::fs::read(outside.join("real-b/b.png")).unwrap(), b"TEAM-B", "the team file moved away: kept on doubt");
            assert!(std::fs::symlink_metadata(kept.join("Team B")).unwrap().file_type().is_symlink(), "the link is kept");
            assert!(!kept.join("m").exists(), "the file no one touched is still deleted");
        }
    }
    // RACE-TEST-END

    // ATTACK-TESTS-START
    /// Attacks on the delete, made into tests with assertions. a2 and a4
    /// fail on a delete by name and pass with the delete through a private
    /// name; the others are kept as regression tests.
    #[cfg(any(unix, windows))]
    mod attacks {
        use super::super::*;
        use std::path::{Path, PathBuf};

        fn sha(bytes: &[u8]) -> String {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(bytes))
        }

        fn write(p: &Path, b: &[u8]) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        }

        const COMMIT: &str = "0a171c87a3c926986e335d232d46bd11938a7077";

        /// textures/SLUS-21770/{replacements/<base>--v3/, <base>/ with record + manifest of `team`}.
        fn layout(team: &[(&str, &[u8])]) -> (tempfile::TempDir, PathBuf, PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let slus = dir.path().join("textures/SLUS-21770");
            let pack = slus.join("replacements/madden09deluxe-0-6-1--v3");
            write(&pack.join("a/tex.png"), b"PACKTEX");
            let side = slus.join("madden09deluxe-0-6-1");
            write(
                &side.join(".pack-install.json"),
                format!("{{\"base\":\"madden09deluxe-0-6-1\",\"gitRef\":\"v0.6.1-beta\",\"commit\":\"{COMMIT}\",\"version\":\"0.6.1-beta\",\"folder\":\"madden09deluxe-0-6-1--v3\"}}").as_bytes(),
            );
            let mut files = Vec::new();
            for (p, b) in team {
                write(&side.join(p), b);
                files.push(format!("{{\"path\":{p:?},\"size\":{},\"sha256\":\"{}\"}}", b.len(), sha(b)));
            }
            write(
                &side.join(".pack-mods-manifest.json"),
                format!("{{\"schema\":\"mdl.ps2.pack-mods-manifest.v1\",\"base\":\"madden09deluxe-0-6-1\",\"commit\":\"{COMMIT}\",\"version\":\"0.6.1-beta\",\"files\":[{}]}}", files.join(",")).as_bytes(),
            );
            (dir, pack, side)
        }

        /// The same two calls plan_prune makes for each pack (kept, sides).
        fn plan_for(pack: &Path) -> PrunePlan {
            PrunePlan {
                versions: vec![],
                packs: vec![pack.to_path_buf()],
                packs_kept: vec![],
                kept: players_files(pack).into_iter().collect(),
                sides: side_folder(pack).into_iter().collect(),
                bytes: 0,
            }
        }

        fn one_team_file(root: &Path, rel: &str) -> TeamMods {
            write(&root.join(rel), b"TEAM-A");
            TeamMods {
                side: root.to_path_buf(),
                files: vec![(rel.into(), 6, sha(b"TEAM-A"))],
                bytes: 6,
                yours: 0,
                empty_folders: 0,
                yours_beside: 0,
                empty_folders_beside: 0,
                whole_side: true,
                read_only: 0,
            }
        }

        /// Names the prune left at a private name under `root`.
        fn private_names(root: &Path) -> Vec<String> {
            let mut out = Vec::new();
            let mut stack = vec![root.to_path_buf()];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    if e.file_type().unwrap().is_dir() {
                        stack.push(e.path());
                    }
                    if e.file_name().to_string_lossy().starts_with(".mdl-prune-") {
                        out.push(e.path().display().to_string());
                    }
                }
            }
            out
        }

        /// a1: a file the player put in the side folder outside MODS (in
        /// alternates/). Updated 2026-12-09 (keep them): the record (v1 here) lists MODS only, so alternates/ is
        /// set aside whole, the player's file and the unlisted team file
        /// with it; the side folder goes once empty. The question names
        /// "alternates/". The player's mod in MODS is kept, the team's file
        /// is not.
        #[test]
        fn a1_a_players_file_in_the_side_folders_alternates_goes_with_it() {
            let (_d, pack, side) = layout(&[("MODS/Team A/a.png", b"TEAM-A")]);
            write(&side.join("alternates/team-alt.png"), b"TEAMALT");
            write(&side.join("alternates/MY-OWN-ALT.png"), b"PLAYER'S OWN WORK");
            write(&side.join("MODS/Mine/mine.png"), b"PLAYER MOD");
            let plan = plan_for(&pack);
            assert_eq!(plan.sides[0].others, ["alternates/"], "what the question names");
            apply_prune_unlocked(&plan).unwrap();
            let kept_root = side.parent().unwrap().join("launcher-kept_madden09deluxe-0-6-1--v3/madden09deluxe-0-6-1");
            assert!(!side.exists(), "the side folder goes once empty");
            assert_eq!(std::fs::read(kept_root.join("alternates/MY-OWN-ALT.png")).unwrap(), b"PLAYER'S OWN WORK", "the player's file is kept (2.4)");
            assert_eq!(std::fs::read(kept_root.join("alternates/team-alt.png")).unwrap(), b"TEAMALT", "a v1 record does not cover it");
            assert_eq!(std::fs::read(kept_root.join("MODS/Mine/mine.png")).unwrap(), b"PLAYER MOD");
            assert!(!kept_root.join("MODS/Team A/a.png").exists());
        }

        /// a2: the player writes into the team file in place (same inode)
        /// after the hash: the delete hashes again through its handle once
        /// the file is at its private name, sees other bytes, and keeps it.
        #[cfg(unix)]
        #[test]
        fn a2_an_in_place_write_after_the_hash_is_kept() {
            let root = tempfile::tempdir().unwrap();
            let rel = "MODS/Team A/a.png";
            let t = one_team_file(root.path(), rel);
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(|root: &Path, rel: &str| {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(root.join(rel)).unwrap();
                    f.write_all(b"PLAYER EDITED THIS FILE").unwrap();
                }))
            });
            let freed = delete_team_files(root.path(), &t).unwrap();
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            assert_eq!(freed, 0, "the edited file was deleted");
            assert_eq!(std::fs::read(root.path().join(rel)).unwrap(), b"PLAYER EDITED THIS FILE");
            assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
        }

        /// a3 (a2's negative control): a rename-over (new inode) after the
        /// hash: the player's file is kept at its name.
        #[cfg(unix)]
        #[test]
        fn a3_a_rename_over_after_the_hash_is_kept() {
            let root = tempfile::tempdir().unwrap();
            let rel = "MODS/Team A/a.png";
            let t = one_team_file(root.path(), rel);
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(|root: &Path, rel: &str| {
                    std::fs::write(root.join("decoy"), b"PLAYER").unwrap();
                    std::fs::rename(root.join("decoy"), root.join(rel)).unwrap();
                }))
            });
            let freed = delete_team_files(root.path(), &t).unwrap();
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            assert_eq!(freed, 0);
            assert_eq!(std::fs::read(root.path().join(rel)).unwrap(), b"PLAYER");
            assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
        }

        /// a4: a racer renames a player's file over the team file's name at
        /// a random moment while the check and the delete run. A loss: the
        /// delete said it deleted, the rename happened, and nothing is left
        /// at the name. `A4_ITERS` sets the count; 20,000 by default.
        #[test]
        fn a4_a_rename_over_race_never_deletes_the_players_file() {
            use std::sync::{Arc, Barrier};
            let root = tempfile::tempdir().unwrap();
            let rel = "MODS/Team A/replacements/x/a.png";
            let p = root.path().join(rel);
            let decoy = root.path().join("MODS/Team A/replacements/x/decoy");
            let sum = sha(b"TEAM-A");
            let mut ns = Vec::new();
            for _ in 0..200 {
                write(&p, b"TEAM-A");
                let t0 = std::time::Instant::now();
                let h = unchanged(root.path(), rel, 6, &sum).unwrap();
                assert!(h.delete().unwrap());
                ns.push(t0.elapsed().as_nanos() as u64);
            }
            ns.sort();
            let window = ns[ns.len() / 2];
            let iters: u64 = std::env::var("A4_ITERS").ok().and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let (mut losses, mut kept_ok, mut deleted_ok, mut unl_before, mut leftovers) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for i in 0..iters {
                write(&p, b"TEAM-A");
                write(&decoy, b"PLAYER-OWN");
                let b = Arc::new(Barrier::new(2));
                let (b2, d2, p2) = (b.clone(), decoy.clone(), p.clone());
                let delay = (i.wrapping_mul(2654435761) % (window * 2 + 1)) as u128;
                let racer = std::thread::spawn(move || {
                    b2.wait();
                    let t0 = std::time::Instant::now();
                    while t0.elapsed().as_nanos() < delay {
                        std::hint::spin_loop();
                    }
                    std::fs::rename(&d2, &p2).is_ok()
                });
                b.wait();
                let res = unchanged(root.path(), rel, 6, &sum).map(|h| h.delete().unwrap());
                let renamed = racer.join().unwrap();
                let at_name = std::fs::read(&p).ok();
                match (res, renamed, at_name.as_deref()) {
                    (Some(true), true, None) => losses += 1,
                    (Some(true), true, Some(b"PLAYER-OWN")) => unl_before += 1,
                    (Some(false), _, _) | (None, _, _) => kept_ok += 1,
                    _ => deleted_ok += 1,
                }
                if let Some(parent) = p.parent() {
                    for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
                        if e.file_name().to_string_lossy().starts_with(".mdl-prune-") {
                            leftovers += 1;
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
                let _ = std::fs::remove_file(&p);
                let _ = std::fs::remove_file(&decoy);
            }
            println!(
                "A4 RESULT: iters={iters} median_window_ns={window} LOSSES(player file unlinked)={losses} unlinked_team_then_player_renamed_in={unl_before} kept={kept_ok} other={deleted_ok} leftovers={leftovers}"
            );
            assert_eq!(losses, 0, "the player's file was deleted in {losses} of {iters} trials");
            assert_eq!(leftovers, 0, "a file was left at a private name");
            assert!(kept_ok > 0 && unl_before > 0, "the racer never landed on both sides of the delete: not a race");
        }

        /// a5: a hard link: only the MODS name goes; the player's other name
        /// still holds the bytes.
        #[test]
        fn a5_a_hard_links_other_name_survives() {
            let root = tempfile::tempdir().unwrap();
            let rel = "MODS/Team A/a.png";
            let t = one_team_file(root.path(), rel);
            std::fs::hard_link(root.path().join(rel), root.path().join("players-backup.png")).unwrap();
            assert_eq!(delete_team_files(root.path(), &t).unwrap(), 6);
            assert!(!root.path().join(rel).exists());
            assert_eq!(std::fs::read(root.path().join("players-backup.png")).unwrap(), b"TEAM-A");
        }

        /// a6: the player's empty folders (in a team folder, and at the MODS
        /// top) stay; a team-only chain goes.
        #[test]
        fn a6_the_players_folders_stay_and_a_team_only_chain_goes() {
            let (_d, pack, side) = layout(&[("MODS/Team A/replacements/a.png", b"TEAM-A"), ("MODS/Team B/deep/er/b.png", b"TEAM-B")]);
            std::fs::create_dir_all(side.join("MODS/Team A/replacements/players-empty")).unwrap();
            std::fs::create_dir_all(side.join("MODS/Players Empty")).unwrap();
            apply_prune_unlocked(&plan_for(&pack)).unwrap();
            let k = side.parent().unwrap().join("launcher-kept_madden09deluxe-0-6-1--v3/madden09deluxe-0-6-1/MODS");
            assert!(k.join("Team A/replacements/players-empty").is_dir());
            assert!(k.join("Players Empty").is_dir());
            assert!(!k.join("Team A/replacements/a.png").exists());
            assert!(!k.join("Team B").exists());
        }

        /// a7: the move of MODS to the kept folder fails (its target
        /// appeared after the plan): an error, and nothing is deleted.
        #[test]
        fn a7_a_failed_mods_move_deletes_nothing() {
            let (_d, pack, side) = layout(&[("MODS/Team A/a.png", b"TEAM-A")]);
            write(&side.join("MODS/Mine/mine.png"), b"PLAYER MOD");
            let plan = plan_for(&pack);
            write(&plan.kept[0].side_aside.join("MODS/blocker/x"), b"x");
            assert!(apply_prune_unlocked(&plan).is_err());
            assert!(side.join("MODS/Team A/a.png").exists() && side.join("MODS/Mine/mine.png").exists());
            assert!(pack.exists() && side.exists());
        }

        /// a8: a crash between the hash and the delete of the second team
        /// file, then a fresh plan and apply: the player's mod survives in
        /// the kept folder, and the undeleted team file is kept (the safe way).
        #[test]
        fn a8_a_crash_mid_delete_then_a_rerun_keeps_the_players_mod() {
            let (_d, pack, side) = layout(&[("MODS/Team A/a.png", b"TEAM-A"), ("MODS/Team B/b.png", b"TEAM-B")]);
            write(&side.join("MODS/Mine/mine.png"), b"PLAYER MOD");
            let plan = plan_for(&pack);
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(|_root: &Path, rel: &str| {
                    if rel.contains("Team B") {
                        panic!("simulated crash between hash and delete");
                    }
                }))
            });
            let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply_prune_unlocked(&plan))).is_err();
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            drop(plan);
            assert!(crashed);
            let kept_root = side.parent().unwrap().join("launcher-kept_madden09deluxe-0-6-1--v3/madden09deluxe-0-6-1");
            assert!(apply_prune_unlocked(&plan_for(&pack)).is_ok());
            assert!(!side.exists() && !pack.exists());
            assert_eq!(std::fs::read(kept_root.join("MODS/Mine/mine.png")).unwrap(), b"PLAYER MOD");
            assert!(kept_root.join("MODS/Team B/b.png").exists());
            assert!(private_names(&kept_root).is_empty(), "{:?}", private_names(&kept_root));
        }

        /// a9: manifest paths that are not a plain path under MODS/ are refused.
        #[test]
        fn a9_manifest_path_forms_are_refused() {
            for p in ["MODS//x.png", "MODS/./x.png", "MODS/../x.png", "MODS/a\\b.png", "mods/x.png", "MODS/x.png/", "MODS"] {
                assert!(!safe_manifest_path(p), "{p:?}");
            }
            assert!(safe_manifest_path("MODS/Team A/x.png"), "the positive control");
        }
    }
    // ATTACK-TESTS-END

    // SIDE-FOLDER-TESTS-START
    /// The side folder beyond MODS (keep the player's files there). These use only what the
    /// prune had before (kept_versions, plan_prune, apply_prune_unlocked, the
    /// files on disk), so they compile against the earlier prune and failed on it.
    #[cfg(any(unix, windows))]
    mod side_folder {
        use super::*;

        const V2: &str = "mdl.ps2.pack-mods-manifest.v2";
        /// The team's files beside MODS (alternates/alt.png is installed()'s).
        const BESIDE: &[(&str, &[u8])] = &[
            ("09JSGME.exe", b"JSGME"),
            ("JSGME README.txt", b"README"),
            ("Memcard and Max files for MODS/team-card.ps2", b"TEAMCARD"),
        ];
        /// The player's files beside MODS.
        const PLAYERS: &[(&str, &[u8])] = &[
            ("Memcard and Max files for MODS/my-save.ps2", b"PLAYER SAVE"),
            ("alternates/mine-alt.png", b"PLAYER ALT"),
            ("my-notes.txt", b"PLAYER NOTES"),
        ];

        fn entry(p: &str, bytes: &[u8]) -> String {
            format!("{{\"path\":{p:?},\"size\":{},\"sha256\":\"{}\"}}", bytes.len(), sha(bytes))
        }

        fn write(p: &Path, b: &[u8]) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        }

        /// installed() with the team's files beside MODS and the player's,
        /// and a record of `schema` (v1: TEAM; v2: TEAM, BESIDE, alt.png and
        /// `extra`), or none.
        fn team_side(schema: Option<&str>, extra: &[(&str, &[u8])]) -> (Fx, crate::settings::Settings) {
            let (f, s) = installed(schema.is_some(), COMMIT, &[]);
            let side = side(&f);
            for (p, b) in BESIDE.iter().chain(PLAYERS) {
                write(&side.join(p), b);
            }
            if let Some(schema) = schema {
                let m = side.join(".pack-mods-manifest.json");
                let mut text = std::fs::read_to_string(&m).unwrap().replace("mdl.ps2.pack-mods-manifest.v1", schema);
                if schema == V2 {
                    let alt: &[u8] = &[7u8; 4];
                    let listed: Vec<String> =
                        BESIDE.iter().chain(extra).map(|(p, b)| entry(p, b)).chain([entry("alternates/alt.png", alt)]).collect();
                    text = text.replace("\"files\":[", &format!("\"files\":[{},", listed.join(",")));
                }
                std::fs::write(&m, text).unwrap();
            }
            (f, s)
        }

        fn set(paths: &[&str]) -> std::collections::BTreeSet<String> {
            paths.iter().map(|p| p.to_string()).collect()
        }

        fn players_kept(f: &Fx) {
            for (p, b) in PLAYERS {
                assert_eq!(std::fs::read(aside(f).join(p)).unwrap_or_default(), *b, "{p}: the player's file was not kept");
            }
        }

        /// s1: with the v2 record, every file the player put beside MODS (a
        /// saved memory card, a file in alternates/, loose notes) is kept at
        /// its own path in the kept folder; the team's files there are deleted.
        #[test]
        fn s1_v2_keeps_the_players_files_beside_mods_and_deletes_the_teams() {
            let (f, s) = team_side(Some(V2), &[]);
            let (_, q) = prune_061(&f, &s);
            let want: Vec<&str> = PLAYERS.iter().map(|(p, _)| *p).collect();
            assert_eq!(entries(&aside(&f)), set(&want), "{q}");
            players_kept(&f);
            assert!(q.contains("3 file(s) of yours beside its MODS folder"), "{q}");
        }

        /// s2: a v1 record (an older downloader) lists MODS only: everything
        /// beside MODS is the player's and set aside, the team's files there
        /// too; the team's unchanged files in MODS are still deleted.
        #[test]
        fn s2_a_mods_only_record_sets_everything_beside_mods_aside() {
            let (f, s) = team_side(Some("mdl.ps2.pack-mods-manifest.v1"), &[]);
            let (_, q) = prune_061(&f, &s);
            let mut want: Vec<&str> = PLAYERS.iter().chain(BESIDE).map(|(p, _)| *p).collect();
            want.push("alternates/alt.png");
            assert_eq!(entries(&aside(&f)), set(&want), "{q}");
            players_kept(&f);
        }

        /// s3: no record at all: the whole side folder is set aside, MODS and
        /// everything beside it; nothing in it is deleted.
        #[test]
        fn s3_no_record_sets_the_whole_side_folder_aside() {
            let (f, s) = team_side(None, &[]);
            let (_, q) = prune_061(&f, &s);
            let mut want: Vec<&str> = PLAYERS.iter().chain(BESIDE).map(|(p, _)| *p).collect();
            want.push("alternates/alt.png");
            want.extend(TEAM);
            assert_eq!(entries(&aside(&f)), set(&want), "{q}");
            players_kept(&f);
        }

        /// s4: the side folder is removed only once it is empty: a file put
        /// in it while the prune runs stays there; the records go.
        #[test]
        fn s4_the_side_folder_is_removed_only_once_empty() {
            let (f, s) = team_side(Some(V2), &[]);
            let side = side(&f);
            let late = side.join("late-save.ps2");
            let l = late.clone();
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |_root: &Path, _rel: &str| {
                    if !l.exists() {
                        std::fs::write(&l, b"LATE").unwrap();
                    }
                }))
            });
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let r = apply_prune_unlocked(&plan);
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            r.unwrap();
            assert_eq!(std::fs::read(&late).unwrap_or_default(), b"LATE", "a file put in the side folder was deleted");
            assert!(!side.join(".pack-install.json").exists() && !side.join(".pack-mods-manifest.json").exists(), "the records stay");
            players_kept(&f);
        }

        /// s5: a v2 record with one path it may not list (a record name at
        /// the top in another case, parent steps, a backslash) is not used:
        /// the whole side folder is set aside.
        #[test]
        fn s5_a_v2_record_with_a_bad_path_is_not_used() {
            for bad in [".PACK-INSTALL.JSON", "alternates/../../escape.txt", "alternates\\..\\x", "/abs.txt", "alternates//alt.png"] {
                let (f, s) = team_side(Some(V2), &[(bad, b"X")]);
                let (_, q) = prune_061(&f, &s);
                assert!(q.contains("cannot be used"), "{bad}: {q}");
                assert_eq!(entries(&aside(&f)).len(), PLAYERS.len() + BESIDE.len() + 1 + TEAM.len(), "{bad}: not everything was kept");
                players_kept(&f);
            }
        }

        /// s6: a link beside MODS, listed with the bytes it points at, is
        /// never followed: kept as a link, its target untouched.
        #[cfg(unix)]
        #[test]
        fn s6_a_link_beside_mods_is_never_followed() {
            let (f, s) = team_side(Some(V2), &[("alternates/link.png", b"OUT"), ("linked-dir/o.png", b"OUT")]);
            let outside = f._dir.path().join("outside");
            write(&outside.join("o.png"), b"OUT");
            std::os::unix::fs::symlink(outside.join("o.png"), side(&f).join("alternates/link.png")).unwrap();
            std::os::unix::fs::symlink(&outside, side(&f).join("linked-dir")).unwrap();
            let (_, q) = prune_061(&f, &s);
            assert_eq!(std::fs::read(outside.join("o.png")).unwrap(), b"OUT", "a link was followed");
            assert!(std::fs::symlink_metadata(aside(&f).join("alternates/link.png")).unwrap().file_type().is_symlink(), "{q}");
            assert!(std::fs::symlink_metadata(aside(&f).join("linked-dir")).unwrap().file_type().is_symlink(), "{q}");
            players_kept(&f);
        }

        /// s7: a team file beside MODS the player changed is theirs: kept
        /// with their bytes.
        #[test]
        fn s7_a_team_file_beside_mods_the_player_edited_is_kept() {
            let (f, s) = team_side(Some(V2), &[]);
            write(&side(&f).join("alternates/alt.png"), b"EDIT");
            write(&side(&f).join("09JSGME.exe"), b"EDITS");
            let _ = prune_061(&f, &s);
            assert_eq!(std::fs::read(aside(&f).join("alternates/alt.png")).unwrap_or_default(), b"EDIT");
            assert_eq!(std::fs::read(aside(&f).join("09JSGME.exe")).unwrap_or_default(), b"EDITS");
            assert!(!aside(&f).join("JSGME README.txt").exists(), "the unchanged team file goes");
            players_kept(&f);
        }

        /// s8: the player's empty folders beside MODS stay; a team folder
        /// the prune emptied goes.
        #[test]
        fn s8_the_players_empty_folders_beside_mods_stay() {
            let (f, s) = installed(true, COMMIT, &[]);
            let m = side(&f).join(".pack-mods-manifest.json");
            let text = std::fs::read_to_string(&m)
                .unwrap()
                .replace("mdl.ps2.pack-mods-manifest.v1", V2)
                .replace("\"files\":[", &format!("\"files\":[{},", entry("alternates/alt.png", &[7u8; 4])));
            std::fs::write(&m, text).unwrap();
            std::fs::create_dir_all(side(&f).join("My Empty")).unwrap();
            std::fs::create_dir_all(side(&f).join("Memcard and Max files for MODS")).unwrap();
            let _ = prune_061(&f, &s);
            assert!(aside(&f).join("My Empty").is_dir(), "the player's empty folder was removed");
            assert!(aside(&f).join("Memcard and Max files for MODS").is_dir(), "the player's empty folder was removed");
            assert!(!aside(&f).join("alternates").exists(), "the team folder the prune emptied stays");
        }
    }
    // SIDE-FOLDER-TESTS-END

    // PACK-FOLDER-TESTS-START
    /// The pack folder outside user-customs (keep the player's files there). Self-contained: they
    /// write the downloader's pack-folder record themselves and use only what
    /// the prune had before (kept_versions, plan_prune, apply_prune_unlocked,
    /// the question, the files on disk), so they compile against the earlier
    /// prune and failed on it (p10 held and is kept as a regression test).
    #[cfg(any(unix, windows))]
    mod pack_folder {
        use super::*;
        #[cfg(unix)] use std::os::unix::ffi::OsStrExt;

        /// The team's files in the pack folder besides fx()'s a/x.png.
        const PACK_TEAM: &[(&str, &[u8])] = &[("teams/t1.png", b"TEAM1"), ("teams/sub/t2.png", b"TEAM2"), ("top.png", b"TOP")];

        fn pack(f: &Fx) -> PathBuf {
            replacements_dir(&f.emu, "SLUS-21770").join("madden09deluxe-0-6-1--v3")
        }

        fn kept_pack(f: &Fx) -> PathBuf {
            f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3/pack folder")
        }

        fn write(p: &Path, b: &[u8]) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        }

        fn entry(p: &str, bytes: &[u8]) -> String {
            format!("{{\"path\":{p:?},\"size\":{},\"sha256\":\"{}\"}}", bytes.len(), sha(bytes))
        }

        /// installed_v2() with the team's files in the pack folder and, with
        /// `record`, the downloader's record of them (a/x.png, PACK_TEAM and
        /// `extra`) for `commit` and `version`.
        fn with_pack(record: bool, commit: &str, version: &str, extra: &[(&str, &[u8])]) -> (Fx, crate::settings::Settings) {
            let (f, s) = installed_v2(&[]);
            for (p, b) in PACK_TEAM {
                write(&pack(&f).join(p), b);
            }
            let m = side(&f).join(".pack-folder-manifest.json");
            let _ = std::fs::remove_file(&m);
            if record {
                let listed: Vec<String> =
                    [entry("a/x.png", &[7u8; 2000])].into_iter().chain(PACK_TEAM.iter().chain(extra).map(|(p, b)| entry(p, b))).collect();
                std::fs::write(
                    &m,
                    format!(
                        "{{\"schema\":\"mdl.ps2.pack-folder-manifest.v1\",\"base\":\"madden09deluxe-0-6-1\",\"commit\":\"{commit}\",\"version\":\"{version}\",\"files\":[{}]}}",
                        listed.join(",")
                    ),
                )
                .unwrap();
            }
            (f, s)
        }

        fn recorded() -> (Fx, crate::settings::Settings) {
            with_pack(true, COMMIT, "0.6.1-beta", &[])
        }

        fn set(paths: &[&str]) -> std::collections::BTreeSet<String> {
            paths.iter().map(|p| p.to_string()).collect()
        }

        /// What fx() and with_pack() put in the pack folder, all of it.
        fn whole_pack() -> Vec<&'static str> {
            let mut all: Vec<&str> = PACK_TEAM.iter().map(|(p, _)| *p).collect();
            all.push("a/x.png");
            all
        }

        /// p1: a texture the player dropped into the pack folder's teams/ is
        /// kept at its own path; the team's unchanged files are deleted; the
        /// pack folder goes; the question counts it.
        #[test]
        fn p1_a_texture_the_player_dropped_in_is_kept() {
            let (f, s) = recorded();
            write(&pack(&f).join("teams/mine.png"), b"PLAYER TEX");
            let (_, q) = prune_061(&f, &s);
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/mine.png"]), "{q}");
            assert_eq!(std::fs::read(kept_pack(&f).join("teams/mine.png")).unwrap(), b"PLAYER TEX");
            assert!(!pack(&f).exists(), "the pack folder stays");
            assert!(q.contains("1 file(s) of yours in its texture pack folder outside user-customs"), "{q}");
            assert!(q.contains("4 of the Deluxe team's texture files in its texture pack folder are deleted"), "{q}");
        }

        /// p2: a team texture the player edited in place is theirs: kept with
        /// their bytes; the unchanged ones go.
        #[test]
        fn p2_a_team_texture_the_player_edited_is_kept() {
            let (f, s) = recorded();
            write(&pack(&f).join("teams/t1.png"), b"EDITED");
            write(&pack(&f).join("top.png"), b"TOQ");
            let (_, q) = prune_061(&f, &s);
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/t1.png", "top.png"]), "{q}");
            assert_eq!(std::fs::read(kept_pack(&f).join("teams/t1.png")).unwrap(), b"EDITED");
            assert_eq!(std::fs::read(kept_pack(&f).join("top.png")).unwrap(), b"TOQ");
        }

        /// p3: a folder the player made (empty) is kept; a team folder the
        /// prune emptied goes.
        #[test]
        fn p3_the_players_empty_folders_stay_and_emptied_team_folders_go() {
            let (f, s) = recorded();
            std::fs::create_dir_all(pack(&f).join("teams/My Empty")).unwrap();
            std::fs::create_dir_all(pack(&f).join("Mine Empty")).unwrap();
            let (_, q) = prune_061(&f, &s);
            assert!(kept_pack(&f).join("teams/My Empty").is_dir(), "{q}");
            assert!(kept_pack(&f).join("Mine Empty").is_dir(), "{q}");
            assert!(!kept_pack(&f).join("teams/sub").exists() && !kept_pack(&f).join("a").exists(), "an emptied team folder stays");
            assert!(q.contains("2 empty folder(s) of yours in its texture pack folder"), "{q}");
            assert!(!pack(&f).exists());
        }

        /// p4: links in the pack folder (to a file outside, listed with its
        /// bytes, and to a folder) are never followed: kept as links, their
        /// targets untouched.
        #[cfg(unix)]
        #[test]
        fn p4_a_link_in_the_pack_folder_is_kept_and_never_followed() {
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[("teams/link.png", b"OUT"), ("linked-dir/o.png", b"OUT")]);
            let outside = f._dir.path().join("outside");
            write(&outside.join("o.png"), b"OUT");
            std::os::unix::fs::symlink(outside.join("o.png"), pack(&f).join("teams/link.png")).unwrap();
            std::os::unix::fs::symlink(&outside, pack(&f).join("linked-dir")).unwrap();
            let (_, q) = prune_061(&f, &s);
            assert_eq!(std::fs::read(outside.join("o.png")).unwrap(), b"OUT", "a link was followed");
            assert!(std::fs::symlink_metadata(kept_pack(&f).join("teams/link.png")).unwrap().file_type().is_symlink(), "{q}");
            assert!(std::fs::symlink_metadata(kept_pack(&f).join("linked-dir")).unwrap().file_type().is_symlink(), "{q}");
        }

        /// p5: a name that is not text is kept.
        #[cfg(unix)]
        #[test]
        fn p5_a_non_text_name_is_kept() {
            let (f, s) = recorded();
            let odd = std::ffi::OsStr::from_bytes(b"odd\xffname.png");
            write(&pack(&f).join("teams").join(odd), b"ODD");
            let (_, q) = prune_061(&f, &s);
            assert_eq!(std::fs::read(kept_pack(&f).join("teams").join(odd)).unwrap_or_default(), b"ODD", "{q}");
            assert!(q.contains("1 file(s) of yours in its texture pack folder"), "{q}");
        }

        /// p6: no record of the pack folder (every install before 2026-12-10):
        /// the whole pack folder outside user-customs is set aside, nothing
        /// in it deleted; user-customs still goes to replacements/.
        #[test]
        fn p6_no_record_sets_the_whole_pack_folder_aside() {
            let (f, s) = with_pack(false, COMMIT, "0.6.1-beta", &[]);
            write(&pack(&f).join("- 1 2 user-customs/mine.png"), b"MY CUSTOM");
            let (_, q) = prune_061(&f, &s);
            assert_eq!(entries(&kept_pack(&f)), set(&whole_pack()), "{q}");
            assert!(q.contains("its texture pack folder outside user-customs, whole (no record of the Deluxe team's texture files"), "{q}");
            let uc = f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3/replacements/- 1 2 user-customs/mine.png");
            assert_eq!(std::fs::read(uc).unwrap_or_default(), b"MY CUSTOM");
            assert!(!pack(&f).exists());
        }

        /// p7: a record for another commit or version (a sync since the
        /// install) is not used: the whole pack folder is set aside.
        #[test]
        fn p7_a_record_for_another_install_is_not_used() {
            for (commit, version) in [("b1b2b3b4b5b6b7b8b9b0c1c2c3c4c5c6c7c8c9c0", "0.6.1-beta"), (COMMIT, "0.6.2-beta"), ("", "0.6.1-beta")] {
                let (f, s) = with_pack(true, commit, version, &[]);
                let (_, q) = prune_061(&f, &s);
                assert_eq!(entries(&kept_pack(&f)), set(&whole_pack()), "{commit} {version}: {q}");
            }
        }

        /// p8: a record with one path it may not list (parent steps, a
        /// backslash, an absolute path, an empty part), or of another schema,
        /// is not used at all.
        #[test]
        fn p8_a_record_with_a_bad_path_or_schema_is_not_used() {
            for bad in ["teams/../../escape.png", "teams\\..\\x", "/abs.png", "teams//t1.png"] {
                let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[(bad, b"X")]);
                let (_, q) = prune_061(&f, &s);
                assert!(q.contains("cannot be used"), "{bad}: {q}");
                assert_eq!(entries(&kept_pack(&f)), set(&whole_pack()), "{bad}: {q}");
            }
            let (f, s) = recorded();
            let m = side(&f).join(".pack-folder-manifest.json");
            let text = std::fs::read_to_string(&m).unwrap().replace("pack-folder-manifest.v1", "pack-folder-manifest.v9");
            std::fs::write(&m, text).unwrap();
            let (_, q) = prune_061(&f, &s);
            assert_eq!(entries(&kept_pack(&f)), set(&whole_pack()), "{q}");
        }

        /// p9: the pack folder is removed only once empty: a file put in it
        /// while the prune runs is never deleted.
        #[test]
        fn p9_a_file_put_in_the_pack_folder_while_the_prune_runs_is_kept() {
            let (f, s) = recorded();
            let late = pack(&f).join("teams/late.png");
            let l = late.clone();
            BETWEEN_HASH_AND_DELETE.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |_root: &Path, _rel: &str| {
                    if !l.exists() {
                        write(&l, b"LATE");
                    }
                }))
            });
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let r = apply_prune_unlocked(&plan);
            BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
            r.unwrap();
            let there = std::fs::read(&late).ok().or_else(|| std::fs::read(kept_pack(&f).join("teams/late.png")).ok());
            assert_eq!(there.unwrap_or_default(), b"LATE", "a file put in the pack folder was deleted");
        }

        /// p10: the launcher's own record at the pack folder's top goes with
        /// it, never kept as the player's. (A regression test.)
        #[test]
        fn p10_the_launchers_own_record_is_not_kept() {
            let (f, s) = recorded();
            write(&pack(&f).join(".launcher-mods.json"), b"{\"schema\":\"x\",\"mods\":[]}");
            let (_, q) = prune_061(&f, &s);
            assert!(!kept_pack(&f).join(".launcher-mods.json").exists(), "{q}");
            assert!(!pack(&f).exists(), "{q}");
        }

        /// p11: a team texture a
        /// mod hid (the launcher's hide rule: `-` in front of its name) with
        /// the record's bytes is the team's and deleted; so is a hidden copy
        /// beside its visible name; a hidden one the player changed is kept.
        #[test]
        fn p11_a_mod_hidden_team_texture_is_deleted_when_unchanged() {
            let (f, s) = recorded();
            let p = pack(&f);
            std::fs::rename(p.join("teams/t1.png"), p.join("teams/-t1.png")).unwrap();
            std::fs::rename(p.join("teams/sub/t2.png"), p.join("teams/sub/-t2.png")).unwrap();
            write(&p.join("teams/sub/-t2.png"), b"EDITED HIDDEN");
            write(&p.join("-top.png"), b"TOP");
            let (_, q) = prune_061(&f, &s);
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/sub/-t2.png"]), "{q}");
            assert_eq!(std::fs::read(kept_pack(&f).join("teams/sub/-t2.png")).unwrap(), b"EDITED HIDDEN");
            assert!(q.contains("4 of the Deluxe team's texture files in its texture pack folder are deleted"), "{q}");
            assert!(q.contains("1 file(s) of yours in its texture pack folder outside user-customs"), "{q}");
            assert!(!pack(&f).exists(), "{q}");
        }

        /// p12: with no record (every
        /// install before it) a new line says how much of the pack folder is
        /// set aside whole and that the player can delete it; the existing
        /// lines are unchanged. Its negative control: a usable record, no line.
        #[test]
        fn p12_the_question_says_how_much_is_set_aside_whole_and_that_it_can_go() {
            let (f, s) = with_pack(false, COMMIT, "0.6.1-beta", &[]);
            write(&pack(&f).join("teams/big.png"), &vec![1u8; 3_000_000]);
            let (_, q) = prune_061(&f, &s);
            let line = format!(
                "    Of that, 0.0 GB is its texture pack folder set aside whole in {}; once you have taken out any textures of your own, you can delete that folder.\n",
                kept_pack(&f).display()
            );
            assert!(q.replace('\\', "/").contains(&line.replace('\\', "/")), "{q}");
            assert!(q.contains("its texture pack folder outside user-customs, whole (no record of the Deluxe team's texture files"), "{q}");
            assert!(q.contains("Kept, not removed: "), "{q}");
            let (f, s) = recorded();
            let (_, q) = prune_061(&f, &s);
            assert!(!q.contains("Of that,"), "{q}");
        }

        /// p13: the delete step
        /// reads each listed file once (the hash at its private name), not
        /// twice; an unchanged file is still deleted.
        #[test]
        fn p13_the_delete_step_reads_each_file_once() {
            let root = tempfile::tempdir().unwrap();
            write(&root.path().join("teams/a.png"), b"TEAM-A");
            write(&root.path().join("teams/b.png"), b"TEAM-B");
            let listed = vec![("teams/a.png".to_string(), 6, sha(b"TEAM-A")), ("teams/b.png".to_string(), 6, sha(b"TEAM-B").to_uppercase())];
            HASH_READS.with(|c| c.set(0));
            let freed = delete_listed(root.path(), &listed).unwrap();
            let reads = HASH_READS.with(|c| c.get());
            assert_eq!(freed, 12);
            assert!(!root.path().join("teams/a.png").exists() && !root.path().join("teams/b.png").exists());
            assert_eq!(reads, 2, "hash reads in the delete step for 2 files");
        }
        /// The plan, its question, and the apply's result (not unwrapped).
        #[cfg(windows)]
        fn ask_and_apply(f: &Fx, s: &crate::settings::Settings) -> (String, Result<PruneReport>) {
            let kept = kept_versions(&f.data, &MADDEN09, s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let question = plan.question();
            (question, apply_prune_unlocked(&plan))
        }

        /// w20: the question
        /// equals the apply. A team file in another case on disk (`CASE.PNG`
        /// for the record's `teams/case.png`, the record's bytes) is counted
        /// once, as the team's, and deleted; a read-only team file is counted
        /// as kept and is kept.
        #[cfg(windows)]
        #[test]
        fn w20_the_question_counts_case_variants_once_and_read_only_files_as_kept() {
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[("teams/case.png", b"CASEBYTES"), ("teams/ro.png", b"ROBYTES")]);
            write(&pack(&f).join("teams/CASE.PNG"), b"CASEBYTES");
            let ro = pack(&f).join("teams/ro.png");
            write(&ro, b"ROBYTES");
            let mut perm = std::fs::metadata(&ro).unwrap().permissions();
            perm.set_readonly(true);
            std::fs::set_permissions(&ro, perm).unwrap();
            let (q, r) = ask_and_apply(&f, &s);
            r.unwrap();
            println!("W20 QUESTION:\n{q}");
            assert!(q.contains("5 of the Deluxe team's texture files in its texture pack folder are deleted"), "{q}");
            assert!(q.contains("1 file(s) of yours in its texture pack folder outside user-customs"), "{q}");
            assert!(q.contains("Of what is kept, 1 are the Deluxe team's files marked read-only"), "{q}");
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/ro.png"]), "{q}");
            assert_eq!(std::fs::read(kept_pack(&f).join("teams/ro.png")).unwrap(), b"ROBYTES");
            assert!(!pack(&f).exists(), "the pack folder stays");
        }

        /// w21: files another
        /// program holds open without sharing delete (a player's file and a
        /// team file) stay where they are; the question names them; the
        /// prune finishes the rest (Ok) with a note.
        #[cfg(windows)]
        #[test]
        fn w21_a_file_held_open_stays_and_the_prune_finishes() {
            use std::os::windows::fs::OpenOptionsExt;
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[("teams/held.png", b"HELDBYTES")]);
            write(&pack(&f).join("teams/held.png"), b"HELDBYTES");
            write(&pack(&f).join("teams/mine_open.png"), b"MINE OPEN");
            write(&pack(&f).join("teams/mine.png"), b"MINE");
            let hold = |p: &Path| std::fs::OpenOptions::new().read(true).share_mode(1).open(p).unwrap();
            let (h1, h2) = (hold(&pack(&f).join("teams/held.png")), hold(&pack(&f).join("teams/mine_open.png")));
            let (q, r) = ask_and_apply(&f, &s);
            drop((h1, h2));
            println!("W21 QUESTION:\n{q}");
            let r = r.expect("the prune stopped part-way");
            println!("W21 NOTES: {:?}", r.notes);
            assert!(q.contains("Left where they are, not moved or removed (2)"), "{q}");
            assert!(q.contains("mine_open.png (another program has it open"), "{q}");
            assert!(q.contains("4 of the Deluxe team's texture files in its texture pack folder are deleted"), "{q}");
            assert_eq!(std::fs::read(pack(&f).join("teams/mine_open.png")).unwrap(), b"MINE OPEN");
            assert_eq!(std::fs::read(pack(&f).join("teams/held.png")).unwrap(), b"HELDBYTES");
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/mine.png"]), "{q}");
            assert!(!pack(&f).join("teams/t1.png").exists() && !pack(&f).join("top.png").exists(), "the rest was not done");
            assert!(r.notes.iter().any(|n| n.contains("mine_open.png")), "{:?}", r.notes);
            assert_eq!(r.discs.len(), 1, "the disc was not removed");
        }

        /// w22: names Windows reads
        /// another way (a device name, a trailing dot or space) stay where
        /// they are, named in the question; the prune finishes (Ok).
        #[cfg(windows)]
        #[test]
        fn w22_reserved_and_odd_names_stay_and_the_prune_finishes() {
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[("teams/con.png", b"CON"), ("teams/nul", b"NUL")]);
            // Made through verbatim paths, which skip the Win32 name rules.
            let verbatim = |rel: &str| PathBuf::from(format!("\\\\?\\{}", pack(&f).join(rel).display().to_string().replace('/', "\\")));
            let mut made = Vec::new();
            for (rel, b) in [("teams/con.png", &b"CON"[..]), ("teams/nul", &b"NUL"[..]), ("teams/trail.", &b"TRAIL"[..]), ("teams/space ", &b"SPACE"[..]), ("com1", &b"COM1"[..])] {
                if std::fs::write(verbatim(rel), b).is_ok() && std::fs::read(verbatim(rel)).ok().as_deref() == Some(b) {
                    made.push((rel, b));
                }
            }
            println!("W22 RESULT: made {:?}", made.iter().map(|(r, _)| *r).collect::<Vec<_>>());
            assert!(!made.is_empty(), "no odd name could be made here");
            let (q, r) = ask_and_apply(&f, &s);
            println!("W22 QUESTION:\n{q}");
            let r = r.expect("the prune stopped part-way");
            assert!(q.contains(&format!("Left where they are, not moved or removed ({})", made.len())), "{q}");
            assert!(q.contains("Windows reads its name another way"), "{q}");
            for (rel, b) in &made {
                assert_eq!(std::fs::read(verbatim(rel)).ok().as_deref(), Some(*b), "{rel} lost");
            }
            assert!(!pack(&f).join("teams/t1.png").exists(), "the rest was not done");
            assert_eq!(r.discs.len(), 1);
        }

        /// w25: a disc
        /// another program has open without sharing delete stopped the prune
        /// after the packs were pruned. Now the prune refuses before anything
        /// moves, and nothing changes; a read-only disc the same. Once the
        /// program closes it, the prune runs. Control: a program that opened
        /// it sharing everything does not stop the delete. Seed
        /// `win-prune-disc-no-hold` (no check, delete by name) must turn the
        /// first case RED.
        #[cfg(windows)]
        #[test]
        fn w25_a_disc_open_in_another_program_refuses_before_anything_moves() {
            use std::os::windows::fs::OpenOptionsExt;
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[]);
            write(&pack(&f).join("teams/mine.png"), b"MINE");
            let disc = version_file(&f.data, &MADDEN09, "0.6.1");
            let before = (entries(&pack(&f)), entries(&side(&f)));
            let unchanged = |what: &str| {
                assert_eq!((entries(&pack(&f)), entries(&side(&f))), before, "{what}: the packs changed");
                assert!(disc.exists(), "{what}: the disc went");
                assert!(!kept_pack(&f).exists(), "{what}: something was set aside");
            };
            // Held without sharing delete (a reader that shares read only).
            let other = std::fs::OpenOptions::new().read(true).share_mode(1).open(&disc).unwrap();
            let (_, r) = ask_and_apply(&f, &s);
            let e = r.expect_err("a held disc did not refuse").to_string();
            println!("W25 HELD: {e}");
            unchanged("held");
            assert!(e.contains("is open in another program"), "{e}");
            drop(other);
            // Read-only.
            let mut perm = std::fs::metadata(&disc).unwrap().permissions();
            perm.set_readonly(true);
            std::fs::set_permissions(&disc, perm.clone()).unwrap();
            let (_, r) = ask_and_apply(&f, &s);
            let e = r.expect_err("a read-only disc did not refuse").to_string();
            println!("W25 READ-ONLY: {e}");
            unchanged("read-only");
            assert!(e.contains("is marked read-only"), "{e}");
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            std::fs::set_permissions(&disc, perm).unwrap();
            // Control: opened sharing everything; the prune runs.
            let other = std::fs::OpenOptions::new().read(true).share_mode(7).open(&disc).unwrap();
            let (_, r) = ask_and_apply(&f, &s);
            drop(other);
            let r = r.expect("a disc shared for delete stopped the prune");
            println!("W25 SHARED: discs {} notes {:?}", r.discs.len(), r.notes);
            assert_eq!(r.discs.len(), 1);
            assert!(!disc.exists(), "the disc stayed");
            assert_eq!(entries(&kept_pack(&f)), set(&["teams/mine.png"]));
        }

        #[cfg(windows)]
        fn set_read_only(p: &Path, on: bool) {
            let mut perm = std::fs::metadata(p).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(on);
            std::fs::set_permissions(p, perm).unwrap();
        }

        #[cfg(windows)]
        fn before_disc_mark(f: Option<Box<dyn FnMut(&Path)>>) {
            BEFORE_DISC_MARK.with(|h| *h.borrow_mut() = f);
        }

        /// w26: a disc
        /// marked read-only after it was held refuses the prune with nothing
        /// moved, and the stop carries the notes made so far (a player's file
        /// in the side folder another program holds open: the side folder's
        /// entries are checked before the discs, the pack folder's after, so
        /// only a side folder note can come before this stop). Seed
        /// `win-prune-discs-last` (the old order: the moves first) and seed
        /// `prune-drop-notes-on-error` each turn it RED.
        #[cfg(windows)]
        #[test]
        fn w26_a_disc_made_read_only_after_the_hold_refuses_with_nothing_moved_and_keeps_the_notes() {
            use std::os::windows::fs::OpenOptionsExt;
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[]);
            write(&pack(&f).join("teams/mine.png"), b"MINE");
            write(&side(&f).join("mine_open.png"), b"MINE OPEN");
            let disc = version_file(&f.data, &MADDEN09, "0.6.1");
            let before = (entries(&pack(&f)), entries(&side(&f)));
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(side(&f).join("mine_open.png")).unwrap();
            before_disc_mark(Some(Box::new(|p: &Path| set_read_only(p, true))));
            let r = prune_unlocked(&plan);
            before_disc_mark(None);
            drop(open);
            let disc_there = disc.exists();
            if disc_there {
                set_read_only(&disc, false);
            }
            let stopped = r.expect_err("a disc made read-only after the hold did not refuse");
            println!("W26 STOPPED: {stopped}; done discs {} notes {:?}", stopped.done.discs.len(), stopped.done.notes);
            assert!(stopped.to_string().contains("is marked read-only"), "{stopped}");
            assert!(disc_there, "the disc went");
            assert_eq!((entries(&pack(&f)), entries(&side(&f))), before, "something moved before the refusal");
            assert!(!kept_pack(&f).parent().unwrap().exists(), "something was set aside before the refusal");
            assert!(stopped.done.discs.is_empty(), "the stop says a disc was removed");
            assert!(stopped.done.notes.iter().any(|n| n.contains("mine_open.png")), "the notes were dropped: {:?}", stopped.done.notes);
        }

        /// w27 (2026-12-12): two discs, the second made read-only after the
        /// hold: neither goes (the first disc's mark is cleared). Control:
        /// with no hook both go.
        #[cfg(windows)]
        #[test]
        fn w27_the_held_discs_go_all_or_none() {
            let t = tempfile::tempdir().unwrap();
            let make = |name: &str| {
                let p = t.path().join(name);
                write(&p, b"ISO");
                let m = std::fs::metadata(&p).unwrap();
                KeptVersion {
                    version: name.into(),
                    disc: p,
                    disc_bytes: m.len(),
                    disc_modified: m.modified().ok(),
                    pack_base: String::new(),
                    pack: None,
                    pack_bytes: 0,
                    pack_problem: None,
                }
            };
            let plan = PrunePlan { versions: vec![make("a.iso"), make("b.iso")], packs: vec![], packs_kept: vec![], kept: vec![], sides: vec![], bytes: 0 };
            let hold = || plan.versions.iter().map(|v| held::hold_disc(&v.disc, |m| disc_as_listed(v, m)).unwrap()).collect::<Vec<_>>();
            let second = plan.versions[1].disc.clone();
            let discs = hold();
            before_disc_mark(Some(Box::new(move |p: &Path| {
                if p == second {
                    set_read_only(p, true)
                }
            })));
            let mut report = PruneReport::default();
            let r = delete_held_discs(&plan, discs, &mut report);
            before_disc_mark(None);
            let left: Vec<bool> = plan.versions.iter().map(|v| v.disc.exists()).collect();
            println!("W27 RESULT: {r:?}; left {left:?}");
            set_read_only(&plan.versions[1].disc, false);
            assert!(r.is_err(), "the read-only second disc did not refuse");
            assert_eq!(left, [true, true], "a disc went although the delete stopped");
            assert!(report.discs.is_empty());
            // Control: nothing in the way, both go.
            let discs = hold();
            delete_held_discs(&plan, discs, &mut report).unwrap();
            assert!(plan.versions.iter().all(|v| !v.disc.exists()), "a disc stayed");
            assert_eq!(report.discs.len(), 2);
        }

        /// w28: the disc is
        /// replaced between the question and the apply, by a file of another
        /// size, then by one of the same size with another time: refused,
        /// nothing moved, the new file kept. Control: the disc as listed
        /// goes. Seed `prune-disc-no-compare` turns it RED.
        #[cfg(windows)]
        #[test]
        fn w28_a_disc_swapped_for_another_file_refuses_before_anything_moves() {
            let (f, s) = with_pack(true, COMMIT, "0.6.1-beta", &[]);
            write(&pack(&f).join("teams/mine.png"), b"MINE");
            let disc = version_file(&f.data, &MADDEN09, "0.6.1");
            let before = (entries(&pack(&f)), entries(&side(&f)));
            let listed = std::fs::read(&disc).unwrap();
            let when = std::fs::metadata(&disc).unwrap().modified().unwrap();
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let other_size = [listed.clone(), b"MORE".to_vec()].concat();
            let mut same_size = listed.clone();
            same_size[0] ^= 0xff;
            for (what, bytes, time) in [("another size", &other_size, when), ("same size, another time", &same_size, when + std::time::Duration::from_secs(7))] {
                std::fs::remove_file(&disc).unwrap();
                write(&disc, bytes);
                std::fs::OpenOptions::new().write(true).open(&disc).unwrap().set_modified(time).unwrap();
                let r = prune_unlocked(&plan);
                let e = r.expect_err(&format!("{what}: a swapped disc did not refuse")).to_string();
                println!("W28 {what}: {e}");
                assert!(e.contains("is not the file listed"), "{what}: {e}");
                assert_eq!(std::fs::read(&disc).ok().as_ref(), Some(bytes), "{what}: the new file went");
                assert_eq!((entries(&pack(&f)), entries(&side(&f))), before, "{what}: something moved");
                assert!(!kept_pack(&f).exists(), "{what}: something was set aside");
            }
            // Control: the disc as listed, its time put back, goes.
            std::fs::remove_file(&disc).unwrap();
            write(&disc, &listed);
            std::fs::OpenOptions::new().write(true).open(&disc).unwrap().set_modified(when).unwrap();
            let r = prune_unlocked(&plan).expect("the disc as listed did not go");
            assert_eq!(r.discs.len(), 1);
            assert!(!disc.exists());
        }
    }
    // PACK-FOLDER-TESTS-END

    // KEPT-FOLDER-TESTS-START
    /// Checks against the real pack: the kept folder's two
    /// sources must never collide, a refusal must move nothing, and every
    /// user-customs entry is kept whatever its kind or name. Layout-blind
    /// (they search the kept folder), so they compile against an earlier layout too.
    #[cfg(any(unix, windows))]
    mod kept_folder {
        use super::*;
        #[cfg(unix)] use std::os::unix::ffi::OsStrExt;

        fn kept_root(f: &Fx) -> PathBuf {
            f.emu.join("textures/SLUS-21770/launcher-kept_madden09deluxe-0-6-1--v3")
        }

        fn pack(f: &Fx) -> PathBuf {
            replacements_dir(&f.emu, "SLUS-21770").join("madden09deluxe-0-6-1--v3")
        }

        fn write(p: &Path, b: &[u8]) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        }

        /// Every non-folder under `root`, never following a link: (file name bytes, bytes or link target).
        fn found(root: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
            let mut out = Vec::new();
            let mut stack = vec![root.to_path_buf()];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let t = e.file_type().unwrap();
                    #[cfg(unix)]
                    let name = e.file_name().as_bytes().to_vec();
                    #[cfg(windows)]
                    let name = e.file_name().to_string_lossy().as_bytes().to_vec();
                    if t.is_dir() {
                        stack.push(e.path());
                    } else if t.is_symlink() {
                        #[cfg(unix)]
                        out.push((name, std::fs::read_link(e.path()).unwrap().as_os_str().as_bytes().to_vec()));
                        #[cfg(windows)]
                        out.push((name, std::fs::read_link(e.path()).unwrap().to_string_lossy().as_bytes().to_vec()));
                    } else {
                        out.push((name, std::fs::read(e.path()).unwrap()));
                    }
                }
            }
            out
        }

        fn has(root: &Path, name: &[u8], content: &[u8]) -> bool {
            found(root).iter().any(|(n, c)| n == name && c == content)
        }

        /// k1: the side folder has its own replacements/ (JSGME makes one
        /// when a Deluxe mod is activated) and the pack folder has a
        /// user-customs file: both are kept, and the prune is not refused.
        #[test]
        fn k1_a_side_replacements_folder_and_a_user_customs_file_never_collide() {
            let (f, s) = installed(false, COMMIT, &[]);
            write(&side(&f).join("replacements/teams/jsgme.png"), b"FROM JSGME");
            write(&pack(&f).join("- 1 2 user-customs/mine.png"), b"MY CUSTOM");
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            let r = apply_prune_unlocked(&plan);
            assert!(r.is_ok(), "refused: {r:?}");
            assert!(has(&kept_root(&f), b"jsgme.png", b"FROM JSGME"), "{:?}", found(&kept_root(&f)));
            assert!(has(&kept_root(&f), b"mine.png", b"MY CUSTOM"), "{:?}", found(&kept_root(&f)));
            assert!(!side(&f).exists() && !pack(&f).exists());
        }

        /// k2: a prune refused because a kept-folder target is taken moves
        /// nothing: the pack's user-customs file and every side entry stay.
        #[test]
        fn k2_a_refused_prune_moves_nothing() {
            let (f, s) = installed(false, COMMIT, &[]);
            write(&side(&f).join("zz-last/z.txt"), b"PLAYER Z");
            write(&pack(&f).join("- 1 2 user-customs/mine.png"), b"MY CUSTOM");
            let kept = kept_versions(&f.data, &MADDEN09, &s, &f.emu).unwrap();
            let plan = plan_prune(&kept, &["0.6.1".into()], None, Some(&f.stock)).unwrap();
            // A target taken after the question, in either layout.
            write(&kept_root(&f).join("zz-last/blocker"), b"B");
            write(&kept_root(&f).join("madden09deluxe-0-6-1/zz-last/blocker"), b"B");
            let before_side = entries(&side(&f));
            let before_pack = entries(&pack(&f));
            assert!(apply_prune_unlocked(&plan).is_err(), "not refused");
            assert_eq!(entries(&side(&f)), before_side, "a side entry moved before the refusal");
            assert_eq!(entries(&pack(&f)), before_pack, "a pack entry moved before the refusal");
            let mut left: Vec<String> = entries(&kept_root(&f)).into_iter().collect();
            left.sort();
            assert_eq!(left, ["madden09deluxe-0-6-1/zz-last/blocker", "zz-last/blocker"], "something was moved");
        }

        /// k3: a link in user-customs (to a file outside) is kept as a link,
        /// never followed, and counted in the question.
        #[cfg(unix)]
        #[test]
        fn k3_a_link_in_user_customs_is_kept_and_counted() {
            let (f, s) = installed(false, COMMIT, &[]);
            let outside = f._dir.path().join("outside/o.png");
            write(&outside, b"OUTSIDE");
            write(&pack(&f).join("- 1 2 user-customs/mine.png"), b"MY CUSTOM");
            std::os::unix::fs::symlink(&outside, pack(&f).join("- 1 2 user-customs/link.png")).unwrap();
            let (_, q) = prune_061(&f, &s);
            assert!(has(&kept_root(&f), b"link.png", outside.as_os_str().as_bytes()), "the link was not kept: {:?}", found(&kept_root(&f)));
            assert_eq!(std::fs::read(&outside).unwrap(), b"OUTSIDE");
            assert!(q.contains("2 file(s) of yours in its user-customs"), "{q}");
        }

        /// k4: a name that is not text in user-customs is kept and counted.
        #[cfg(unix)]
        #[test]
        fn k4_a_non_text_name_in_user_customs_is_kept_and_counted() {
            let (f, s) = installed(false, COMMIT, &[]);
            let odd = std::ffi::OsStr::from_bytes(b"bad\xffname.png");
            write(&pack(&f).join("- 1 2 user-customs").join(odd), b"ODD NAME");
            write(&pack(&f).join("- 1 2 user-customs/mine.png"), b"MY CUSTOM");
            let (_, q) = prune_061(&f, &s);
            assert!(has(&kept_root(&f), b"bad\xffname.png", b"ODD NAME"), "{:?}", found(&kept_root(&f)));
            assert!(q.contains("2 file(s) of yours in its user-customs"), "{q}");
        }
    }
    // KEPT-FOLDER-TESTS-END
}

/// A relative path as text with '/' between its parts, the way the records
/// write it (Windows joins a path's parts with '\').
#[cfg(not(windows))]
fn rel_text(p: &Path) -> Option<std::borrow::Cow<'_, str>> {
    p.to_str().map(std::borrow::Cow::Borrowed)
}

#[cfg(windows)]
fn rel_text(p: &Path) -> Option<std::borrow::Cow<'_, str>> {
    p.to_str().map(|s| std::borrow::Cow::Owned(s.replace('\\', "/")))
}

// WINDOWS-HELD-START
/// The held delete on Windows: the same
/// interface as the unix `held` above, built on handles instead of names.
///
/// - Each folder is opened inside the one before through its handle
///   (`NtCreateFile` with a root handle), never through a reparse point
///   (`FILE_OPEN_REPARSE_POINT`; a folder or file that is one is refused: a
///   junction, a symbolic link, a cloud placeholder). Folders are shared for
///   read, write and delete, as any program shares them.
/// - The file is opened the same way with read and delete access, shared for
///   READ ONLY: while it is held no other program can open it to write,
///   rename or delete it, and if one already has it open to write (or without
///   sharing delete) the open fails and the file is kept.
/// - A file's or folder's id is its volume serial number and file index
///   (`GetFileInformationByHandle`), as device and inode are on unix.
/// - To delete, the HELD HANDLE is renamed to a private name in its held
///   folder, never over a name that is there (`FileRenameInformation`,
///   `ReplaceIfExists` false); what is at the private name must be the held
///   file (id) and hash the same again through the handle; then it is
///   deleted through the same handle (`FileDispositionInformationEx` with
///   POSIX semantics, or the classic delete on close where the file system
///   has no such call, as FAT and exFAT). Otherwise it is renamed back and
///   kept, as on unix.
/// - A read-only file is never deleted (the delete is refused, never forced):
///   it is renamed back and kept.
/// - A name Windows' path rules would change or read another way (a trailing
///   dot or space, a reserved device name, `<>:"|?*\/`, a control character)
///   is refused: the file is kept.
///
/// What is left open: a program that mapped the file into memory to write and
/// closed its handle before the prune (NTFS refuses to delete a mapped file,
/// so it is kept, but that is the file system's rule and is not tested here);
/// a file system whose 64-bit file index is not unique (ReFS cuts its 128-bit
/// ids); and a program that renames something over the private name itself
/// between its check and the delete (it would have to guess the name).
#[cfg(windows)]
#[allow(unsafe_code)]
mod held {
    use std::ffi::c_void;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION};

    type Handle = *mut c_void;

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }

    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root_directory: Handle,
        object_name: *const UnicodeString,
        attributes: u32,
        security_descriptor: *const c_void,
        security_quality_of_service: *const c_void,
    }

    #[repr(C)]
    struct IoStatusBlock {
        status: usize,
        information: usize,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtCreateFile(
            handle: *mut Handle,
            access: u32,
            attributes: *const ObjectAttributes,
            io: *mut IoStatusBlock,
            allocation: *const i64,
            file_attributes: u32,
            share: u32,
            disposition: u32,
            options: u32,
            ea: *const c_void,
            ea_length: u32,
        ) -> i32;
        fn NtSetInformationFile(handle: Handle, io: *mut IoStatusBlock, info: *const c_void, length: u32, class: u32) -> i32;
        fn NtQueryDirectoryFile(
            handle: Handle,
            event: Handle,
            apc: *const c_void,
            apc_context: *const c_void,
            io: *mut IoStatusBlock,
            info: *mut c_void,
            length: u32,
            class: u32,
            single: u8,
            name: *const UnicodeString,
            restart: u8,
        ) -> i32;
    }

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const DELETE: u32 = 0x0001_0000;
    /// FILE_READ_DATA, or FILE_LIST_DIRECTORY for a folder.
    const READ_DATA: u32 = 0x1;
    const TRAVERSE: u32 = 0x20;
    const READ_ATTRIBUTES: u32 = 0x80;
    const WRITE_ATTRIBUTES: u32 = 0x100;
    const SHARE_READ: u32 = 0x1;
    const SHARE_ALL: u32 = 0x7;
    const FILE_OPEN: u32 = 1;
    const DIRECTORY_FILE: u32 = 0x1;
    const SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
    const NON_DIRECTORY_FILE: u32 = 0x40;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    /// What CreateFileW passes: names are matched without case, as NTFS
    /// does for every caller anyway (a folder marked case-sensitive excepted).
    const OBJ_CASE_INSENSITIVE: u32 = 0x40;
    const ATTR_DIRECTORY: u32 = 0x10;
    const ATTR_REPARSE_POINT: u32 = 0x400;
    const CLASS_BASIC: u32 = 4;
    const CLASS_RENAME: u32 = 10;
    const CLASS_DISPOSITION: u32 = 13;
    const CLASS_DISPOSITION_EX: u32 = 64;
    /// FileDirectoryInformation: FileAttributes at byte 56, FileNameLength at
    /// 60, FileName from 64.
    const CLASS_DIRECTORY: u32 = 1;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const DISPOSITION_DELETE: u64 = 0x1;
    const DISPOSITION_POSIX_SEMANTICS: u64 = 0x2;
    pub(super) const STATUS_CANNOT_DELETE: u32 = 0xC000_0121;
    /// What a system or file system without `FileDispositionInformationEx`
    /// answers: then the classic delete on close is used.
    const NO_DISPOSITION_EX: [u32; 4] = [0xC000_0003, 0xC000_0002, 0xC000_000D, 0xC000_00BB];
    const DIR_ACCESS: u32 = READ_DATA | TRAVERSE | READ_ATTRIBUTES | SYNCHRONIZE;
    const FILE_ACCESS: u32 = READ_DATA | READ_ATTRIBUTES | DELETE | SYNCHRONIZE;

    /// Seeded faults, for the tests' negative controls only (always false
    /// outside tests).
    fn seeded(fault: &str) -> bool {
        crate::mods::penguinscreen2::seeded(fault)
    }

    #[derive(Clone, Copy)]
    struct Id {
        volume: u32,
        index: u64,
        attributes: u32,
    }

    fn id(h: &impl AsRawHandle) -> Option<Id> {
        // SAFETY: plain data, all zero is a valid value.
        let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a handle owned by the caller, and a buffer of the type the call fills.
        if unsafe { GetFileInformationByHandle(h.as_raw_handle(), &mut i) } == 0 {
            return None;
        }
        let index = (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow);
        Some(Id { volume: i.dwVolumeSerialNumber, index, attributes: i.dwFileAttributes })
    }

    fn same(a: Option<Id>, b: Option<Id>) -> bool {
        matches!((a, b), (Some(a), Some(b)) if a.volume == b.volume && a.index == b.index)
    }

    fn plain_folder(i: Option<Id>) -> bool {
        i.is_some_and(|i| i.attributes & ATTR_DIRECTORY != 0 && i.attributes & ATTR_REPARSE_POINT == 0)
    }

    /// The path the system itself gives the file or folder held by `h`
    /// (`GetFinalPathNameByHandleW`: normalised, with its drive letter). Under
    /// Wine and Proton a handle opened through a host (unix) symlink gives the
    /// path of what the link leads to, while its attributes show no reparse
    /// point.
    fn final_path(h: &impl AsRawHandle) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        loop {
            // SAFETY: a handle owned by the caller, and a buffer of `buf.len()` u16s.
            let n = unsafe { GetFinalPathNameByHandleW(h.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
            if n == 0 {
                return None;
            }
            if n < buf.len() {
                return Some(String::from_utf16_lossy(&buf[..n]));
            }
            buf.resize(n + 1, 0);
        }
    }

    /// Whether `child` (a final path) is `name` directly inside the folder
    /// whose final path is `parent`, names compared without case as NTFS does.
    fn directly_inside(parent: &str, child: &str, name: &str) -> bool {
        let sep = if parent.ends_with('\\') { "" } else { "\\" };
        format!("{parent}{sep}{name}").to_lowercase() == child.to_lowercase()
    }

    /// The attributes the folder held by `dir` lists for its entry `name`
    /// (the entry itself, not what a link leads to), and the name as the
    /// folder spells it: the exact name when the folder holds it, else the
    /// one entry that matches without case. One query per handle (the system
    /// keeps the first name asked for).
    fn listed_entry(dir: &impl AsRawHandle, name: &[u16]) -> Option<(u32, String)> {
        let bytes = u16::try_from(name.len() * 2).ok()?;
        let mask = UnicodeString { length: bytes, maximum_length: bytes, buffer: name.as_ptr() };
        let mut buf = vec![0u64; 1024];
        let mut io = IoStatusBlock { status: 0, information: 0 };
        // SAFETY: every pointer is to a live local for the length of the call; `buf` holds the length given.
        let status = unsafe {
            NtQueryDirectoryFile(
                dir.as_raw_handle(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                &mut io,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                CLASS_DIRECTORY,
                0,
                &mask,
                1,
            )
        };
        if status < 0 {
            return None;
        }
        let b: Vec<u8> = buf.iter().flat_map(|w| w.to_le_bytes()).collect();
        let u32_at = |at: usize| b.get(at..at + 4).and_then(|x| x.try_into().ok()).map(u32::from_le_bytes);
        let wanted = String::from_utf16_lossy(name);
        let mut found: Option<(u32, String)> = None;
        let mut at = 0usize;
        loop {
            let attributes = u32_at(at + 56)?;
            let length = u32_at(at + 60)? as usize;
            let listed: Vec<u16> = b.get(at + 64..at + 64 + length)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let listed = String::from_utf16_lossy(&listed);
            if listed == wanted {
                return Some((attributes, listed));
            }
            if found.is_none() && listed.to_lowercase() == wanted.to_lowercase() {
                found = Some((attributes, listed));
            }
            let next = u32_at(at)? as usize;
            if next == 0 {
                break;
            }
            at += next;
        }
        found
    }

    /// Whether `h`, opened as `name` inside the folder held by `dir` (whose
    /// final path is `dir_final`), is that entry itself: the folder lists it
    /// with no reparse point, and the system's own path for it is `name` in
    /// that folder. Returns its final path and its name as the disk spells
    /// it (a case variant of `name` included).
    fn entry_itself(dir: &impl AsRawHandle, dir_final: &str, h: &impl AsRawHandle, name: &str) -> Option<(String, String)> {
        let fin = final_path(h)?;
        if seeded("win-prune-no-final-path") {
            return Some((fin, name.to_string()));
        }
        let wide: Vec<u16> = name.encode_utf16().collect();
        let (attributes, spelled) = listed_entry(dir, &wide)?;
        if attributes & ATTR_REPARSE_POINT != 0 || !directly_inside(dir_final, &fin, name) {
            return None;
        }
        Some((fin, spelled))
    }

    /// Why an entry stays where it is (see the crate-level `left_in_place`).
    pub(super) const STAYS_LINK: &str = "a link, never followed";
    pub(super) const STAYS_ELSEWHERE: &str = "the system resolves it to another place, as a link";
    pub(super) const STAYS_BUSY: &str = "another program has it open, so it cannot be moved";
    pub(super) const STAYS_UNOPENED: &str = "it could not be opened to check it";
    pub(super) const STAYS_NAME: &str = "Windows reads its name another way";

    /// Why the entry at `path` must stay where it is, or None when it is a
    /// plain file or folder that can be moved: its name means something else
    /// to Windows; another program has it open without sharing delete; it is
    /// a reparse point (by its handle or its parent's listing); or the
    /// system's own path for it is not `path` (a host symlink under Wine).
    pub(super) fn left_in_place(path: &Path) -> Option<&'static str> {
        use std::os::windows::ffi::OsStrExt;
        if seeded("win-prune-move-all") {
            return None;
        }
        let Some(name) = path.file_name() else { return Some(STAYS_UNOPENED) };
        if let Some(n) = name.to_str() {
            if !windows_name(n) && !seeded("win-prune-odd-names") {
                return Some(STAYS_NAME);
            }
        }
        let Some(parent) = path.parent() else { return Some(STAYS_UNOPENED) };
        let open = |p: &Path, access: u32| {
            std::fs::OpenOptions::new()
                .access_mode(access)
                .share_mode(SHARE_ALL)
                .custom_flags(FLAG_BACKUP_SEMANTICS | FLAG_OPEN_REPARSE_POINT)
                .open(p)
        };
        let h = match open(path, READ_ATTRIBUTES | DELETE | SYNCHRONIZE) {
            Ok(h) => h,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) && !seeded("win-prune-move-busy") => return Some(STAYS_BUSY),
            Err(_) => return Some(STAYS_UNOPENED),
        };
        if seeded("win-prune-no-final-path") {
            return None;
        }
        if id(&h).is_none_or(|i| i.attributes & ATTR_REPARSE_POINT != 0) {
            return Some(STAYS_LINK);
        }
        let Ok(p) = open(parent, DIR_ACCESS) else { return Some(STAYS_UNOPENED) };
        let wide: Vec<u16> = name.encode_wide().collect();
        match listed_entry(&p, &wide).map(|(a, _)| a) {
            Some(a) if a & ATTR_REPARSE_POINT != 0 => return Some(STAYS_LINK),
            Some(_) => {}
            None => return Some(STAYS_UNOPENED),
        }
        match (final_path(&p), final_path(&h)) {
            (Some(pf), Some(hf)) if directly_inside(&pf, &hf, &name.to_string_lossy()) => None,
            (Some(_), Some(_)) => Some(STAYS_ELSEWHERE),
            _ => Some(STAYS_UNOPENED),
        }
    }

    /// A name that means the same to every Windows call: no trailing dot or
    /// space (the Win32 path layer drops them), no reserved device name, none
    /// of `<>:"|?*\/` (`:` would name a stream), no control character.
    fn windows_name(name: &str) -> bool {
        let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
        !name.is_empty()
            && name != "."
            && name != ".."
            && !name.ends_with(['.', ' '])
            && !device
            && !name.chars().any(|c| (c as u32) < 0x20 || "<>:\"|?*\\/".contains(c))
            && name.encode_utf16().count() <= 255
    }

    /// Open `name` inside the folder `dir`, through its handle, never through
    /// a reparse point.
    fn open_at(dir: &OwnedHandle, name: &str, access: u32, share: u32, options: u32) -> Option<OwnedHandle> {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let bytes = u16::try_from(wide.len() * 2).ok()?;
        let object = UnicodeString { length: bytes, maximum_length: bytes, buffer: wide.as_ptr() };
        let attributes = ObjectAttributes {
            length: std::mem::size_of::<ObjectAttributes>() as u32,
            root_directory: dir.as_raw_handle(),
            object_name: &object,
            attributes: OBJ_CASE_INSENSITIVE,
            security_descriptor: std::ptr::null(),
            security_quality_of_service: std::ptr::null(),
        };
        let reparse = if seeded("win-prune-follow") { 0 } else { OPEN_REPARSE_POINT };
        let mut handle: Handle = std::ptr::null_mut();
        let mut io = IoStatusBlock { status: 0, information: 0 };
        // SAFETY: every pointer is to a live local for the length of the call.
        let status = unsafe {
            NtCreateFile(
                &mut handle,
                access,
                &attributes,
                &mut io,
                std::ptr::null(),
                0,
                share,
                FILE_OPEN,
                options | SYNCHRONOUS_IO_NONALERT | reparse,
                std::ptr::null(),
                0,
            )
        };
        // SAFETY: on success the call returned a new handle that nothing else owns.
        (status >= 0 && !handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// `NtSetInformationFile` with `length` bytes of `buf` (u64s, so the
    /// buffer is aligned for every class used here).
    fn set_info(h: &impl AsRawHandle, buf: &[u64], length: usize, class: u32) -> u32 {
        assert!(length <= buf.len() * 8);
        let mut io = IoStatusBlock { status: 0, information: 0 };
        // SAFETY: `buf` holds at least `length` bytes for the length of the call.
        unsafe { NtSetInformationFile(h.as_raw_handle(), &mut io, buf.as_ptr().cast(), length as u32, class) as u32 }
    }

    fn ok(status: u32) -> bool {
        (status as i32) >= 0
    }

    /// Rename the file held by `file` to `name` in the folder `dir`, never
    /// over a name that is there.
    fn rename_to(file: &impl AsRawHandle, dir: &OwnedHandle, name: &str) -> bool {
        // FILE_RENAME_INFORMATION: ReplaceIfExists (a BOOLEAN, padded to a
        // pointer), RootDirectory, FileNameLength (u32), FileName.
        let wide: Vec<u16> = name.encode_utf16().collect();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0usize.to_le_bytes());
        bytes.extend_from_slice(&(dir.as_raw_handle() as usize).to_le_bytes());
        bytes.extend_from_slice(&((wide.len() * 2) as u32).to_le_bytes());
        for w in &wide {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let length = bytes.len();
        bytes.resize(length.div_ceil(8) * 8, 0);
        let buf: Vec<u64> = bytes.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().expect("8 bytes"))).collect();
        ok(set_info(file, &buf, length, CLASS_RENAME))
    }

    /// Mark the file or empty folder held by `h` for deletion: POSIX
    /// semantics (its name goes now), else the classic delete on close.
    /// Never forced past the read-only attribute.
    fn dispose(h: &impl AsRawHandle) -> Result<(), u32> {
        let status = set_info(h, &[DISPOSITION_DELETE | DISPOSITION_POSIX_SEMANTICS], 4, CLASS_DISPOSITION_EX);
        if ok(status) {
            return Ok(());
        }
        if !NO_DISPOSITION_EX.contains(&status) {
            return Err(status);
        }
        let status = set_info(h, &[1], 1, CLASS_DISPOSITION);
        if ok(status) {
            Ok(())
        } else {
            Err(status)
        }
    }

    /// A disc a prune deletes, opened before anything moves. Opened for delete and shared for
    /// read only, so from the check to the delete another program can read it
    /// but none can write it or open it in a way that stops the delete. A
    /// link is never followed: the link itself goes, as `remove_file` did.
    pub(super) enum Disc {
        Held(std::fs::File),
        /// Seeded fault `win-prune-disc-no-hold`: no check, deleted by name.
        ByName(PathBuf),
    }

    pub(super) const DISC_BUSY: &str =
        "is open in another program, so nothing is moved or removed. Close that program (an emulator playing it?) and try again.";
    pub(super) const DISC_READ_ONLY: &str = "is marked read-only, so nothing is moved or removed.";
    pub(super) const DISC_GONE: &str = "is gone since the question was asked, so nothing is moved or removed.";
    pub(super) const DISC_NOT_FILE: &str = "is not a file, so nothing is moved or removed.";
    pub(super) const DISC_UNOPENED: &str = "could not be opened to check it, so nothing is moved or removed.";

    pub(super) const DISC_CHANGED: &str = super::DISC_CHANGED;

    /// Why a disc's delete was refused, for a status other than read-only.
    pub(super) fn disc_refused(status: Option<u32>) -> String {
        match status {
            Some(s) => format!("could not be removed (the delete was refused, NTSTATUS {s:#010x}), so nothing is moved or removed."),
            None => "could not be removed, so nothing is moved or removed.".to_string(),
        }
    }

    /// Open the disc for delete, and check it with `as_listed`.
    pub(super) fn hold_disc(path: &Path, as_listed: impl Fn(&std::fs::Metadata) -> bool) -> Result<Disc, &'static str> {
        if seeded("win-prune-disc-no-hold") {
            return Ok(Disc::ByName(path.to_path_buf()));
        }
        let file = match std::fs::OpenOptions::new()
            .access_mode(READ_ATTRIBUTES | DELETE | SYNCHRONIZE)
            .share_mode(SHARE_READ)
            .custom_flags(FLAG_OPEN_REPARSE_POINT)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => return Err(DISC_BUSY),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(DISC_GONE),
            Err(_) => return Err(DISC_UNOPENED),
        };
        match id(&file) {
            Some(i) if i.attributes & ATTR_DIRECTORY != 0 => Err(DISC_NOT_FILE),
            Some(i) if i.attributes & 0x1 != 0 => Err(DISC_READ_ONLY),
            Some(_) if !file.metadata().is_ok_and(|m| as_listed(&m)) => Err(DISC_CHANGED),
            Some(_) => Ok(Disc::Held(file)),
            None => Err(DISC_UNOPENED),
        }
    }

    impl Disc {
        /// Mark the held disc for delete through its handle: it goes when
        /// the handle closes ([`Disc::close`]), and [`Disc::unmark`] can
        /// still keep it until then. `Err(Some(status))` when the system
        /// refuses.
        pub(super) fn mark(&self) -> Result<(), Option<u32>> {
            match self {
                Disc::ByName(_) => Ok(()),
                Disc::Held(f) => dispose(f).map_err(Some),
            }
        }

        /// Clear a mark set by [`Disc::mark`]; whether it was cleared.
        pub(super) fn unmark(&self) -> bool {
            match self {
                Disc::ByName(_) => true,
                Disc::Held(f) => ok(set_info(f, &[0], 4, CLASS_DISPOSITION_EX)) || ok(set_info(f, &[0], 1, CLASS_DISPOSITION)),
            }
        }

        /// Close the marked disc, which deletes it (by name for the seeded
        /// fault).
        pub(super) fn close(self) -> std::io::Result<()> {
            match self {
                Disc::ByName(p) => std::fs::remove_file(p),
                Disc::Held(f) => {
                    drop(f);
                    Ok(())
                }
            }
        }
    }

    pub(super) struct Held {
        dirs: Vec<OwnedHandle>,
        parts: Vec<String>,
        file: std::fs::File,
        hashed: Option<(u64, String)>,
        /// For the seeded fault that deletes by name.
        path: PathBuf,
        /// The path as the disk spells it, '/' between its parts (a case
        /// variant of the name asked for, on a file system without case).
        disk: String,
    }

    fn private_name() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        format!(".mdl-prune-{}-{}-{nanos:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
    }

    /// The visible name a file is kept under when its own name was taken:
    /// `<stem> (kept by launcher YYYY-MM-DD).<ext>`, then `... YYYY-MM-DD 2)`.
    pub(super) fn kept_name(name: &str, n: u32) -> String {
        let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
        let (y, m, d) = civil(days);
        let tag = if n <= 1 { format!("kept by launcher {y:04}-{m:02}-{d:02}") } else { format!("kept by launcher {y:04}-{m:02}-{d:02} {n}") };
        match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({tag}).{ext}"),
            _ => format!("{name} ({tag})"),
        }
    }

    /// Days since 1970-01-01 as a calendar date (proleptic Gregorian).
    fn civil(days: i64) -> (i64, u32, u32) {
        let z = days + 719_468;
        let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
        let y = yoe + era * 400 + i64::from(m <= 2);
        (y, m, d)
    }

    /// Open `relative` under `root`: the root (not a reparse point), each
    /// folder inside the one before, then the file, shared for read only;
    /// it must be a regular file.
    pub(super) fn open(root: &Path, relative: &str) -> Option<Held> {
        if seeded("win-prune-off") {
            return None;
        }
        let parts: Vec<String> = relative.split('/').map(str::to_string).collect();
        if !parts.iter().all(|p| windows_name(p)) {
            return None;
        }
        let (name, folders) = parts.split_last()?;
        let top: OwnedHandle = std::fs::OpenOptions::new()
            .access_mode(DIR_ACCESS)
            .share_mode(SHARE_ALL)
            .custom_flags(FLAG_BACKUP_SEMANTICS | FLAG_OPEN_REPARSE_POINT)
            .open(root)
            .ok()?
            .into();
        if !plain_folder(id(&top)) {
            return None;
        }
        let follow = seeded("win-prune-follow");
        // Each folder and the file must be the entry itself, never what a
        // link leads to.
        let mut here = final_path(&top)?;
        let mut disk: Vec<String> = Vec::new();
        let mut dirs = vec![top];
        for part in folders {
            let next = open_at(dirs.last()?, part, DIR_ACCESS, SHARE_ALL, DIRECTORY_FILE)?;
            if !follow && !plain_folder(id(&next)) {
                return None;
            }
            let (fin, spelled) = entry_itself(dirs.last()?, &here, &next, part)?;
            here = fin;
            disk.push(spelled);
            dirs.push(next);
        }
        let share = if seeded("win-prune-share-all") { SHARE_ALL } else { SHARE_READ };
        let handle = open_at(dirs.last()?, name, FILE_ACCESS, share, NON_DIRECTORY_FILE)?;
        if !follow && id(&handle).is_none_or(|i| i.attributes & (ATTR_DIRECTORY | ATTR_REPARSE_POINT) != 0) {
            return None;
        }
        let (_, spelled) = entry_itself(dirs.last()?, &here, &handle, name)?;
        disk.push(spelled);
        let file = std::fs::File::from(handle);
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        Some(Held { dirs, parts, file, hashed: None, path: root.join(relative), disk: disk.join("/") })
    }

    impl Held {
        /// As on unix: the record's size and sha256, checked by [`Held::delete`].
        pub(super) fn expecting(mut self, size: u64, sha256: &str) -> Self {
            self.hashed = Some((size, sha256.to_ascii_lowercase()));
            self
        }

        pub(super) fn size(&self) -> Option<u64> {
            self.file.metadata().ok().map(|m| m.len())
        }

        /// The held path as the disk spells it, '/' between its parts.
        pub(super) fn disk(&self) -> &str {
            &self.disk
        }

        /// Whether the held file has the read-only attribute (never deleted).
        pub(super) fn read_only(&self) -> bool {
            id(&self.file).is_none_or(|i| i.attributes & 0x1 != 0)
        }

        pub(super) fn sha256(&mut self) -> Option<(u64, String)> {
            use sha2::{Digest, Sha256};
            use std::io::Seek;
            #[cfg(test)]
            super::HASH_READS.with(|c| c.set(c.get() + 1));
            self.file.seek(std::io::SeekFrom::Start(0)).ok()?;
            let mut hash = Sha256::new();
            let size = std::io::copy(&mut self.file, &mut hash).ok()?;
            let sum = (size, hex::encode(hash.finalize()));
            self.hashed.get_or_insert_with(|| sum.clone());
            Some(sum)
        }

        /// Whether every name on the path, from the root down, still names
        /// the folder or the file held (id, no reparse point followed).
        fn still_there(&self, upto: usize) -> bool {
            for (i, part) in self.parts.iter().enumerate().take(upto) {
                let now = open_at(&self.dirs[i], part, READ_ATTRIBUTES | SYNCHRONIZE, SHARE_ALL, 0).and_then(|h| id(&h));
                let was = if i + 1 < self.parts.len() { id(&self.dirs[i + 1]) } else { id(&self.file) };
                if !same(now, was) {
                    return false;
                }
            }
            true
        }

        /// Put the held file back at its name, never over a file that is
        /// there. When another program has put a file at the name meanwhile,
        /// the held file gets a new VISIBLE name beside it (`<stem> (kept by
        /// launcher <date>).<ext>`, never over a name that is there) and a
        /// note says so: never a hidden private name left behind. The extension stays, so the file
        /// still opens as what it is.
        fn put_back(&self, name: &str, private: &str) {
            let dir = self.dirs.last().expect("a folder");
            if rename_to(&self.file, dir, name) || seeded("win-prune-leave-private") {
                return;
            }
            for n in 1..100 {
                let kept = kept_name(name, n);
                if rename_to(&self.file, dir, &kept) {
                    super::note(format!(
                        "Kept under a new name: {} is now \"{kept}\" beside it (another program put a file at its name while the prune checked it).",
                        self.path.display()
                    ));
                    return;
                }
            }
            super::note(format!("Kept under the name \"{private}\" beside {} (every other name was taken).", self.path.display()));
        }

        /// As on unix: Ok(true) when the held file was deleted, Ok(false) and
        /// nothing deleted otherwise; then each emptied folder on its path
        /// (never the first), from the file up, through its own handle.
        pub(super) fn delete(mut self) -> std::io::Result<bool> {
            let folders = self.parts.len() - 1;
            if !self.still_there(folders) {
                return Ok(false);
            }
            let Some(hashed) = self.hashed.clone() else { return Ok(false) };
            if seeded("win-prune-by-name") {
                // Seeded fault: the check, then a delete by the name.
                let same_bytes = self.sha256().as_ref() == Some(&hashed);
                let path = self.path.clone();
                drop(self);
                return Ok(same_bytes && std::fs::remove_file(path).is_ok());
            }
            let name = self.parts.last().expect("a name").clone();
            let private = private_name();
            if !rename_to(&self.file, self.dirs.last().expect("a folder"), &private) {
                // Gone, or the name is taken, or no such rename here: keep.
                return Ok(false);
            }
            #[cfg(test)]
            super::AFTER_PRIVATE_RENAME.with(|h| {
                if let Some(hook) = h.borrow_mut().as_mut() {
                    hook(&self.path)
                }
            });
            let dir = self.dirs.last().expect("a folder");
            let at_private = open_at(dir, &private, READ_ATTRIBUTES | SYNCHRONIZE, SHARE_ALL, NON_DIRECTORY_FILE).and_then(|h| id(&h));
            let ours = same(at_private, id(&self.file));
            let unchanged = seeded("win-prune-no-rehash") || self.sha256().as_ref() == Some(&hashed);
            if !ours || !unchanged {
                self.put_back(&name, &private);
                return Ok(false);
            }
            if seeded("win-prune-ignore-readonly") {
                // Seeded fault: clear the read-only attribute first.
                let dir = self.dirs.last().expect("a folder");
                if let Some(h) = open_at(dir, &private, WRITE_ATTRIBUTES | SYNCHRONIZE, SHARE_ALL, NON_DIRECTORY_FILE) {
                    let _ = set_info(&h, &[0, 0, 0, 0, 0x80], 40, CLASS_BASIC);
                }
            }
            if let Err(status) = dispose(&self.file) {
                self.put_back(&name, &private);
                if status == STATUS_CANNOT_DELETE {
                    // Read-only (or mapped): kept, not an error.
                    return Ok(false);
                }
                return Err(std::io::Error::other(format!("the delete was refused (NTSTATUS {status:#010x})")));
            }
            let Held { mut dirs, parts, file, .. } = self;
            // With the classic delete the file goes when its last handle closes.
            drop(file);
            for i in (1..parts.len() - 1).rev() {
                let Some(held) = dirs.pop() else { break };
                let Some(h) = open_at(&dirs[i], &parts[i], DELETE | READ_ATTRIBUTES | SYNCHRONIZE, SHARE_ALL, DIRECTORY_FILE) else {
                    break;
                };
                let still = same(id(&h), id(&held)) && plain_folder(id(&h));
                drop(held);
                if !still || dispose(&h).is_err() {
                    break;
                }
            }
            Ok(true)
        }
    }
}
// WINDOWS-HELD-END

// WINDOWS-PRUNE-TESTS-START
/// The prune's Windows rules, run under Wine; not yet run on a real NTFS
/// volume. Each has a
/// seeded fault (`MDL_TEXC_SEED`) that turns it RED; `win-prune-off` makes
/// the Windows held refuse every file, as the base build (which kept the
/// whole MODS on Windows) did.
#[cfg(all(test, windows))]
mod windows_prune_tests {
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(bytes))
    }

    fn write(p: &Path, b: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }

    fn listed(rel: &str, bytes: &[u8]) -> Vec<(String, u64, String)> {
        vec![(rel.to_string(), bytes.len() as u64, sha(bytes))]
    }

    fn private_names(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                if e.file_type().unwrap().is_dir() {
                    stack.push(e.path());
                }
                if e.file_name().to_string_lossy().starts_with(".mdl-prune-") {
                    out.push(e.path().display().to_string());
                }
            }
        }
        out
    }

    fn hook(f: impl FnMut(&Path, &str) + 'static) {
        BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    }

    fn unhook() {
        BETWEEN_HASH_AND_DELETE.with(|h| *h.borrow_mut() = None);
    }

    const REL: &str = "MODS/Team A/replacements/a.png";

    /// w1 (the positive control): an unchanged team file is deleted through
    /// the Windows held path; the folders it emptied go, the top one (MODS)
    /// stays; no private name is left.
    #[test]
    fn w1_an_unchanged_team_file_is_deleted() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join(REL), b"TEAM-A");
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
        assert_eq!(freed, 6, "the team's unchanged file was not deleted");
        assert!(!root.path().join(REL).exists());
        assert!(!root.path().join("MODS/Team A").exists(), "an emptied team folder stays");
        assert!(root.path().join("MODS").is_dir(), "the top folder went");
        assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
    }

    /// w2: the player writes into the held team file: the write is refused
    /// while it is held (shared for read only), and a file whose bytes
    /// changed is never deleted.
    #[test]
    fn w2_a_held_file_cannot_be_written_and_an_edit_is_never_deleted() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join(REL), b"TEAM-A");
        let wrote = std::rc::Rc::new(std::cell::Cell::new(false));
        let w = wrote.clone();
        hook(move |root: &Path, rel: &str| {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).truncate(true).open(root.join(rel)) {
                f.write_all(b"PLAYER EDITED THIS FILE").unwrap();
                w.set(true);
            }
        });
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A"));
        unhook();
        let freed = freed.unwrap();
        if wrote.get() {
            assert_eq!(freed, 0, "the edited file was deleted");
            assert_eq!(std::fs::read(root.path().join(REL)).unwrap(), b"PLAYER EDITED THIS FILE");
        }
        assert!(!wrote.get(), "a held file was opened for writing by another handle");
        assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
    }

    /// w3: the player renames their own file over the team file's name while
    /// it is held: refused while held, and the player's file is never deleted.
    #[test]
    fn w3_a_rename_over_the_held_file_never_loses_the_players_file() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join(REL), b"TEAM-A");
        let renamed = std::rc::Rc::new(std::cell::Cell::new(false));
        let r = renamed.clone();
        hook(move |root: &Path, rel: &str| {
            std::fs::write(root.join("decoy"), b"PLAYER").unwrap();
            r.set(std::fs::rename(root.join("decoy"), root.join(rel)).is_ok());
        });
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A"));
        unhook();
        let freed = freed.unwrap();
        let player = std::fs::read(root.path().join("decoy")).ok().or_else(|| std::fs::read(root.path().join(REL)).ok());
        assert_eq!(player.as_deref(), Some(&b"PLAYER"[..]), "the player's file was lost (renamed={}, freed={freed})", renamed.get());
        assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
    }

    /// w4: a team file with the read-only attribute is kept (the delete is
    /// never forced), at its own name, with its bytes.
    #[test]
    fn w4_a_read_only_file_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join(REL);
        write(&p, b"TEAM-A");
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&p, perm).unwrap();
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
        let there = std::fs::read(&p).ok();
        if let Ok(m) = std::fs::metadata(&p) {
            let mut perm = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(&p, perm);
        }
        assert_eq!(freed, 0, "a read-only file was deleted");
        assert_eq!(there.as_deref(), Some(&b"TEAM-A"[..]));
        assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
    }

    /// w5: a team file another program holds open to write, or open without
    /// sharing delete, is kept; one held open only to read (sharing delete)
    /// is deleted, its bytes being the team's.
    #[test]
    fn w5_a_file_held_open_by_another_program_is_kept() {
        use std::os::windows::fs::OpenOptionsExt;
        for (what, share, write_access, kept) in
            [("open to write", 7u32, true, true), ("open without sharing delete", 1, false, true), ("open to read, sharing all", 7, false, false)]
        {
            let root = tempfile::tempdir().unwrap();
            let p = root.path().join(REL);
            write(&p, b"TEAM-A");
            let other = std::fs::OpenOptions::new().read(true).write(write_access).share_mode(share).open(&p).unwrap();
            let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
            drop(other);
            if kept {
                assert_eq!(freed, 0, "{what}: deleted");
                assert_eq!(std::fs::read(&p).ok().as_deref(), Some(&b"TEAM-A"[..]), "{what}");
            } else {
                assert_eq!(freed, 6, "{what}: not deleted");
                assert!(!p.exists(), "{what}");
            }
            assert!(private_names(root.path()).is_empty(), "{what}: {:?}", private_names(root.path()));
        }
    }

    /// w6: names that differ from the record's only in case. A player's file
    /// at the case-variant name (NTFS opens it for the record's name) is
    /// kept unless its bytes are the record's; where the folder holds both
    /// names (a case-sensitive folder), the player's variant always stays.
    #[test]
    fn w6_case_variant_names_never_lose_the_players_file() {
        // File name in another case, the player's bytes (same size).
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("MODS/Team A/replacements/A.PNG"), b"PLAYER");
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
        assert_eq!(freed, 0, "a case-variant file with the player's bytes was deleted");
        assert_eq!(std::fs::read(root.path().join("MODS/Team A/replacements/A.PNG")).unwrap(), b"PLAYER");
        // Folder name in another case.
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("MODS/TEAM A/replacements/a.png"), b"PLAYER");
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
        assert_eq!(freed, 0, "a file in a case-variant folder with the player's bytes was deleted");
        assert_eq!(std::fs::read(root.path().join("MODS/TEAM A/replacements/a.png")).unwrap(), b"PLAYER");
        // Both names in one folder, when the folder can hold both.
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("MODS/Team A/replacements");
        write(&dir.join("a.png"), b"TEAM-A");
        write(&dir.join("A.png"), b"PLAYER");
        let both = std::fs::read(dir.join("a.png")).ok().as_deref() == Some(&b"TEAM-A"[..]);
        let _ = delete_listed(root.path(), &listed(REL, b"TEAM-A")).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        println!("W6 RESULT: the folder held both case variants: {both}; left: {names:?}");
        let player_left = names.iter().any(|n| std::fs::read(dir.join(n)).ok().as_deref() == Some(&b"PLAYER"[..]));
        assert!(player_left, "the player's case-variant file was lost: {names:?}");
        assert!(private_names(root.path()).is_empty(), "{:?}", private_names(root.path()));
    }

    /// w7: a reparse point (a symbolic link to a file and to a folder
    /// outside) where a file or folder was is never opened through. Where
    /// this system cannot make a link the test says so and checks nothing.
    #[test]
    fn w7_a_reparse_point_is_never_followed() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("outside");
        write(&outside.join("a.png"), b"TEAM-A");
        write(&root.path().join("MODS/Team A/replacements/keep.txt"), b"x");
        // A link counts only when one is there afterwards (Wine 6 reports success and makes nothing).
        let is_link = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
        let file_link = std::os::windows::fs::symlink_file(outside.join("a.png"), root.path().join(REL))
            .and_then(|()| if is_link(&root.path().join(REL)) { Ok(()) } else { Err(std::io::ErrorKind::NotFound.into()) });
        let dir_link = std::os::windows::fs::symlink_dir(&outside, root.path().join("MODS/Linked"))
            .and_then(|()| if is_link(&root.path().join("MODS/Linked")) { Ok(()) } else { Err(std::io::ErrorKind::NotFound.into()) });
        // A junction too (2026-12-11): the third kind of Windows link a player can make, with `mklink /J` and no
        // privilege at all.
        let junction_link = junction(&outside, &root.path().join("MODS/Joined"))
            .and_then(|()| if is_link(&root.path().join("MODS/Joined")) { Ok(()) } else { Err(std::io::ErrorKind::NotFound.into()) });
        println!("W7 RESULT: file link made: {}, folder link made: {}", file_link.is_ok(), dir_link.is_ok());
        println!("W7 JUNCTION: made: {}", junction_link.is_ok());
        // Where links are expected, a link that
        // cannot be made is a failure, never a skip: a skip passes and checks nothing (2026-12-11).
        if std::env::var("MDL_TEST_EXPECT_LINKS").is_ok_and(|v| v == "1") {
            assert!(
                file_link.is_ok() && dir_link.is_ok() && junction_link.is_ok(),
                "MDL_TEST_EXPECT_LINKS=1 but a link could not be made: file {file_link:?}, folder {dir_link:?}, junction {junction_link:?}"
            );
        }
        if file_link.is_err() && dir_link.is_err() && junction_link.is_err() {
            println!("W7 SKIPPED: this system cannot make a link (Wine without reparse points, or no privilege)");
            return;
        }
        if file_link.is_ok() {
            assert!(held::open(root.path(), REL).is_none(), "a file link was opened as the file");
        }
        if dir_link.is_ok() {
            assert!(held::open(root.path(), "MODS/Linked/a.png").is_none(), "a folder link was opened through");
        }
        if junction_link.is_ok() {
            assert!(held::open(root.path(), "MODS/Joined/a.png").is_none(), "a junction was opened through");
            assert!(left_in_place(&root.path().join("MODS/Joined")).is_some(), "a junction was taken for a plain folder");
        }
        let mut both = listed(REL, b"TEAM-A");
        both.extend(listed("MODS/Linked/a.png", b"TEAM-A"));
        both.extend(listed("MODS/Joined/a.png", b"TEAM-A"));
        let _ = delete_listed(root.path(), &both).unwrap();
        assert_eq!(std::fs::read(outside.join("a.png")).unwrap(), b"TEAM-A", "a file was deleted through a link");
    }

    /// A junction (a mount-point reparse point) at `link` to the folder
    /// `target`, as `mklink /J` makes one. Made here with
    /// FSCTL_SET_REPARSE_POINT because Wine's cmd has no `/J`.
    #[allow(unsafe_code)]
    fn junction(target: &Path, link: &Path) -> std::io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        extern "system" {
            fn DeviceIoControl(
                handle: *mut std::ffi::c_void,
                code: u32,
                input: *const std::ffi::c_void,
                input_size: u32,
                output: *mut std::ffi::c_void,
                output_size: u32,
                returned: *mut u32,
                overlapped: *mut std::ffi::c_void,
            ) -> i32;
        }
        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let text = target.to_string_lossy();
        let plain = text.strip_prefix(r"\\?\").unwrap_or(&text).to_string();
        let substitute: Vec<u16> = format!(r"\??\{plain}").encode_utf16().collect();
        let print: Vec<u16> = plain.encode_utf16().collect();
        // REPARSE_DATA_BUFFER, mount point: tag, data length, reserved, then the substitute and print names'
        // offsets and lengths (bytes, without their NULs), then both names, each NUL-terminated.
        let names: Vec<u16> = substitute.iter().chain([&0u16]).chain(print.iter()).chain([&0u16]).copied().collect();
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(8 + names.len() * 2).expect("short path").to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for v in [0, substitute.len() * 2, substitute.len() * 2 + 2, print.len() * 2] {
            buf.extend_from_slice(&u16::try_from(v).expect("short path").to_le_bytes());
        }
        for w in &names {
            buf.extend_from_slice(&w.to_le_bytes());
        }
        std::fs::create_dir(link)?;
        let dir = std::fs::OpenOptions::new()
            .access_mode(GENERIC_WRITE)
            .custom_flags(FLAG_BACKUP_SEMANTICS | FLAG_OPEN_REPARSE_POINT)
            .open(link)?;
        let mut returned = 0u32;
        // SAFETY: a handle owned here, and an input buffer of the length given; no output buffer.
        let ok = unsafe {
            DeviceIoControl(
                dir.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buf.as_ptr().cast(),
                buf.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            drop(dir);
            let _ = std::fs::remove_dir(link);
            return Err(e);
        }
        Ok(())
    }

    /// w8: the team folder is swapped with a folder of the player's (same
    /// file name and size) between the open and the delete: nothing of the
    /// player's is deleted. Where the system refuses the rename of a folder
    /// with a file open in it, there is nothing to swap.
    #[test]
    fn w8_a_folder_swapped_under_the_held_file_never_loses_the_players_file() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join(REL), b"TEAM-A");
        write(&root.path().join("swap/replacements/a.png"), b"PLAYER");
        let swapped = std::rc::Rc::new(std::cell::Cell::new(false));
        let s = swapped.clone();
        hook(move |root: &Path, _rel: &str| {
            let mods = root.join("MODS");
            if std::fs::rename(mods.join("Team A"), root.join("tmp")).is_ok() {
                std::fs::rename(root.join("swap"), mods.join("Team A")).unwrap();
                std::fs::rename(root.join("tmp"), root.join("swap")).unwrap();
                s.set(true);
            }
        });
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A"));
        unhook();
        let freed = freed.unwrap();
        println!("W8 RESULT: swapped: {}, freed: {freed}", swapped.get());
        let player = if swapped.get() { root.path().join(REL) } else { root.path().join("swap/replacements/a.png") };
        assert_eq!(std::fs::read(player).unwrap(), b"PLAYER", "the player's file was deleted");
    }

    /// w9: names Windows' path rules read another way are refused (kept).
    #[test]
    fn w9_names_windows_reads_another_way_are_never_opened() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("MODS/x/a.png"), b"TEAM-A");
        for bad in ["MODS/x/a.png.", "MODS/x/a.png ", "MODS/CON/a.png", "MODS/x/nul.png", "MODS/x/a.png:s", "MODS/x/a?.png", "MODS/x/COM1"] {
            assert!(held::open(root.path(), bad).is_none(), "{bad:?} was opened");
        }
        assert!(held::open(root.path(), "MODS/x/a.png").is_some(), "the positive control");
    }

    /// w23: the held file is not
    /// the record's (other bytes, same size) and another program puts a new
    /// file at its name while it sits at its private name: the held file is
    /// kept under a VISIBLE name beside it, holding its own bytes, and the
    /// result says so; no private name is left.
    #[test]
    fn w23_a_file_whose_name_was_taken_is_kept_under_a_visible_name() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join(REL), b"PLAYER-OLD!");
        NOTES.with(|n| n.borrow_mut().clear());
        AFTER_PRIVATE_RENAME.with(|h| {
            *h.borrow_mut() = Some(Box::new(|path: &Path| std::fs::write(path, b"NEWCOMER").unwrap()));
        });
        let freed = delete_listed(root.path(), &listed(REL, b"TEAM-A-XXXX"));
        AFTER_PRIVATE_RENAME.with(|h| *h.borrow_mut() = None);
        assert_eq!(freed.unwrap(), 0);
        let dir = root.path().join("MODS/Team A/replacements");
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let notes = NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()));
        println!("W23 RESULT: left {names:?}; notes {notes:?}");
        assert!(private_names(root.path()).is_empty(), "a private name is left: {:?}", private_names(root.path()));
        assert_eq!(std::fs::read(dir.join("a.png")).unwrap(), b"NEWCOMER", "the other program's file");
        let kept: Vec<&String> = names.iter().filter(|n| n.starts_with("a (kept by launcher ") && n.ends_with(").png")).collect();
        assert_eq!(kept.len(), 1, "{names:?}");
        assert_eq!(sha(&std::fs::read(dir.join(kept[0])).unwrap()), sha(b"PLAYER-OLD!"), "the kept file holds the player's bytes");
        assert!(notes.iter().any(|n| n.contains(kept[0].as_str())), "the result does not name it: {notes:?}");
    }

    /// w24: a host (unix) symlink,
    /// to a file and to a folder outside, under Wine or Proton. The job makes
    /// them before the run (MDL_TEST_HOSTLINK = the Windows path of a folder
    /// holding `root/` and `outside/`); without it the test says so.
    #[test]
    fn w24_a_host_symlink_is_never_followed() {
        let Ok(base) = std::env::var("MDL_TEST_HOSTLINK") else {
            println!("W24 SKIPPED: no MDL_TEST_HOSTLINK (host links are made by the Wine job)");
            return;
        };
        let base = PathBuf::from(base);
        let (root, outside) = (base.join("root"), base.join("outside"));
        assert_eq!(std::fs::read(outside.join("a.png")).unwrap(), b"TEAM-A", "the fixture");
        let file_link = root.join("MODS/x/ulink.png");
        let dir_link = root.join("MODS/ulinkdir");
        let (f_open, d_open) = (held::open(&root, "MODS/x/ulink.png").is_some(), held::open(&root, "MODS/ulinkdir/a.png").is_some());
        let (f_stays, d_stays) = (left_in_place(&file_link), left_in_place(&dir_link));
        println!("W24 RESULT: held opens file link {f_open}, folder link {d_open}; stays: file {f_stays:?}, folder {d_stays:?}");
        let mut both = listed("MODS/x/ulink.png", b"TEAM-A");
        both.extend(listed("MODS/ulinkdir/a.png", b"TEAM-A"));
        let freed = delete_listed(&root, &both).unwrap();
        assert_eq!(std::fs::read(outside.join("a.png")).ok().as_deref(), Some(&b"TEAM-A"[..]), "deleted through a host file link");
        assert_eq!(std::fs::read(outside.join("d/a.png")).ok().as_deref(), Some(&b"TEAM-A"[..]), "deleted through a host folder link");
        assert_eq!(freed, 0);
        assert!(!f_open && !d_open, "a host link was held as the file");
        assert!(f_stays.is_some() && d_stays.is_some(), "a host link would be moved by its name");
    }
}
// WINDOWS-PRUNE-TESTS-END
