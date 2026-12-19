//! A Madden 09 Deluxe version's PenguinScreen2 conversion file, written by
//! the launcher when the running PenguinScreen2 has none for its disc.
//!
//! PenguinScreen2 (vr-mods v2) chooses a `kind: conversion` file by the disc's
//! executable CRC, ahead of the stock serial's profile; the game list then
//! shows the conversion's `mod.name (vversion)`, and its `textures.pack`
//! names the texture pack to load. The release ships these files in its own
//! `vr-mods/` folder; a player's data folder has a user tier,
//! `<data>/vrmods/<SERIAL>/<slug>--v<n>.yaml`, which the emulator reads too.
//! The launcher writes its own file there, `madden09-deluxe-launcher-<version
//! slug>--v1.yaml`, unless the emulator already has one that will do.
//!
//! Rules this follows:
//! - **Its own file-name stem.** PenguinScreen2 matches vr-mods files by name
//!   before it looks at CRCs: a user file with a shipped file's exact name
//!   replaces that file whole, and of one stem (the part before `--v`) only
//!   the newest `--v` loads, whatever the tier. The shipped files are named
//!   `madden09-deluxe-<slug>--v1.yaml`, so the launcher's file carries
//!   `-launcher-` in its stem. Its own files under the old name
//!   (`madden09-deluxe-<slug>--v1.yaml`, which equals the shipped name for
//!   0.6 and 0.5) are removed.
//! - **It overrides a built-in file unless that file covers its version.**
//!   Newer PenguinScreen2 builds let a user-tier
//!   conversion file take each CRC it shares with a built-in one. When a file
//!   the emulator ships lists the CRC and its `mod.version` covers the
//!   launcher's version (one of its `/`-separated parts is the same or a
//!   newer dotted number: "0.6 / 0.6.1" covers 0.6.1, not 0.7), the launcher
//!   defers: its own files for the CRC are removed and none is written.
//!   Otherwise (no part covers, or the `mod.version` cannot be read) the
//!   launcher writes its own file, which overrides the built-in one for that
//!   CRC. The emulator's own `vr-mods/` is read in a folder beside the
//!   program or inside its AppImage.
//! - **One user file per CRC.** Several Deluxe versions share one executable
//!   and so one CRC (0.6 and 0.6.1 are both `3293EB6A`), and two user-tier
//!   files that list one CRC are an emulator error. A user-tier file the
//!   launcher did not write that lists the CRC (in every folder named for the
//!   serial in any case, at any depth, with the CRC in a flow (`crcs: [..]`)
//!   or block (`crcs:` then `- ..`) list) makes the launcher defer: its own
//!   files for the CRC are removed, and that file is never touched. The
//!   launcher's own file for another version of the same CRC is kept as it
//!   is. (Which version's pack such a file names, when several kept versions
//!   share its CRC, is not decided here.)
//! - **The player's switch stays.** PenguinScreen2's Mods menu turns a
//!   conversion off by rewriting its `enabled:` line; the launcher keeps that
//!   value when it rewrites its own file.
//! - **Never a file it did not write.** A file the launcher wrote starts with
//!   [`CONVERSION_MARK`]; any other file is never changed or removed.
//! - The file names the pack by its base name (`textures.pack`), so the
//!   pack folder's `--v` part can follow pack updates.

use std::path::{Path, PathBuf};

use crate::mods::penguinscreen2::version_slug;
use crate::platform::{Error, Result};

/// The first line of every conversion file the launcher writes.
pub const CONVERSION_MARK: &str = "# Written by the Madden Deluxe launcher (mdl.ps2.conversion.v1).";
/// Whose conversion it describes.
pub const DELUXE_TEAM: &str = "the Madden Deluxe team";

fn refused(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message))
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

/// `<emulator data>/vrmods/<serial>`: the user tier.
pub fn user_tier_dir(emulator_data: &Path, serial: &str) -> PathBuf {
    emulator_data.join("vrmods").join(serial)
}

/// The start of every launcher conversion file's name: its own stem, never a
/// shipped file's.
pub const FILE_NAME_PREFIX: &str = "madden09-deluxe-launcher-";

/// `madden09-deluxe-launcher-<version slug>--v1.yaml`.
pub fn conversion_file_name(version: &str) -> String {
    format!("{FILE_NAME_PREFIX}{}--v1.yaml", version_slug(version))
}

/// The name the launcher used before it had its own stem,
/// `madden09-deluxe-<version slug>--v1.yaml` (the shipped name for 0.6 and
/// 0.5).
fn old_conversion_file_name(version: &str) -> String {
    format!("madden09-deluxe-{}--v1.yaml", version_slug(version))
}

