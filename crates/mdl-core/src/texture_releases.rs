//! Texture releases and the kept Deluxe versions: carrying one pack forward to
//! another version, a version's minimum texture release, and the texture update
//! offer.
//!
//! - **Carry forward (D1, D5).** Each Deluxe version's pack is named for it
//!   (`madden09deluxe-0-7`), because PenguinScreen2's shipped conversion for that
//!   version asks for that name. On a move to another version the one installed
//!   pack is renamed to the new version's name, its folder
//!   `replacements/<base>--v<release>/` and its side folder `<base>/` together;
//!   the texture downloader's Sync then brings it to the new version's release,
//!   downloading only the files that differ. The version it came from is left
//!   without a pack.
//! - **Minimum (D2).** The team's update chain may name, per version, the oldest
//!   texture commit it works with (`minTextures`). Whether the installed commit
//!   is that one or newer is asked of GitHub's compare API.
//! - **Update offer (D3, D4).** A pack on the repository's `main` has an update
//!   when `main` moved on and changed a file under [`PACK_PATH`] (README edits do
//!   not count).
//!
//! The installed commit and release come from the downloader's install record
//! (`kept_versions::installed_release`), which its Sync rewrites.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::mods::penguinscreen2 as pack;
use crate::net::Http;
use crate::{Error, Result};

/// The texture repository.
pub const TEXTURE_REPOSITORY: &str = "maddendeluxe/madden09deluxe";
/// The pack's own files in the texture repository; a change elsewhere is not a
/// texture update.
pub const PACK_PATH: &str = "textures/SLUS-21770/";
/// The branch the newest Deluxe version takes its textures from.
pub const PLAYERS_BRANCH: &str = "main";
const API: &str = "https://api.github.com";
/// GitHub's compare API lists at most this many changed files.
const COMPARE_FILE_LIMIT: usize = 300;

fn refused(message: String) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message))
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

/// A commit id as the launcher sends it to GitHub: 7 to 40 hex digits.
pub fn is_commit(text: &str) -> bool {
    (7..=40).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------- carry forward

/// The Deluxe packs installed in a serial's texture folder: each base that has
/// exactly one pack folder `replacements/<base>--v...` (not a link) and the
/// downloader's install record in its side folder. Sorted.
pub fn installed_packs(serial_dir: &Path) -> Vec<String> {
    let replacements = serial_dir.join("replacements");
    let Ok(entries) = std::fs::read_dir(&replacements) else { return Vec::new() };
    let mut bases: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|name| pack::is_pack_folder_name(name))
        .filter_map(|name| name.split_once("--v").map(|(b, _)| b.to_string()))
        .filter(|base| pack::is_deluxe_base(base))
        .collect();
    bases.sort();
    bases.dedup();
    bases.retain(|base| {
        pack::has_install_record(serial_dir, base) && matches!(pack::find_pack_folder(&replacements, base), Ok(Some(_)))
    });
    bases
}

