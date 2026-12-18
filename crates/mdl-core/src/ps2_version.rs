//! The release version of the PenguinScreen2 build the player chose, read
//! from the AppStream metainfo it carries (`<release version="...">`).
//!
//! PenguinScreen2's release builds carry one of three stamps: a release
//! (`1.0`, later `1.0.1`, `1.1`), a release candidate (`1.0-rc4`; until
//! 2026-12-15 spelled `1.0rc3`, both are read) or a dev build
//! (`1.0-dev.g<12 hex>`). A build counts as a release when its stamp matches
//! `^[0-9]+\.[0-9]+(\.[0-9]+)?(-?rc[0-9]+)?$`, and as 1.0 or later when its
//! number is 1.0 or more; a release candidate counts by its number (`1.0-rc4`
//! is 1.0 or later).
//! A dev stamp (`1.0-dev.g<12 hex>`, plus `-dirty`) counts by its base
//! number, as its own case ([`RuntimeVersion::Dev`]), never as a release.
//! Anything else is unknown, which callers treat as older: the
//! `git describe` form the AppImage recipe writes today (`v1.0-3513-g...`),
//! no metainfo, or one that cannot be read.
//!
//! Where it is read:
//! - an AppImage: `usr/share/metainfo/` inside it, through
//!   [`crate::appimage::files_under`] (the AppImage recipe names the file
//!   `net.pcsx2.PCSX2.appdata.xml`; a `.metainfo.xml` is read too);
//! - a folder (an extracted AppImage, which has `AppRun` at its root): the
//!   same folder under that root. A program whose folder is not such a root
//!   (a system install in `/usr/bin`) is unknown: the metainfo beside it
//!   belongs to every program installed there;
//! - a Windows program (`pscreen2-qt.exe` from the PenguinScreen2 Windows
//!   folder): a metainfo file BESIDE it, in its own folder (`*.metainfo.xml`
//!   or `*.appdata.xml`), read by the same reader. The Windows folder carries
//!   none yet (2026-12-10: the kept build has no metainfo, and the program's
//!   VERSIONINFO says 0.0.0.0), so its version is unknown, with a reason that
//!   says so, until PenguinScreen2's Windows collector ships the file.
//!
//! The launcher does not run a Flatpak PenguinScreen2, so a Flatpak's
//! `files/share/metainfo` is not read.
//!
//! The XML is read by hand, not by a full parser: the first `<release>`
//! element inside `<releases>` (AppStream lists the newest first), its
//! `version` attribute in double or single quotes. A file without a closed
//! `<component>`, `<releases>` or `<release>` is unknown.

use std::path::{Path, PathBuf};

/// The folder of AppStream metadata, relative to an AppImage's root.
pub const METAINFO_DIR: &str = "usr/share/metainfo";

/// What the launcher knows of a PenguinScreen2 build's version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeVersion {
    /// A release or release candidate stamp, as written (`1.0`, `1.0rc3`).
    Release(String),
    /// A dev build of a base version, as the derive's default `--stamp dev`
    /// writes it (`1.0-dev.g0123456789ab`, and `...-dirty` from a tree with
    /// uncommitted changes). It counts by its base number, but is never a
    /// [`RuntimeVersion::Release`].
    Dev {
        /// The base version (`1.0`, `1.0.1`): a release number, never a release candidate.
        base: String,
        /// The 12 lowercase hex digits of the source commit.
        commit: String,
        /// Built from a tree with uncommitted changes.
        dirty: bool,
    },
    /// Not a release stamp, or none could be read; why, in words.
    Unknown(String),
}

impl RuntimeVersion {
    /// Whether this is a release (or release candidate) numbered 1.0 or later.
    pub fn is_1_0_or_later(&self) -> bool {
        match self {
            RuntimeVersion::Release(v) => stamp_is_1_0_or_later(v),
            RuntimeVersion::Dev { base, .. } => stamp_is_1_0_or_later(base),
            RuntimeVersion::Unknown(_) => false,
        }
    }