/// Whether a path carries the launcher's own file-name stem.
fn has_launcher_name(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(FILE_NAME_PREFIX))
}

/// The file the launcher writes for one version.
pub fn conversion_text(serial: &str, version: &str, crc: u32, pack_base: &str) -> String {
    conversion_text_enabled(serial, version, crc, pack_base, true)
}

/// [`conversion_text`] with its `enabled:` value.
fn conversion_text_enabled(serial: &str, version: &str, crc: u32, pack_base: &str, enabled: bool) -> String {
    let quoted = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    format!(
        "{CONVERSION_MARK}\n\
         # It replaces or removes only files that start with that line.\n\
         #\n\
         # This file is data ABOUT Madden 09 Deluxe, a conversion of Madden NFL 09 made by {DELUXE_TEAM}. It contains\n\
         # none of the conversion and none of the game: it only tells PenguinScreen2 which disc is that version (by its\n\
         # executable's CRC) and which texture pack it uses.\n\
         {serial}:\n\
         \x20 kind: conversion\n\
         \x20 version: \"1\"\n\
         \x20 enabled: {enabled}\n\
         \x20 mod:\n\
         \x20   name: \"Madden 09 Deluxe\"\n\
         \x20   version: {}\n\
         \x20   by: {}\n\
         \x20 crcs: [0x{crc:08X}]\n\
         \x20 tiers: [screen]\n\
         \x20 textures: {{ pack: {}, classicNames: true }}\n",
        quoted(version),
        quoted(DELUXE_TEAM),
        quoted(pack_base),
    )
}

/// Whether a vr-mods file lists `crc` in a `crcs:` list: a flow list
/// (`crcs: [0x3293EB6A, 084562FF]`, over several lines too), a block list
/// (`crcs:` then `- 0x3293EB6A` lines), or one value; the key may be a list
/// item's first key (`- crcs: [..]`) or quoted. Hex with or without `0x`, any
/// case; `#` starts a comment.
pub fn lists_crc(text: &str, crc: u32) -> bool {
    let want = format!("{crc:08x}");
    let has = |s: &str| {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .map(|w| w.strip_prefix("0x").unwrap_or(w))
            .any(|w| w == want)
    };
    let lines: Vec<String> = text.lines().map(|l| l.split('#').next().unwrap_or("").to_ascii_lowercase()).collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let body = line.trim_start().trim_start_matches("- ").trim_start();
        let Some((key, value)) = body.split_once(':') else {
            i += 1;
            continue;
        };
        if key.trim().trim_matches(|c| c == '"' || c == '\'') != "crcs" {
            i += 1;
            continue;
        }
        let value = value.trim();
        if value.starts_with('[') {
            // A flow list, up to its closing bracket.
            let mut list = value.to_string();
            let mut j = i;
            while !list.contains(']') && j + 1 < lines.len() {
                j += 1;
                list.push(' ');
                list.push_str(&lines[j]);
            }
            if has(&list) {
                return true;
            }
            i = j + 1;
        } else if !value.is_empty() {
            if has(value) {
                return true;
            }
            i += 1;
        } else {
            // A block list: the `- ` lines after it, at its indentation or deeper.
            let at = indent(line);
            let mut j = i + 1;
            while j < lines.len() {
                let l = &lines[j];
                if l.trim().is_empty() {
                    j += 1;
                    continue;
                }
                if indent(l) < at || !l.trim_start().starts_with('-') {
                    break;
                }
                if has(l.trim_start().trim_start_matches('-')) {
                    return true;
                }
                j += 1;
            }
            i = j;
        }
    }
    false
}

/// A line without its comment: a `#` at the start or after a space, outside
/// quotes.
fn uncommented(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut after_space = true;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if q == '"' && c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && after_space => return &line[..i],
            None => {}
        }
        after_space = c.is_whitespace();
    }
    line
}

/// A YAML scalar without its quotes.
fn unquoted(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let mut out = String::new();
        let mut chars = v[1..v.len() - 1].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else {
                out.push(c);
            }
        }
        out
    } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        v[1..v.len() - 1].replace("''", "'")
    } else {
        v.to_string()
    }
}

/// A `key: value` line's key (unquoted, without a list item's `- `) and value.
fn key_value(line: &str) -> Option<(String, &str)> {
    let body = line.trim_start().trim_start_matches("- ").trim_start();
    let (key, value) = body.split_once(':')?;
    Some((key.trim().trim_matches(|c| c == '"' || c == '\'').to_string(), value.trim()))
}

