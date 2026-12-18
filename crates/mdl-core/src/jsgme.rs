//! The Madden Deluxe pack's JSGME mods, read so the launcher can compose them
//! into the pack folder PenguinScreen2 loads (`crate::mods::penguinscreen2`).
//!
//! JSGME (the Generic Mod Enabler) keeps one folder per mod under `MODS/`,
//! holding a mirror of the tree it changes. Nothing here writes: the mods
//! folder stays exactly as the texture downloader left it.

use std::path::{Path, PathBuf};

use crate::platform::{Error, Result};

fn invalid(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message,
    ))
}

/// Join a forward-slash relative path onto a root, one segment at a time.
///
/// Segment by segment rather than as one string, so a path written with forward
/// slashes lands correctly on a platform that uses backslashes.
fn join_relative(root: &Path, relative: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    for segment in relative.split('/').filter(|s| !s.is_empty()) {
        out = out.join(segment);
    }
    out
}

#[derive(Debug)]
struct WalkedFile {
    relative: String,
    bytes: u64,
}

#[derive(Debug, Default)]
struct Walked {
    files: Vec<WalkedFile>,
    unsupported: Vec<PathBuf>,
}

/// Walk a tree, classifying by `symlink_metadata` so a symlinked directory is
/// never descended into and cannot make the walk circle.
fn walk_tree(root: &Path) -> Result<Walked> {
    let mut out = Walked::default();
    let mut stack = vec![(root.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = stack.pop() {
        let reader = std::fs::read_dir(&dir).map_err(|source| Error::Io {
            path: dir.clone(),
            source,
        })?;
        for entry in reader {
            let entry = entry.map_err(|source| Error::Io {
                path: dir.clone(),
                source,
            })?;
            let path = entry.path();
            let raw = entry.file_name();
            let Some(name) = raw.to_str() else {
                out.unsupported.push(path);
                continue;
            };
            let relative = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            let meta = std::fs::symlink_metadata(&path).map_err(|source| Error::Io {
                path: path.clone(),
                source,
            })?;
            let kind = meta.file_type();
            if kind.is_dir() {
                stack.push((path, relative));
            } else if kind.is_file() {
                out.files.push(WalkedFile {
                    relative,
                    bytes: meta.len(),
                });
            } else {
                out.unsupported.push(path);
            }
        }
    }

    out.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(out)
}

// ---------------------------------------------------------------------------
// Madden Deluxe JSGME mods (PlayStation 2)
// ---------------------------------------------------------------------------
//
// The Madden 09 Deluxe texture pack ships its JSGME mods beside the pack, in
// the game's texture folder: `<textures>/SLUS-21770/MODS/<mod name>/`. Its
// README gives the shape, `[mods folder]\[name of mod]\replacements\...`, so a
// mod mirrors the pack's own `replacements/` folder, and the JSGME root is the
// game's texture folder, not the emulator's data folder.
// Measured on the pack's repository: `MODS/Wild Card Field/replacements/
// - 1 2 user-customs/- 1 wild card/<texture>.png`.
//
// Nothing here writes. The launcher composes from these folders into the pack
// folder PenguinScreen2 loads (`crate::mods::penguinscreen2`), and the mods
// folder stays exactly as the texture downloader left it.

/// The folder a Deluxe JSGME mod mirrors, inside the mod folder.
pub const DELUXE_MIRROR: &str = "replacements";
/// The folder the Deluxe pack keeps its JSGME mods in, inside the game's
/// texture folder.
pub const DELUXE_MODS_DIR: &str = "MODS";

/// One file a Deluxe JSGME mod places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeluxeModFile {
    /// Path relative to `replacements/`, forward slashes.
    pub relative: String,
    pub path: PathBuf,
    pub bytes: u64,
}

/// A Deluxe JSGME mod, read from its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeluxeMod {
    /// The folder name, which is the name the player sees in JSGME.
    pub name: String,
    pub files: Vec<DeluxeModFile>,
    /// Files outside `replacements/` (a readme, a memory card), which are not
    /// textures and are not placed. Reported so nothing is dropped silently.
    pub not_textures: Vec<String>,
}