    /// The version in words for a log line or a note.
    pub fn describe(&self) -> String {
        match self {
            RuntimeVersion::Release(v) => v.clone(),
            RuntimeVersion::Dev { base, commit, dirty } => {
                format!("{base} (dev build g{commit}{})", if *dirty { ", from a tree with uncommitted changes" } else { "" })
            }
            RuntimeVersion::Unknown(reason) => format!("unknown: {reason}"),
        }
    }
}

/// Reads `<base>-dev.g<12 lowercase hex>[-dirty]` (the shape the derive's
/// `version_stamp` writes for `--stamp dev`): the base must be a plain
/// release number, so `1.0rc3-dev.g...` is not read.
fn dev_stamp(stamp: &str) -> Option<(String, String, bool)> {
    let (base, rest) = stamp.split_once("-dev.g")?;
    if base.contains("rc") || release_numbers(base).is_none() {
        return None;
    }
    let (commit, dirty) = match rest.strip_suffix("-dirty") {
        Some(c) => (c, true),
        None => (rest, false),
    };
    if commit.len() != 12 || !commit.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    Some((base.to_string(), commit.to_string(), dirty))
}

/// The numbers of a release stamp (`1.0.1` -> `[1, 0, 1]`, `1.0-rc4` and
/// `1.0rc3` -> `[1, 0]`), or `None` when the stamp is not a release or release
/// candidate.
pub fn release_numbers(stamp: &str) -> Option<Vec<u64>> {
    let number = match stamp.find("rc") {
        Some(at) => {
            let rc = &stamp[at + 2..];
            if rc.is_empty() || !rc.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // One hyphen before "rc" (the spelling since 2026-12-15) or none.
            let number = &stamp[..at];
            number.strip_suffix('-').unwrap_or(number)
        }
        None => stamp,
    };
    let parts: Vec<&str> = number.split('.').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    parts.iter().map(|p| p.parse::<u64>().ok()).collect()
}

/// Whether `stamp` is a release (or release candidate) numbered 1.0 or later.
pub fn stamp_is_1_0_or_later(stamp: &str) -> bool {
    release_numbers(stamp).is_some_and(|n| n.as_slice() >= [1u64, 0].as_slice())
}

/// What a version stamp is: a release, or unknown with the reason.
pub fn classify(stamp: &str) -> RuntimeVersion {
    if release_numbers(stamp).is_some() {
        RuntimeVersion::Release(stamp.to_string())
    } else if let Some((base, commit, dirty)) = dev_stamp(stamp) {
        RuntimeVersion::Dev { base, commit, dirty }
    } else {
        RuntimeVersion::Unknown(format!("its version {stamp:?} is not a release stamp"))
    }
}

/// The `version` of the first `<release>` in `<releases>`, or `None` when the
/// file does not have that shape.
pub fn release_version_in(xml: &str) -> Option<String> {
    let component = xml.find("<component")?;
    xml[component..].find("</component>")?;
    let releases_at = component + xml[component..].find("<releases>")?;
    let body_start = releases_at + "<releases>".len();
    let body_end = body_start + xml[body_start..].find("</releases>")?;
    let body = &xml[body_start..body_end];
    // The first `<release` that is a whole tag name (not `<releases`).
    let mut from = 0;
    let tag = loop {
        let at = from + body[from..].find("<release")?;
        let after = body[at + "<release".len()..].chars().next()?;
        if after.is_whitespace() || after == '>' || after == '/' {
            let end = at + body[at..].find('>')?;
            break &body[at + "<release".len()..end];
        }
        from = at + 1;
    };
    attribute(tag, "version")
}

/// An attribute's value in the text of one start tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let before_ok = at == 0 || rest[..at].ends_with(char::is_whitespace);
        let after = rest[at + name.len()..].trim_start();
        if before_ok {
            if let Some(value) = after.strip_prefix('=') {
                let value = value.trim_start();
                let quote = value.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let inner = &value[1..];
                    let end = inner.find(quote)?;
                    return Some(inner[..end].to_string());
                }
                return None;
            }
        }
        rest = &rest[at + name.len()..];
    }
    None
}