/// The `mod.version` of a vr-mods file: in a flow map
/// (`mod: { name: .., version: "0.6 / 0.6.1", by: .. }`, over several lines
/// too) or a block map (`mod:` then a deeper `version: ..` line). `None` when
/// the file has none the launcher can read.
fn mod_version(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(uncommented).collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    for (i, line) in lines.iter().enumerate() {
        let Some((key, value)) = key_value(line) else { continue };
        if key != "mod" {
            continue;
        }
        if value.starts_with('{') {
            let mut map = value.to_string();
            let mut j = i;
            while !map.contains('}') && j + 1 < lines.len() {
                j += 1;
                map.push(' ');
                map.push_str(lines[j]);
            }
            let inner = map.trim_start_matches('{').split('}').next().unwrap_or("");
            // The map's entries, split on commas outside quotes.
            let mut entries = Vec::new();
            let (mut start, mut quote) = (0, None);
            for (k, c) in inner.char_indices() {
                match quote {
                    Some(q) if c == q => quote = None,
                    Some(_) => {}
                    None if c == '"' || c == '\'' => quote = Some(c),
                    None if c == ',' => {
                        entries.push(&inner[start..k]);
                        start = k + 1;
                    }
                    None => {}
                }
            }
            entries.push(&inner[start..]);
            if let Some(v) = entries.iter().filter_map(|e| key_value(e)).find(|(k, _)| k == "version").map(|(_, v)| unquoted(v)) {
                return Some(v);
            }
        } else if value.is_empty() {
            let at = indent(line);
            let mut child: Option<usize> = None;
            for l in &lines[i + 1..] {
                if l.trim().is_empty() {
                    continue;
                }
                if indent(l) <= at {
                    break;
                }
                // Only the map's own keys, not deeper ones.
                let depth = *child.get_or_insert(indent(l));
                if indent(l) != depth {
                    continue;
                }
                if let Some((k, v)) = key_value(l) {
                    if k == "version" && !v.is_empty() {
                        return Some(unquoted(v));
                    }
                }
            }
        }
    }
    None
}

/// A dotted number ("0.6.1" = [0, 6, 1]); `None` for anything else.
fn dotted(s: &str) -> Option<Vec<u64>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    s.split('.').map(|p| if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None }).collect()
}

/// Whether a file's `mod.version` covers the launcher's `version`: one of its
/// `/`-separated parts is a dotted number the same as or newer than it
/// (missing parts count as 0). A part that is not a dotted number never
/// covers, nor does anything when `version` itself is not one.
fn covers(mod_version: &str, version: &str) -> bool {
    let Some(want) = dotted(version) else { return false };
    mod_version.split('/').filter_map(dotted).any(|have| {
        let n = have.len().max(want.len());
        let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
        (0..n).map(|i| at(&have, i).cmp(&at(&want, i))).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal).is_ge()
    })
}

/// The `enabled:` value of the launcher's own file (`true` when it has none).
fn enabled_of(text: &str) -> bool {
    !text.lines().any(|l| l.trim_end() == "  enabled: false")
}

/// Whether the launcher's own file was written for `version` (its
/// `mod.version` is exactly that; a file with none readable counts as this
/// version's). Two versions can share one file name, as `0.6.1` and `0.6-1`
/// share `0-6-1` (P8), so a name alone does not say whose file it is.
fn for_version(text: &str, version: &str) -> bool {
    mod_version(text).is_none_or(|v| v == version)
}

/// Whether a file is one the launcher wrote.
pub fn is_ours(text: &str) -> bool {
    text.lines().next() == Some(CONVERSION_MARK)
}

/// What [`ensure_conversion`] found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversionOutcome {
    /// A file the emulator reads already lists the CRC and the launcher
    /// defers to it, or its own file for another version of the same CRC
    /// does (`ours`); nothing was written.
    Listed { path: PathBuf, ours: bool },
    /// The launcher wrote (or rewrote its own) file.
    Written(PathBuf),
}

/// Every `.yaml` file under `dir`, at any depth, never through a link.
fn yaml_files_deep(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 16 => stack.push((path, depth + 1)),
                Ok(t) if t.is_file() && path.extension().is_some_and(|x| x == "yaml") => out.push(path),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// The folders under `root` (and `root` itself) named for `serial` in any
/// case, as the emulator matches a vr-mods folder to a serial.
fn serial_folders(root: &Path, serial: &str) -> Vec<PathBuf> {
    let named = |p: &Path| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(serial));
    if named(root) {
        return vec![root.to_path_buf()];
    }
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) || depth >= 4 {
                continue;
            }
            if named(&e.path()) {
                out.push(e.path());
            } else {
                stack.push((e.path(), depth + 1));
            }
        }
    }
    out.sort();
    out
}