/// The pack to carry to `target` (a Deluxe version's pack base) when `target`
/// has none: the one other Deluxe pack installed. `None` when `target` already
/// has a pack folder or a side folder, when no other pack is installed, or when
/// several are (which one to move is the player's to say).
pub fn carry_source(serial_dir: &Path, target: &str) -> Option<String> {
    if !pack::is_deluxe_base(target) {
        return None;
    }
    let replacements = serial_dir.join("replacements");
    if !matches!(pack::find_pack_folder(&replacements, target), Ok(None))
        || std::fs::symlink_metadata(serial_dir.join(target)).is_ok()
    {
        return None;
    }
    let others: Vec<String> = installed_packs(serial_dir).into_iter().filter(|b| b != target).collect();
    match others.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// Carry the pack `from` to the name `to`: rename its folder
/// `replacements/<from>--v<release>` to `replacements/<to>--v<release>` and its
/// side folder `<from>/` to `<to>/`. Nothing is copied or downloaded; the
/// downloader's Sync, started next with `to` and the new version's release, brings
/// the files to that release and renames the folder for it.
///
/// Refused, with nothing changed, when either name is not a Deluxe pack name or
/// they are the same, when `from` has no pack folder (or several, or a link) or
/// no install record, when `to` already has a pack folder or side folder, or
/// while the downloader (or anyone) holds `from`'s lock. Whether PenguinScreen2
/// is running is the caller's to check first. Returns the new pack folder.
pub fn carry_pack(serial_dir: &Path, from: &str, to: &str) -> Result<PathBuf> {
    if !pack::is_deluxe_base(from) || !pack::is_deluxe_base(to) || from == to {
        return Err(refused(format!("{from:?} cannot be carried to {to:?}: both must be different Deluxe texture pack names.")));
    }
    let replacements = serial_dir.join("replacements");
    let Some(folder) = pack::find_pack_folder(&replacements, from)? else {
        return Err(refused(format!("There is no texture pack {from} in {} to carry.", replacements.display())));
    };
    if !pack::has_install_record(serial_dir, from) {
        return Err(refused(format!(
            "{} has no texture downloader record, so the launcher does not move it.",
            serial_dir.join(from).display()
        )));
    }
    if pack::find_pack_folder(&replacements, to)?.is_some() || std::fs::symlink_metadata(serial_dir.join(to)).is_ok() {
        return Err(refused(format!("A texture pack {to} is already in {}; nothing was moved.", serial_dir.display())));
    }
    if !pack::seeded("carry-ignore-lock") {
        if let Some(holder) = pack::live_lock_holder(&folder) {
            return Err(refused(format!(
                "{holder} is changing the texture pack {from}, so the launcher moves nothing now. Try again when it has finished."
            )));
        }
    }
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let release = name.split_once("--v").map(|(_, r)| r).unwrap_or_default();
    let new_folder = replacements.join(format!("{to}--v{release}"));
    std::fs::rename(&folder, &new_folder).map_err(|e| io(&folder, e))?;
    let side = serial_dir.join(from);
    if let Err(e) = std::fs::rename(&side, serial_dir.join(to)) {
        // Put the pack folder back, so a pack is never left without its side folder.
        let _ = std::fs::rename(&new_folder, &folder);
        return Err(io(&side, e));
    }
    Ok(new_folder)
}

// ---------------------------------------------------------------- GitHub

/// Two commits compared by GitHub (`compare/<base>...<head>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compare {
    /// `identical`, `ahead` (head is newer), `behind` or `diverged`.
    pub status: String,
    pub ahead_by: u64,
    /// The files that changed, as GitHub lists them (at most 300).
    pub files: Vec<String>,
    /// False when GitHub may have left changed files out of [`Compare::files`].
    pub files_in_full: bool,
}

#[derive(Deserialize)]
struct CompareAnswer {
    status: String,
    #[serde(default)]
    ahead_by: u64,
    #[serde(default)]
    files: Vec<CompareFile>,
}

#[derive(Deserialize)]
struct CompareFile {
    filename: String,
}

#[derive(Deserialize)]
struct CommitAnswer {
    sha: String,
}

/// What a refused GitHub answer means for the player.
fn github_refusal(status: u16, body: &str) -> Error {
    if (status == 403 || status == 429) && body.to_ascii_lowercase().contains("rate limit") {
        return refused(
            "GitHub's limit of 60 requests an hour without a token was reached, so the texture release could not be checked. It is checked again later."
                .into(),
        );
    }
    refused(format!("GitHub answered {status} when the texture release was checked."))
}

fn get_json<T: for<'de> Deserialize<'de>>(http: &dyn Http, url: &str) -> Result<T> {
    let answer = http.get_text(url)?;
    if !answer.is_success() {
        return Err(github_refusal(answer.status, &answer.body));
    }
    serde_json::from_str(&answer.body).map_err(|e| refused(format!("GitHub's answer for {url} could not be read: {e}")))
}

/// GitHub's comparison of two commits (or a commit and a branch) in the texture
/// repository.
pub fn compare(http: &dyn Http, base: &str, head: &str) -> Result<Compare> {
    for id in [base, head] {
        if !is_commit(id) && id != PLAYERS_BRANCH {
            return Err(refused(format!("{id:?} is not a texture commit the launcher asks GitHub about.")));
        }
    }
    let answer: CompareAnswer = get_json(http, &format!("{API}/repos/{TEXTURE_REPOSITORY}/compare/{base}...{head}"))?;
    let files: Vec<String> = answer.files.into_iter().map(|f| f.filename).collect();
    let files_in_full = files.len() < COMPARE_FILE_LIMIT;
    Ok(Compare { status: answer.status, ahead_by: answer.ahead_by, files, files_in_full })
}