/// The version from a set of metainfo files (name, bytes): unknown when there
/// is none, when one cannot be read, or when they disagree.
fn version_of_files(files: &[(String, Vec<u8>)], whence: &str) -> RuntimeVersion {
    let wanted: Vec<&(String, Vec<u8>)> = files.iter().filter(|(name, _)| is_metainfo_name(name)).collect();
    if wanted.is_empty() {
        return RuntimeVersion::Unknown(format!("{whence} has no AppStream metainfo"));
    }
    let mut found: Option<String> = None;
    for (name, bytes) in wanted {
        let Some(v) = std::str::from_utf8(bytes).ok().and_then(release_version_in) else {
            return RuntimeVersion::Unknown(format!("{whence}: {name} has no readable <release version>"));
        };
        match &found {
            Some(f) if *f != v => {
                return RuntimeVersion::Unknown(format!("{whence}: its metainfo files name two versions, {f:?} and {v:?}"));
            }
            _ => found = Some(v),
        }
    }
    classify(&found.unwrap_or_default())
}

/// A file name in the metainfo folder that holds AppStream metadata.
fn is_metainfo_name(name: &str) -> bool {
    !name.contains('/') && (name.ends_with(".metainfo.xml") || name.ends_with(".appdata.xml"))
}

/// The root of a folder build `runtime` runs from: the folder holding
/// `AppRun` that is the program's own folder (`<root>/AppRun`) or two above
/// it (`<root>/usr/bin/<program>`).
fn folder_root(runtime: &Path) -> Option<PathBuf> {
    let bin = runtime.parent()?;
    let candidates = [Some(bin.to_path_buf()), bin.parent().and_then(Path::parent).map(Path::to_path_buf)];
    candidates.into_iter().flatten().find(|root| root.join("AppRun").exists())
}

/// The note said when a build's version is unknown: the texture pack is
/// not passed and the conversion file is withheld, so the game starts with
/// its own textures. `None` for a release 1.0 or later. Said, never silent.
pub fn texture_note(version: &RuntimeVersion) -> Option<String> {
    match version {
        RuntimeVersion::Unknown(reason) => Some(format!(
            "The Deluxe texture pack is not used with this PenguinScreen2: {reason}. The game starts with its own \
             textures."
        )),
        RuntimeVersion::Release(v) if !stamp_is_1_0_or_later(v) => Some(format!(
            "The Deluxe texture pack is not used with this PenguinScreen2: its release {v} is older than 1.0. The \
             game starts with its own textures."
        )),
        RuntimeVersion::Dev { base, .. } if !stamp_is_1_0_or_later(base) => Some(format!(
            "The Deluxe texture pack is not used with this PenguinScreen2: it is a dev build of {base}, older than \
             1.0. The game starts with its own textures."
        )),
        RuntimeVersion::Release(_) | RuntimeVersion::Dev { .. } => None,
    }
}

/// Said when a Windows PenguinScreen2 has no metainfo beside it.
pub const NO_WINDOWS_METAINFO: &str = "this Windows PenguinScreen2 has no AppStream metainfo file beside its program \
     (a *.metainfo.xml in the program's own folder), so its version cannot be read";

/// The version of a Windows program from the metainfo files in its own
/// folder.
fn beside_windows_program(runtime: &Path) -> RuntimeVersion {
    let Some(dir) = runtime.parent() else { return RuntimeVersion::Unknown(NO_WINDOWS_METAINFO.to_string()) };
    let Ok(entries) = std::fs::read_dir(dir) else { return RuntimeVersion::Unknown(NO_WINDOWS_METAINFO.to_string()) };
    let mut files = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_metainfo_name(&name) && e.file_type().is_ok_and(|t| t.is_file()) {
            match std::fs::read(e.path()) {
                Ok(bytes) => files.push((name, bytes)),
                Err(_) => return RuntimeVersion::Unknown(format!("its folder: {name} could not be read")),
            }
        }
    }
    if files.is_empty() {
        return RuntimeVersion::Unknown(NO_WINDOWS_METAINFO.to_string());
    }
    files.sort();
    version_of_files(&files, "its folder")
}