/// One vr-mods file the emulator reads for a serial.
#[derive(Debug, Clone)]
struct ReadFile {
    /// Where it is: a path on disk, or `<AppImage>/<path inside it>`.
    path: PathBuf,
    text: String,
    /// In the user tier (not shipped with the emulator).
    user: bool,
    /// In the user tier and written by the launcher.
    ours: bool,
}

/// The folder inside a PenguinScreen2 AppImage that holds its vr-mods.
pub const APPIMAGE_VRMODS: &str = "usr/bin/resources/vr-mods";

/// Every vr-mods file the emulator reads for `serial`: the user tier, then
/// each of `shipped` (a `vr-mods` folder, one of its serial folders, or the
/// AppImage the emulator runs from). An AppImage the launcher cannot read
/// refuses, since what it bundles is then not known.
fn files_read(emulator_data: &Path, shipped: &[PathBuf], serial: &str) -> Result<Vec<ReadFile>> {
    let mut out = Vec::new();
    let vrmods = emulator_data.join("vrmods");
    for dir in serial_folders(&vrmods, serial) {
        for path in yaml_files_deep(&dir) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push(ReadFile { ours: is_ours(&text), user: true, path, text });
            }
        }
    }
    for source in shipped {
        if source.is_file() {
            let want = |rel: &str| rel.ends_with(".yaml") && rel.split('/').rev().skip(1).any(|part| part.eq_ignore_ascii_case(serial));
            let Some(files) = crate::appimage::files_under(source, APPIMAGE_VRMODS, want) else {
                return Err(refused(format!(
                    "The launcher cannot read the vr-mods files {} bundles, so it writes no conversion file: one of them may \
                     already list this disc.",
                    source.display()
                )));
            };
            for (rel, bytes) in files {
                out.push(ReadFile { path: source.join(APPIMAGE_VRMODS).join(rel), text: String::from_utf8_lossy(&bytes).into_owned(), user: false, ours: false });
            }
        } else {
            for dir in serial_folders(source, serial) {
                for path in yaml_files_deep(&dir) {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        out.push(ReadFile { path, text, user: false, ours: false });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Make sure PenguinScreen2 has a conversion for this version's CRC.
/// `shipped` are the running emulator's own vr-mods, where the launcher can
/// read them: its `vr-mods` folder (or a serial folder in it) beside the
/// program, or the AppImage it runs from. The user tier is always looked in.
pub fn ensure_conversion(
    emulator_data: &Path,
    shipped: &[PathBuf],
    serial: &str,
    version: &str,
    crc: u32,
    pack_base: &str,
) -> Result<ConversionOutcome> {
    let user = user_tier_dir(emulator_data, serial);
    let name = conversion_file_name(version);
    let mine = user.join(&name);
    let listing: Vec<ReadFile> = if crate::mods::penguinscreen2::seeded("second-file") {
        Vec::new()
    } else {
        files_read(emulator_data, shipped, serial)?.into_iter().filter(|f| lists_crc(&f.text, crc)).collect()
    };
    // A user file the launcher did not write lists the CRC (two user files on
    // one CRC is an emulator error), or a shipped file whose `mod.version`
    // covers this version does: the launcher's own files for it go, so the
    // emulator reads that one.
    let defer_to = listing.iter().find(|f| f.user && !f.ours).or_else(|| {
        listing.iter().find(|f| !f.user && mod_version(&f.text).is_some_and(|v| covers(&v, version)))
    });
    if let Some(other) = defer_to {
        for own in listing.iter().filter(|f| f.ours) {
            std::fs::remove_file(&own.path).map_err(|e| io(&own.path, e))?;
        }
        return Ok(ConversionOutcome::Listed { path: other.path.clone(), ours: false });
    }
    // Its own files under the old name go; the player's switch in them stays.
    let mut enabled = true;
    for own in listing.iter().filter(|f| f.ours && !has_launcher_name(&f.path)) {
        enabled &= enabled_of(&own.text);
        std::fs::remove_file(&own.path).map_err(|e| io(&own.path, e))?;
    }
    if let Some(own) = listing.iter().find(|f| f.ours && has_launcher_name(&f.path)) {
        // P8: two versions can share one file name (`0.6.1` and `0.6-1` are
        // both `0-6-1`); the file of another version is kept as it is.
        if own.path == mine && for_version(&own.text, version) {
            let text = conversion_text_enabled(serial, version, crc, pack_base, enabled_of(&own.text));
            if own.text != text {
                write_atomic(&mine, &text)?;
                return Ok(ConversionOutcome::Written(mine));
            }
        }
        return Ok(ConversionOutcome::Listed { path: own.path.clone(), ours: true });
    }
    let text = conversion_text_enabled(serial, version, crc, pack_base, enabled);
    match std::fs::read_to_string(&mine) {
        Ok(existing) if !is_ours(&existing) => {
            return Err(refused(format!(
                "{} is not a file the launcher wrote, so it is left as it is and no conversion is written for version \
                 {version}.",
                mine.display()
            )))
        }
        // P8: the launcher's own file under this name is another version's
        // (one name for two versions): it is never overwritten.
        Ok(existing) if !for_version(&existing, version) => {
            return Err(refused(format!(
                "{} is the launcher's file for version {}, which has the same file name as version {version}, so it is \
                 left as it is and no conversion is written for version {version}.",
                mine.display(),
                mod_version(&existing).unwrap_or_default()
            )))
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(&mine, e)),
    }
    if std::fs::symlink_metadata(&mine).is_ok_and(|m| !m.is_file()) {
        return Err(refused(format!("{} is not a plain file, so it is left as it is.", mine.display())));
    }
    write_atomic(&mine, &text)?;
    Ok(ConversionOutcome::Written(mine))
}

/// Remove the launcher's own conversion file for a version, under its name
/// and under the old name. A file it did not write, or wrote for another
/// version with the same file name (P8), is never removed. `true` when one
/// was removed.
pub fn remove_conversion(emulator_data: &Path, serial: &str, version: &str) -> Result<bool> {
    let dir = user_tier_dir(emulator_data, serial);
    let mut removed = false;
    for path in [dir.join(conversion_file_name(version)), dir.join(old_conversion_file_name(version))] {
        if let Ok(t) = std::fs::read_to_string(&path) {
            if is_ours(&t) && for_version(&t, version) {
                std::fs::remove_file(&path).map_err(|e| io(&path, e))?;
                removed = true;
            }
        }
    }
    Ok(removed)
}

/// Remove every conversion file the launcher wrote that lists `crc`, in the
/// user tier's folders for `serial` (any case, any depth), whatever version
/// it was written for: for a PenguinScreen2 build older than 1.0, which
/// rejects the file ("invalid VR profile"). A file the launcher did not
/// write is never touched. The paths removed.
pub fn remove_own_for_crc(emulator_data: &Path, serial: &str, crc: u32) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for dir in serial_folders(&emulator_data.join("vrmods"), serial) {
        for path in yaml_files_deep(&dir) {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if is_ours(&text) && lists_crc(&text, crc) {
                std::fs::remove_file(&path).map_err(|e| io(&path, e))?;
                removed.push(path);
            }
        }
    }
    Ok(removed)
}

/// Remove every conversion file the launcher wrote for `serial` in a data
/// folder's user tier, whatever its version or CRC: when the player moves to
/// another PenguinScreen2 folder, the launcher's files leave the old one. A
/// file the launcher did not write is never touched. The paths removed.
pub fn remove_all_own(emulator_data: &Path, serial: &str) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for dir in serial_folders(&emulator_data.join("vrmods"), serial) {
        for path in yaml_files_deep(&dir) {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if is_ours(&text) {
                std::fs::remove_file(&path).map_err(|e| io(&path, e))?;
                removed.push(path);
            }
        }
    }
    Ok(removed)
}

fn write_atomic(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
    let tmp = path.with_extension("yaml.tmp");
    std::fs::write(&tmp, text).map_err(|e| io(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERIAL: &str = "SLUS-21770";
    const CRC: u32 = 0x3293_EB6A;

    /// The shipped 0.6 file, as newer PenguinScreen2 builds have it (its
    /// `mod.version` in a flow map, beside a top-level `version:` and `name:`).
    const SHIPPED_0_6: &str = "# CRC group: 0.6 and 0.6.1 share this disc CRC.\n\
        SLUS-21770:\n  kind: conversion\n  origin: PenguinVR   # ours\n  version: \"1\"\n  enabled: true\n\
        \x20 name: \"Madden 09 Deluxe 0.6 / 0.6.1\"   # the profile's own name\n\
        \x20 mod: { name: \"Madden 09 Deluxe\", version: \"0.6 / 0.6.1\", by: \"the Madden Deluxe team\" }\n\
        \x20 crcs: [0x3293EB6A]\n  tiers: [screen]\n  textures: { pack: madden09deluxe-0-6-1, classicNames: true }\n";

    /// A data folder and a shipped serial folder holding `files`.
    fn setup(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("PenguinScreen2");
        let shipped = dir.path().join("resources/vr-mods/public/SLUS-21770");
        std::fs::create_dir_all(&shipped).unwrap();
        for (name, text) in files {
            std::fs::write(shipped.join(name), text).unwrap();
        }
        (dir, data, shipped)
    }

    /// The file holds every field PenguinScreen2 requires of a conversion
    /// (`enabled`, `version` equal to the name's `--v1`, `mod.name`,
    /// `mod.version`, `mod.by`, non-empty `crcs`), names the pack by base,
    /// and says it is data about the team's conversion.
    #[test]
    fn the_conversion_file_carries_what_penguinscreen2_requires() {
        let t = conversion_text("SLUS-21770", "0.6.1", 0x3293_EB6A, "madden09deluxe-0-6-1");
        assert!(is_ours(&t));
        for needle in [
            "SLUS-21770:\n",
            "  kind: conversion\n",
            "  version: \"1\"\n",
            "  enabled: true\n",
            "    name: \"Madden 09 Deluxe\"\n",
            "    version: \"0.6.1\"\n",
            "    by: \"the Madden Deluxe team\"\n",
            "  crcs: [0x3293EB6A]\n",
            "  tiers: [screen]\n",
            "  textures: { pack: \"madden09deluxe-0-6-1\", classicNames: true }\n",
            "data ABOUT Madden 09 Deluxe",
        ] {
            assert!(t.contains(needle), "{needle:?} in\n{t}");
        }
        assert!(lists_crc(&t, 0x3293_EB6A));
        assert!(!lists_crc(&t, 0x0845_62FF));
        assert!(lists_crc("  crcs: [0x084562ff, 3293eb6a] # two\n", 0x3293_EB6A));
        assert!(!lists_crc("# crcs: [0x3293EB6A]\n", 0x3293_EB6A), "a comment lists nothing");
    }

    /// The launcher's file has its own stem, never a shipped file's
    /// (`madden09-deluxe-0-6--v1.yaml` is shipped for 0.6 and 0.6.1).
    #[test]
    fn the_launchers_file_has_its_own_name_stem() {
        assert_eq!(conversion_file_name("0.6.1"), "madden09-deluxe-launcher-0-6-1--v1.yaml");
        assert_eq!(conversion_file_name("0.6"), "madden09-deluxe-launcher-0-6--v1.yaml");
        let (_d, data, shipped) = setup(&[]);
        let out = ensure_conversion(&data, &[shipped], SERIAL, "0.6", CRC, "madden09deluxe-0-6").unwrap();
        let mine = user_tier_dir(&data, SERIAL).join("madden09-deluxe-launcher-0-6--v1.yaml");
        assert_eq!(out, ConversionOutcome::Written(mine.clone()));
        assert!(!user_tier_dir(&data, SERIAL).join("madden09-deluxe-0-6--v1.yaml").exists());
    }

    /// P8, against the `-launcher-` stem: `0.6.1` and `0.6-1` still share one
    /// file name. The second version never overwrites the first one's file
    /// (another CRC) nor takes it over (the same CRC), and removing one never
    /// removes the other's.
    #[test]
    fn p8_two_versions_with_one_file_name_never_take_each_others_file() {
        assert_eq!(conversion_file_name("0.6.1"), conversion_file_name("0.6-1"), "the names still collide");
        let other_crc = 0x0845_62FF;
        let (_d, data, shipped) = setup(&[]);
        let mine = user_tier_dir(&data, SERIAL).join("madden09-deluxe-launcher-0-6-1--v1.yaml");
        assert_eq!(
            ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap(),
            ConversionOutcome::Written(mine.clone())
        );
        let first = std::fs::read_to_string(&mine).unwrap();
        // Another CRC: refused, the first version's file untouched.
        let e = ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.6-1", other_crc, "madden09deluxe-0-6-1").unwrap_err();
        assert!(e.to_string().contains("version 0.6.1"), "{e}");
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), first, "0.6.1's file was overwritten");
        // The same CRC: one user file per CRC, and it stays 0.6.1's.
        let out = ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.6-1", CRC, "madden09deluxe-other").unwrap();
        assert_eq!(out, ConversionOutcome::Listed { path: mine.clone(), ours: true });
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), first, "0.6.1's file was taken over");
        // Removing 0.6-1 leaves 0.6.1's file; removing 0.6.1 takes it.
        assert!(!remove_conversion(&data, SERIAL, "0.6-1").unwrap());
        assert!(mine.exists(), "removing 0.6-1 removed 0.6.1's file");
        assert!(remove_conversion(&data, SERIAL, "0.6.1").unwrap());
        assert!(!mine.exists());
    }

    /// The launcher's own file under the old name (the shipped name for 0.6)
    /// is removed and the new one written, keeping the player's switch; a
    /// player's file at the old name is never removed.
    #[test]
    fn an_old_name_own_file_goes_and_the_new_one_is_written() {
        let (_d, data, shipped) = setup(&[]);
        let user = user_tier_dir(&data, SERIAL);
        std::fs::create_dir_all(&user).unwrap();
        let old = user.join("madden09-deluxe-0-6-1--v1.yaml");
        let off = conversion_text(SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").replace("  enabled: true\n", "  enabled: false\n");
        std::fs::write(&old, &off).unwrap();
        let out = ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        let mine = user.join("madden09-deluxe-launcher-0-6-1--v1.yaml");
        assert_eq!(out, ConversionOutcome::Written(mine.clone()));
        assert!(!old.exists(), "the old-name own file is still there");
        assert!(std::fs::read_to_string(&mine).unwrap().contains("  enabled: false\n"), "the player's switch was lost");
        // remove_conversion takes an old-name own file too, never a player's.
        std::fs::write(&old, &off).unwrap();
        assert!(remove_conversion(&data, SERIAL, "0.6.1").unwrap());
        assert!(!old.exists() && !mine.exists());
        let theirs = user.join("madden09-deluxe-0-6--v1.yaml");
        std::fs::write(&theirs, "SLUS-21770:\n  kind: conversion\n").unwrap();
        assert!(!remove_conversion(&data, SERIAL, "0.6").unwrap());
        assert!(theirs.exists());
    }

    /// A shipped file whose `mod.version` covers the launcher's version (flow
    /// map, block map, a flow map over several lines, a newer version): the
    /// launcher defers and its own file goes.
    #[test]
    fn a_shipped_file_covering_the_version_means_deferral() {
        let block = "SLUS-21770:\n  kind: conversion\n  version: \"1\"\n  mod:\n    name: \"Madden 09 Deluxe\"\n    version: '0.6.1'\n  crcs:\n    - 0x3293EB6A\n";
        let multi = "SLUS-21770:\n  mod: {\n    name: \"Madden 09 Deluxe\",\n    version: \"0.5 / 0.6\" ,\n  }\n  crcs: [0x3293EB6A]\n";
        let newer = "SLUS-21770:\n  mod: { name: Deluxe, version: 1.0, by: team }\n  crcs: [0x3293EB6A]\n";
        let cases = [(SHIPPED_0_6, "0.6.1"), (SHIPPED_0_6, "0.6"), (block, "0.6.1"), (block, "0.6"), (multi, "0.6.0"), (newer, "0.6.1")];
        for (text, version) in cases {
            let (_d, data, shipped) = setup(&[("madden09-deluxe-0-6--v1.yaml", text)]);
            // The launcher's own file from before the emulator shipped one.
            let first = ensure_conversion(&data, &[], SERIAL, version, CRC, "p").unwrap();
            assert!(matches!(first, ConversionOutcome::Written(_)), "{first:?}");
            let out = ensure_conversion(&data, &[shipped.clone()], SERIAL, version, CRC, "p").unwrap();
            assert_eq!(out, ConversionOutcome::Listed { path: shipped.join("madden09-deluxe-0-6--v1.yaml"), ours: false }, "{version} vs\n{text}");
            assert!(std::fs::read_dir(user_tier_dir(&data, SERIAL)).unwrap().next().is_none(), "{version}: the launcher's file stayed");
        }
    }

    /// A shipped file on the same CRC whose `mod.version` does not cover the
    /// launcher's version ("0.6 / 0.6.1" vs 0.7), or that the launcher cannot
    /// read (no `mod`, no `mod.version`, words, a commented-out value): the
    /// launcher writes its own file, and the shipped one is untouched.
    #[test]
    fn a_shipped_file_not_covering_the_version_means_the_launcher_writes() {
        let cases: [(&str, &str); 6] = [
            (SHIPPED_0_6, "0.7"),
            (SHIPPED_0_6, "0.6.2"),
            ("SLUS-21770:\n  kind: conversion\n  crcs: [0x3293EB6A]\n", "0.6.1"),
            ("SLUS-21770:\n  mod: { name: Deluxe, by: team }\n  crcs: [0x3293EB6A]\n", "0.6.1"),
            ("SLUS-21770:\n  mod: { name: Deluxe, version: \"beta / latest\" }\n  crcs: [0x3293EB6A]\n", "0.6.1"),
            ("SLUS-21770:\n  mod:\n    name: Deluxe\n    # version: \"0.9\"\n  crcs: [0x3293EB6A]\n", "0.6.1"),
        ];
        for (text, version) in cases {
            let (_d, data, shipped) = setup(&[("madden09-deluxe-0-6--v1.yaml", text)]);
            let out = ensure_conversion(&data, &[shipped.clone()], SERIAL, version, CRC, "p").unwrap();
            let mine = user_tier_dir(&data, SERIAL).join(conversion_file_name(version));
            assert_eq!(out, ConversionOutcome::Written(mine.clone()), "{version} vs\n{text}");
            assert!(mine.exists());
            assert_eq!(std::fs::read_to_string(shipped.join("madden09-deluxe-0-6--v1.yaml")).unwrap(), text);
            // The next launch keeps it.
            let again = ensure_conversion(&data, &[shipped.clone()], SERIAL, version, CRC, "p").unwrap();
            assert_eq!(again, ConversionOutcome::Listed { path: mine, ours: true });
        }
    }

    /// A user-tier file the launcher did not write lists the CRC: the
    /// launcher defers, even beside a shipped file that does not cover it,
    /// removes its own file, and never touches that one.
    #[test]
    fn a_players_file_on_the_crc_means_deferral_untouched() {
        let (_d, data, shipped) = setup(&[("madden09-deluxe-0-6--v1.yaml", SHIPPED_0_6)]);
        let first = ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.7", CRC, "p").unwrap();
        assert!(matches!(first, ConversionOutcome::Written(_)), "{first:?}");
        let theirs = user_tier_dir(&data, SERIAL).join("my-deluxe--v1.yaml");
        let text = "SLUS-21770:\n  kind: conversion\n  mod: { name: Mine, version: \"0.1\" }\n  crcs: [0x3293EB6A]\n";
        std::fs::write(&theirs, text).unwrap();
        let out = ensure_conversion(&data, &[shipped.clone()], SERIAL, "0.7", CRC, "p").unwrap();
        assert_eq!(out, ConversionOutcome::Listed { path: theirs.clone(), ours: false });
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), text);
        assert!(!user_tier_dir(&data, SERIAL).join(conversion_file_name("0.7")).exists());
    }

    /// Written once into the user tier; another version of the same CRC gets
    /// no second file; a file the launcher did not write is never overwritten
    /// or removed.
    #[test]
    fn one_conversion_per_crc_and_never_over_a_file_not_ours() {
        let (_d, data, shipped) = setup(&[]);
        let first = ensure_conversion(&data, &[shipped.clone()], "SLUS-21770", "0.6.1", 0x3293_EB6A, "madden09deluxe-0-6-1").unwrap();
        let mine = user_tier_dir(&data, "SLUS-21770").join("madden09-deluxe-launcher-0-6-1--v1.yaml");
        assert_eq!(first, ConversionOutcome::Written(mine.clone()));
        // 0.6 has the same executable: no second file for its CRC.
        let same_crc = ensure_conversion(&data, &[shipped.clone()], "SLUS-21770", "0.6", 0x3293_EB6A, "madden09deluxe-0-6").unwrap();
        assert_eq!(same_crc, ConversionOutcome::Listed { path: mine.clone(), ours: true });
        assert!(!user_tier_dir(&data, "SLUS-21770").join("madden09-deluxe-launcher-0-6--v1.yaml").exists());
        // The emulator ships one covering this version for another CRC: nothing is written for it.
        let ships = "SLUS-21770:\n  mod: { name: \"Madden 09 Deluxe\", version: \"0.4 / 0.5 / 0.5.1\", by: \"the Madden Deluxe team\" }\n  crcs: [0x084562FF]\n";
        std::fs::write(shipped.join("madden09-deluxe-0-5--v1.yaml"), ships).unwrap();
        let listed = ensure_conversion(&data, &[shipped.clone()], "SLUS-21770", "0.5.1", 0x0845_62FF, "madden09deluxe-0-5-1").unwrap();
        assert_eq!(listed, ConversionOutcome::Listed { path: shipped.join("madden09-deluxe-0-5--v1.yaml"), ours: false });
        // The pack base changed: the launcher's own file is rewritten.
        let again = ensure_conversion(&data, &[], "SLUS-21770", "0.6.1", 0x3293_EB6A, "madden09deluxe-shared").unwrap();
        assert_eq!(again, ConversionOutcome::Written(mine.clone()));
        assert!(std::fs::read_to_string(&mine).unwrap().contains("pack: \"madden09deluxe-shared\""));
        // The player's own file at the name: refused, never overwritten or removed.
        let theirs = user_tier_dir(&data, "SLUS-21770").join("madden09-deluxe-launcher-0-4--v1.yaml");
        std::fs::write(&theirs, "SLUS-21770:\n  kind: conversion\n").unwrap();
        assert!(ensure_conversion(&data, &[], "SLUS-21770", "0.4", 0x1111_2222, "madden09deluxe-0-4").is_err());
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "SLUS-21770:\n  kind: conversion\n");
        assert!(!remove_conversion(&data, "SLUS-21770", "0.4").unwrap());
        assert!(theirs.exists());
        assert!(remove_conversion(&data, "SLUS-21770", "0.6.1").unwrap());
        assert!(!mine.exists());
    }
}