/// The newest commit on a branch of the texture repository.
pub fn newest_commit(http: &dyn Http, branch: &str) -> Result<String> {
    if branch != PLAYERS_BRANCH {
        return Err(refused(format!("{branch:?} is not the players' texture branch.")));
    }
    let answer: CommitAnswer = get_json(http, &format!("{API}/repos/{TEXTURE_REPOSITORY}/commits/{branch}"))?;
    if !is_commit(&answer.sha) {
        return Err(refused(format!("GitHub named {:?} as the newest texture commit.", answer.sha)));
    }
    Ok(answer.sha.to_ascii_lowercase())
}

// ---------------------------------------------------------------- minimum and updates

/// Whether installed textures meet a version's minimum (D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The installed commit is the minimum or newer.
    NewEnough,
    /// Older than the minimum (or not on its line): the textures must be updated first.
    Below,
}

/// Whether the installed commit is `minimum` or newer, asked of GitHub (one
/// request; none when they are the same commit).
pub fn standing(http: &dyn Http, minimum: &str, installed: &str) -> Result<Standing> {
    let (m, i) = (minimum.to_ascii_lowercase(), installed.to_ascii_lowercase());
    if i.starts_with(&m) || m.starts_with(&i) {
        return Ok(Standing::NewEnough);
    }
    let c = compare(http, &m, &i)?;
    let new_enough = matches!(c.status.as_str(), "ahead" | "identical") || pack::seeded("tex-min-any");
    Ok(if new_enough { Standing::NewEnough } else { Standing::Below })
}

/// What [`check_update`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// The installed commit is the branch's newest (or newer).
    UpToDate,
    /// The branch moved on but changed nothing under [`PACK_PATH`].
    NoTextureChange { newest: String },
    /// Texture files changed: `files` of them as GitHub listed them; when
    /// `listed_in_full` is false GitHub cut a long list short, so there are more.
    Available { newest: String, files: usize, listed_in_full: bool },
}

/// The Play page's sentence for a texture update, `None` when there is none. A
/// count only when GitHub listed every changed file (it lists at most 300).
pub fn update_sentence(check: &UpdateCheck) -> Option<String> {
    let UpdateCheck::Available { files, listed_in_full, .. } = check else { return None };
    let changed = match (*listed_in_full, *files) {
        (false, _) => "many texture files changed".to_string(),
        (true, 1) => "1 texture file changed".to_string(),
        (true, n) => format!("{n} texture files changed"),
    };
    Some(format!(
        "A texture update is available ({changed}). Update textures opens the texture downloader, which downloads only the files that changed."
    ))
}

/// Whether a pack installed from `branch` at `installed` has a texture update
/// (D3, D4): two requests, the branch's newest commit and the comparison.
pub fn check_update(http: &dyn Http, installed: &str, branch: &str) -> Result<UpdateCheck> {
    if !is_commit(installed) {
        return Err(refused(format!("{installed:?} is not a texture commit.")));
    }
    let installed = installed.to_ascii_lowercase();
    let newest = newest_commit(http, branch)?;
    if newest.starts_with(&installed) || installed.starts_with(&newest) {
        return Ok(UpdateCheck::UpToDate);
    }
    let c = compare(http, &installed, &newest)?;
    if matches!(c.status.as_str(), "identical" | "behind") {
        return Ok(UpdateCheck::UpToDate);
    }
    let files = c.files.iter().filter(|f| f.starts_with(PACK_PATH) || pack::seeded("tex-any-file")).count();
    Ok(if files > 0 || !c.files_in_full {
        UpdateCheck::Available { newest, files, listed_in_full: c.files_in_full }
    } else {
        UpdateCheck::NoTextureChange { newest }
    })
}

#[cfg(test)]
#[path = "texture_releases_tests.rs"]
mod tests;