/// The mod names in a Deluxe `MODS/` folder, sorted. JSGME's own folders
/// (`!BACKUP`, `!INSTLOGS`) and hidden folders are not mods.
pub fn deluxe_mod_names(mods_root: &Path) -> Result<Vec<String>> {
    let reader = match std::fs::read_dir(mods_root) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(Error::Io { path: mods_root.to_path_buf(), source }),
    };
    let mut names = Vec::new();
    for entry in reader.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
        if name.starts_with('!') || name.starts_with('.') {
            continue;
        }
        if std::fs::symlink_metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Read one Deluxe JSGME mod by its folder name.
///
/// The name is a player's choice from [`deluxe_mod_names`], so it is refused
/// when it could name anything but a folder directly inside `MODS/`.
pub fn read_deluxe_mod(mods_root: &Path, name: &str) -> Result<DeluxeMod> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.starts_with('!')
    {
        return Err(invalid(format!("{name:?} is not the name of a JSGME mod folder")));
    }
    let folder = mods_root.join(name);
    // A mod folder that is a link reads files from somewhere else: refused
    // like any other bad mod name, and never followed.
    if std::fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(invalid(format!(
            "The JSGME mod {name:?} in {} is a link to another folder, so it is not read. \
             Put the mod's own folder there instead.",
            mods_root.display()
        )));
    }
    if !folder.is_dir() {
        return Err(invalid(format!(
            "There is no JSGME mod called {name:?} in {}. Install it with the texture downloader first.",
            mods_root.display()
        )));
    }
    let walked = walk_tree(&folder)?;
    if !walked.unsupported.is_empty() {
        return Err(invalid(format!(
            "The JSGME mod {name:?} holds a link or a name that is not text ({}), so it is not read.",
            walked.unsupported[0].display()
        )));
    }
    let mut files = Vec::new();
    let mut not_textures = Vec::new();
    let prefix = format!("{DELUXE_MIRROR}/");
    for f in walked.files {
        match f.relative.strip_prefix(&prefix) {
            Some(rest) if !rest.is_empty() => files.push(DeluxeModFile {
                relative: rest.to_string(),
                path: join_relative(&folder, &f.relative),
                bytes: f.bytes,
            }),
            _ => not_textures.push(f.relative),
        }
    }
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(DeluxeMod { name: name.to_string(), files, not_textures })
}

#[cfg(test)]
mod deluxe_tests {
    use super::*;

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    /// The README's shape, `MODS/<mod>/replacements/...`: what is under
    /// `replacements/` is placed, relative to it; anything else is named and
    /// left; JSGME's own folders are not mods.
    #[test]
    fn a_deluxe_mod_mirrors_the_packs_replacements_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("MODS");
        put(&mods, "Wild Card Field/replacements/- 1 2 user-customs/- 1 wild card/aa-bb-00006214.png", b"field");
        put(&mods, "Wild Card Field/readme.txt", b"hi");
        put(&mods, "!BACKUP/x.png", b"backup");
        put(&mods, "!INSTLOGS/Wild Card Field install.log", b"log");
        assert_eq!(deluxe_mod_names(&mods).unwrap(), vec!["Wild Card Field".to_string()]);
        let m = read_deluxe_mod(&mods, "Wild Card Field").unwrap();
        assert_eq!(m.files.len(), 1, "{m:?}");
        assert_eq!(m.files[0].relative, "- 1 2 user-customs/- 1 wild card/aa-bb-00006214.png");
        assert_eq!(m.files[0].bytes, 5);
        assert_eq!(m.not_textures, vec!["readme.txt".to_string()]);
        for bad in ["..", "a/b", "!BACKUP", "", "Not There"] {
            assert!(read_deluxe_mod(&mods, bad).is_err(), "{bad:?} must be refused");
        }
        assert!(deluxe_mod_names(&dir.path().join("none")).unwrap().is_empty());
    }
}