/// The release version of the PenguinScreen2 build at `runtime` (an AppImage,
/// or a program in an extracted AppImage folder).
pub fn runtime_version(runtime: &Path) -> RuntimeVersion {
    if runtime.is_file() && crate::appimage::is_appimage(runtime) {
        return match crate::appimage::files_under(runtime, METAINFO_DIR, is_metainfo_name) {
            Some(files) => version_of_files(&files, "the AppImage"),
            None => RuntimeVersion::Unknown("the AppImage's files could not be read".to_string()),
        };
    }
    if crate::appimage::is_pe_program(runtime) {
        return beside_windows_program(runtime);
    }
    let Some(root) = folder_root(runtime) else {
        return RuntimeVersion::Unknown("it is neither an AppImage nor in an extracted AppImage folder".to_string());
    };
    let dir = root.join(METAINFO_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return RuntimeVersion::Unknown("its folder has no AppStream metainfo".to_string());
    };
    let mut files = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_metainfo_name(&name) && e.file_type().is_ok_and(|t| t.is_file()) {
            match std::fs::read(e.path()) {
                Ok(bytes) => files.push((name, bytes)),
                Err(_) => return RuntimeVersion::Unknown(format!("its folder: {name} could not be read")),
            }
        }
    }
    files.sort();
    version_of_files(&files, "its folder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_stamps_and_the_rest() {
        for (stamp, later) in [("1.0", true), ("1.0.1", true), ("1.1", true), ("1.0rc3", true), ("1.0-rc4", true), ("1.0.1-rc1", true), ("2.0", true), ("10.0", true), ("0.9", false), ("0.9rc1", false), ("0.9-rc1", false), ("0.9.9", false)] {
            assert!(release_numbers(stamp).is_some(), "{stamp} is a release stamp");
            assert_eq!(stamp_is_1_0_or_later(stamp), later, "{stamp}");
        }
        for stamp in ["1.0-dev.g0123456789ab", "1.0-dev.g0123456789ab-dirty", "v1.0-1234-gabc", "v1.0", "1", "1.0.0.1", "1.0rc", "1.0-rc", "1.0--rc3", "1.0_rc3", "1.0.rc3", "-rc3", "1.0-rc3-dev.g0123456789ab", "1..0", "", " 1.0", "1.0 ", "1.0rc3x", "1.0-rc3x"] {
            assert_eq!(release_numbers(stamp), None, "{stamp:?} is not a release stamp");
            assert!(!stamp_is_1_0_or_later(stamp), "{stamp:?}");
        }
    }

    #[test]
    fn dev_stamps_count_by_their_base_and_the_look_alikes_stay_unknown() {
        for (stamp, base, dirty, later) in [
            ("1.0-dev.g0123456789ab", "1.0", false, true),
            ("1.0-dev.g0123456789ab-dirty", "1.0", true, true),
            ("1.0.1-dev.gabcdef012345", "1.0.1", false, true),
            ("2.0-dev.g0123456789ab", "2.0", false, true),
            ("0.9-dev.g0123456789ab", "0.9", false, false),
        ] {
            let v = classify(stamp);
            assert!(matches!(&v, RuntimeVersion::Dev { base: b, dirty: d, .. } if b == base && *d == dirty), "{stamp}: {v:?}");
            assert_eq!(v.is_1_0_or_later(), later, "{stamp}");
            assert_eq!(texture_note(&v).is_some(), !later, "{stamp}");
        }
        assert!(classify("1.0-dev.g0123456789ab").describe().contains("1.0 (dev build g0123456789ab)"));
        for stamp in ["1.0rc3-dev.g0123456789ab", "1.0-dev", "1.0-dev.g", "1.0-dev.g0123456789a", "1.0-dev.g0123456789abc", "1.0-dev.g0123456789AB", "1.0-dev.g0123456789zz", "1.0-dev.g0123456789ab-dirt", "1.0-dev.g0123456789ab-dirty-dirty", "-dev.g0123456789ab", "v1.0-dev.g0123456789ab", "1-dev.g0123456789ab", "1.0--rc3", "v1.0-1234-gabc"] {
            let v = classify(stamp);
            assert!(matches!(v, RuntimeVersion::Unknown(_)), "{stamp:?}: {v:?}");
            assert!(!v.is_1_0_or_later(), "{stamp:?}");
        }
    }

    /// W2 (Q1): a Windows PenguinScreen2 folder, `pscreen2-qt.exe` with its
    /// metainfo beside it, gives the metainfo's release; without one, the
    /// version is unknown and the reason names the missing file. Read the same
    /// on every system (only the file's bytes and folder matter).
    #[test]
    fn a_windows_programs_version_is_read_from_the_metainfo_beside_it() {
        let mut pe = vec![0u8; 0x80 + 24];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pscreen2-qt.exe");
        std::fs::write(&exe, &pe).unwrap();
        std::fs::create_dir_all(dir.path().join("resources")).unwrap();
        let none = runtime_version(&exe);
        assert!(matches!(&none, RuntimeVersion::Unknown(r) if r.contains("metainfo") && r.contains("beside")), "{none:?}");
        assert!(!none.is_1_0_or_later());
        let note = texture_note(&none).expect("an unknown version is said");
        assert!(note.contains("not used") && note.contains("beside"), "{note}");
        let xml = "<component type=\"desktop\"><releases><release version=\"1.0rc3\" date=\"2026-12-01\"/></releases></component>";
        std::fs::write(dir.path().join("pscreen2-qt.metainfo.xml"), xml).unwrap();
        assert_eq!(runtime_version(&exe), RuntimeVersion::Release("1.0rc3".to_string()));
        assert!(runtime_version(&exe).is_1_0_or_later());
        assert_eq!(texture_note(&runtime_version(&exe)), None);
        assert!(texture_note(&RuntimeVersion::Release("0.9".into())).is_some_and(|n| n.contains("older than 1.0")));
        std::fs::write(dir.path().join("pscreen2-qt.metainfo.xml"), xml.replace("1.0rc3", "1.0-dev.g0123456789ab")).unwrap();
        assert!(matches!(runtime_version(&exe), RuntimeVersion::Dev { .. }), "a dev stamp is not a release");
        assert!(runtime_version(&exe).is_1_0_or_later(), "a dev build of 1.0 counts as 1.0");
        assert_eq!(texture_note(&runtime_version(&exe)), None);
        std::fs::write(dir.path().join("pscreen2-qt.metainfo.xml"), xml.replace("1.0rc3", "1.0-dev.g")).unwrap();
        assert!(!runtime_version(&exe).is_1_0_or_later(), "a dev stamp with no hex stays unknown");
        // A file that only starts with MZ is not a Windows program: no read beside it.
        std::fs::write(dir.path().join("pscreen2-qt.metainfo.xml"), xml).unwrap();
        let fake = dir.path().join("fake.exe");
        std::fs::write(&fake, b"MZ not a program").unwrap();
        assert!(!runtime_version(&fake).is_1_0_or_later());
    }

    #[test]
    fn the_first_release_in_releases_is_read() {
        let xml = "<?xml version=\"1.0\"?>\n<component type=\"desktop\">\n  <releases>\n    <release date=\"2026-11-19\" version=\"1.0rc3\" />\n    <release version=\"0.9\"/>\n  </releases>\n</component>\n";
        assert_eq!(release_version_in(xml).as_deref(), Some("1.0rc3"));
        assert_eq!(release_version_in(&xml.replace('"', "'")).as_deref(), Some("1.0rc3"), "single quotes");
        assert_eq!(release_version_in(&xml[..xml.len() - 20]), None, "cut short");
        assert_eq!(release_version_in("<component><releases></releases></component>"), None);
        assert_eq!(release_version_in("<component><releases><release date=\"x\"/></releases></component>"), None);
    }
}
