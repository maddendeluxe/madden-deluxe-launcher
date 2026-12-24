//! The Madden Deluxe texture downloader, fetched from its own releases.
//!
//! The downloader is a separate application under its own licence, so the
//! launcher ships none of it and links none of it. What the launcher does is
//! what a player would do by hand, checked at every step:
//!
//! 1. read the newest release of the downloader's own repository on GitHub,
//!    over HTTPS, and pick this game's asset by its exact name;
//! 2. download it and refuse it unless its size and sha256 equal the asset
//!    digest GitHub itself reports for that asset (a release asset without a
//!    digest is refused: an unverified program is never run);
//! 3. take the AppImage out of the archive into a folder of its own, named by
//!    the release tag, and record its sha256;
//! 4. only then retire the version it replaces. Until the new one is in place
//!    the old one stays, so a failed or interrupted update never leaves the
//!    player with nothing;
//! 5. check the recorded sha256 again before every start.
//!
//! An update is checked on every press of the button; with no network, the
//! installed version (verified) is used and the player is told the check
//! could not be made.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::net::Http;
use crate::{Error, Result};

/// The downloader's own repository on GitHub.
pub const REPOSITORY: &str = "maddendeluxe/maddendeluxe-textures-downloader-v2";

/// Its newest release, as GitHub's API describes it.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/maddendeluxe/maddendeluxe-textures-downloader-v2/releases/latest";

/// Where every asset of the repository is downloaded from. An asset address
/// anywhere else is refused, whatever the release text says.
pub const DOWNLOAD_PREFIX: &str =
    "https://github.com/maddendeluxe/maddendeluxe-textures-downloader-v2/releases/download/";

/// The record of the installed version, in the downloader's folder.
pub const RECORD_FILE: &str = "installed.json";

/// Set to another address serving the same release JSON (a local test
/// origin, a mirror) to read the newest release there instead of GitHub.
/// Its assets must then come from the same scheme, host and port, and plain
/// `http` only from the loopback host (the rule PenguinScreen2 releases use).
pub const SOURCE_ENV: &str = "MDL_TEXTURE_DOWNLOADER_SOURCE";

/// The Linux release asset for Madden 09: `appimage/<name>.AppImage` inside.
pub const LINUX_ASSET: &str = "linux-madden09.texturedownloader.zip";

/// The Windows release asset for Madden 09, in either of two layouts
/// (`extract_windows`): the downloader fork's `tools/windows-build/build.sh`
/// packs one `windows/` folder holding the program (`<name>.exe`),
/// `WebView2Loader.dll` and `resources/` (its icon and the MinGit it runs);
/// the team's GitHub Actions artifact has the program and `resources/` at the
/// top. The team's releases do not carry it yet (v2.0.6 has Linux
/// assets only; v2.0.1's Windows zips are an older layout and an older
/// program); until one does, the button opens [`DOWNLOADS_PAGE`] instead.
pub const WINDOWS_ASSET: &str = "windows-madden09.texturedownloader.zip";

/// The release asset for a game on this system, by its exact name: Linux
/// takes [`LINUX_ASSET`] (an AppImage, a deb and an rpm inside), Windows
/// [`WINDOWS_ASSET`], so Windows works as Linux does.
pub fn asset_name(profile: &crate::game_profile::GameProfile) -> Option<&'static str> {
    asset_name_on(profile, cfg!(target_os = "linux"), cfg!(windows))
}

fn asset_name_on(profile: &crate::game_profile::GameProfile, linux: bool, windows: bool) -> Option<&'static str> {
    match profile.id {
        "madden09" if linux => Some(LINUX_ASSET),
        "madden09" if windows => Some(WINDOWS_ASSET),
        _ => None,
    }
}

/// The downloader's download links, as its own README lists them per game
/// and system (its "Download Links" heading, maddendeluxe README at 5af7c1a,
/// 2026-09-20). Its newest release (v2.0.6) has no Windows asset; the
/// Windows builds that README links are v2.0.1's.
pub const DOWNLOADS_PAGE: &str = "https://github.com/maddendeluxe/maddendeluxe-textures-downloader-v2#download-links";

/// Where the button sends the player when it cannot fetch a downloader on
/// Windows: only after fetching [`WINDOWS_ASSET`] failed and none is
/// installed, which today is always, since no release carries it yet.
/// `None` on Linux, where a failure is said as it is.
pub fn downloads_page(profile: &crate::game_profile::GameProfile) -> Option<&'static str> {
    downloads_page_on(profile, cfg!(windows))
}

fn downloads_page_on(profile: &crate::game_profile::GameProfile, windows: bool) -> Option<&'static str> {
    (windows && profile.id == "madden09").then_some(DOWNLOADS_PAGE)
}

/// Said when the button has opened [`DOWNLOADS_PAGE`]; `why` is the reason
/// the downloader could not be fetched.
pub fn downloads_page_sentence(profile: &crate::game_profile::GameProfile, why: &str) -> String {
    format!(
        "{why} The texture downloader's download page is open in your browser instead: download the {} texture \
         downloader for Windows there, start it, and choose the game and folder in it.",
        profile.title
    )
}

/// Said when there is no downloader build for this game on this system.
pub fn no_asset_sentence(profile: &crate::game_profile::GameProfile) -> String {
    format!(
        "The texture downloader has no release for {} on this system yet. Its releases are at \
         https://github.com/{REPOSITORY}/releases.",
        profile.title
    )
}

/// One release asset, as GitHub describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub asset: String,
    pub size: u64,
    /// Lower case hex, from GitHub's `digest` field (`sha256:<hex>`).
    pub sha256: String,
    pub url: String,
}

/// The installed version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub tag: String,
    /// The AppImage the player starts.
    pub program: PathBuf,
    /// The sha256 of the downloaded archive (equal to GitHub's digest).
    pub archive_sha256: String,
    /// The sha256 of the AppImage taken out of it, checked before every start.
    pub program_sha256: String,
    /// Windows: the sha256 of the whole program folder ([`tree_sha256`]: the
    /// exe, its DLL and its MinGit), checked before every start with the
    /// program's own. `None` for an AppImage, which is one file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_sha256: Option<String>,
}

fn refused(message: impl Into<String>) -> Error {
    // A sentence for the player that names a path or a version, so not a
    // constant: carried the way the texture composer carries its own.
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into()))
}

/// Whether a release tag can name a folder of its own inside the
/// downloader's root: ASCII letters, digits, `.`, `_` and `-` only, at most
/// 100 of them, and not starting with `.` (which also rules out `.` and
/// `..`). Any other tag is refused before a folder is named by it.
pub fn usable_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 100
        && !tag.starts_with('.')
        && tag.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Whether `url` is one of this repository's own release downloads, read as
/// a URL: `https`, host `github.com` with no port and no user, no query or
/// fragment, and a path that, after the URL's own dot segments are resolved
/// (`%2e%2e` counts as `..`), is the download prefix followed by exactly a
/// tag folder and `asset`. Returns the address to download, as parsed.
fn own_release_url(url: &str, asset: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let prefix = url::Url::parse(DOWNLOAD_PREFIX).expect("the download prefix is a URL");
    if u.scheme() != "https"
        || u.host_str() != prefix.host_str()
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return None;
    }
    let rest = u.path().strip_prefix(prefix.path())?;
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [tag, name] if usable_tag(tag) && *name == asset => Some(u.as_str().to_string()),
        _ => None,
    }
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Read GitHub's description of a release and pick `asset` from it.
///
/// Refuses a release with no tag, no such asset, an asset with no sha256
/// digest, a size that is not a number, or an address outside the
/// repository's own downloads.
pub fn parse_release(body: &str, asset: &str) -> Result<Release> {
    parse_release_from(body, asset, None)
}

/// The configured release source ([`SOURCE_ENV`]), when set and not empty.
pub fn source() -> Option<String> {
    std::env::var(SOURCE_ENV).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// [`parse_release`] for a release read from `source` (`None`: GitHub).
pub fn parse_release_from(body: &str, asset: &str, source: Option<&str>) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| refused(format!("GitHub's description of the texture downloader's release could not be read: {e}")))?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .filter(|t| usable_tag(t))
        .ok_or_else(|| refused("The texture downloader's newest release has no usable tag."))?
        .to_string();
    let assets = v.get("assets").and_then(|a| a.as_array()).cloned().unwrap_or_default();
    let found = assets
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset))
        .ok_or_else(|| refused(format!("The texture downloader's release {tag} has no {asset}.")))?;
    let digest = found.get("digest").and_then(|d| d.as_str()).unwrap_or("");
    let sha256 = digest
        .strip_prefix("sha256:")
        .filter(|h| is_sha256_hex(h))
        .ok_or_else(|| {
            refused(format!(
                "GitHub gives no sha256 digest for {asset} in release {tag}, so the download could not be checked. \
                 Nothing was downloaded."
            ))
        })?
        .to_ascii_lowercase();
    let size = found
        .get("size")
        .and_then(|s| s.as_u64())
        .ok_or_else(|| refused(format!("GitHub gives no size for {asset} in release {tag}.")))?;
    let given = found.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or("");
    let allowed = match source {
        None => own_release_url(given, asset),
        Some(src) => same_origin_url(src, given, asset),
    };
    let Some(url) = allowed else {
        return Err(refused(format!(
            "The address of {asset} is not in the texture downloader's own releases ({given:?}). Nothing was downloaded."
        )));
    };
    Ok(Release { tag, asset: asset.to_string(), size, sha256, url })
}

/// Whether `url` may be downloaded for `asset` of a release read from
/// `source` (not GitHub): the same scheme, host and port as the source, a
/// path ending in `/<asset>` with no dot segments, no user, query or
/// fragment, and plain `http` only on the loopback host.
fn same_origin_url(source: &str, url: &str, asset: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let s = url::Url::parse(source).ok()?;
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
        return None;
    }
    let loopback = matches!(u.host_str(), Some("127.0.0.1") | Some("localhost") | Some("[::1]"));
    let scheme_ok = u.scheme() == "https" || (u.scheme() == "http" && loopback);
    let same = u.scheme() == s.scheme() && u.host_str() == s.host_str() && u.port_or_known_default() == s.port_or_known_default();
    let last = u.path_segments().and_then(|mut p| p.next_back()).unwrap_or("");
    (scheme_ok && same && last == asset && !u.path().split('/').any(|p| p == ".." || p == "."))
        .then(|| u.as_str().to_string())
}

/// Ask GitHub (or [`SOURCE_ENV`]) for the newest release.
pub fn latest(http: &dyn Http, asset: &str) -> Result<Release> {
    let source = source();
    let reply = http.get_text(source.as_deref().unwrap_or(LATEST_RELEASE_URL))?;
    if !reply.is_success() {
        return Err(refused(format!(
            "GitHub answered {} when asked for the texture downloader's newest release.",
            reply.status
        )));
    }
    parse_release_from(&reply.body, asset, source.as_deref())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io { path: path.to_path_buf(), source }
}

/// The sha256 of a file, lower case.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(io(path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(io(path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// The installed version, if the record names one.
pub fn installed(root: &Path) -> Option<Installed> {
    let text = std::fs::read_to_string(root.join(RECORD_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Check the installed AppImage is still the file that was verified.
pub fn verify(installed: &Installed) -> Result<()> {
    let now = sha256_file(&installed.program)?;
    let tree_ok = match (&installed.tree_sha256, installed.program.parent()) {
        (Some(want), Some(folder)) => tree_sha256(folder)? == *want,
        (Some(_), None) => false,
        (None, _) => true,
    };
    if now != installed.program_sha256 || !tree_ok {
        return Err(refused(format!(
            "The texture downloader at {} is not the file the launcher checked (its sha256 changed). It was not \
             started. Press the button again to download it afresh.",
            installed.program.display()
        )));
    }
    Ok(())
}

/// The sha256 of a program folder: of the lines `<path>\t<sha256 of the
/// file>\n`, one per file under `folder` (paths relative, `/`-separated,
/// sorted). Any added, removed, renamed or changed file changes it. A link
/// in the folder is refused.
pub fn tree_sha256(folder: &Path) -> Result<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
        for entry in std::fs::read_dir(dir).map_err(io(dir))? {
            let entry = entry.map_err(io(dir))?;
            let path = entry.path();
            let kind = std::fs::symlink_metadata(&path).map_err(io(&path))?.file_type();
            if kind.is_symlink() {
                return Err(refused(format!("The texture downloader's folder holds a link ({}).", path.display())));
            }
            if kind.is_dir() {
                walk(base, &path, out)?;
            } else {
                let rel = path.strip_prefix(base).unwrap_or(&path);
                let name = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                out.push((name, path));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(folder, folder, &mut files)?;
    files.sort();
    let mut h = Sha256::new();
    for (name, path) in &files {
        h.update(format!("{name}\t{}\n", sha256_file(path)?).as_bytes());
    }
    Ok(hex::encode(h.finalize()))
}

fn write_record(root: &Path, installed: &Installed) -> Result<()> {
    let tmp = root.join(format!("{RECORD_FILE}.tmp"));
    let text = serde_json::to_string_pretty(installed)
        .map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?;
    let mut f = std::fs::File::create(&tmp).map_err(io(&tmp))?;
    f.write_all(text.as_bytes()).map_err(io(&tmp))?;
    f.sync_all().map_err(io(&tmp))?;
    let to = root.join(RECORD_FILE);
    std::fs::rename(&tmp, &to).map_err(io(&to))
}

/// Take the one AppImage out of a release archive into `folder`.
///
/// The archive holds `appimage/<name>.AppImage` (beside a deb, an rpm and a
/// script, which are left in it). Exactly one AppImage entry is accepted, by
/// a plain file name: no folder parts, no `..`.
fn extract_appimage(archive: &Path, folder: &Path) -> Result<PathBuf> {
    let file = std::fs::File::open(archive).map_err(io(archive))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| refused(format!("The downloaded texture downloader archive could not be opened: {e}")))?;
    let mut found: Option<usize> = None;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| refused(format!("The archive could not be read: {e}")))?;
        let name = entry.name().to_string();
        if name.to_ascii_lowercase().ends_with(".appimage") && !entry.is_dir() {
            if found.is_some() {
                return Err(refused("The texture downloader archive holds more than one AppImage."));
            }
            found = Some(i);
        }
    }
    let index = found.ok_or_else(|| refused("The texture downloader archive holds no AppImage."))?;
    let mut entry = zip.by_index(index).map_err(|e| refused(format!("The archive could not be read: {e}")))?;
    let name = entry.name().to_string();
    let base = name.rsplit('/').next().unwrap_or("");
    let parent = &name[..name.len() - base.len()];
    if base.is_empty() || name.contains("..") || name.starts_with('/') || name.contains('\\') || (parent != "appimage/" && !parent.is_empty()) {
        return Err(refused(format!("The AppImage in the archive has an unexpected name ({name:?}). It was not taken out.")));
    }
    let out = folder.join(base);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&out).map_err(io(&out))?;
    std::io::copy(&mut entry, &mut f).map_err(io(&out))?;
    f.sync_all().map_err(io(&out))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).map_err(io(&out))?;
    }
    Ok(out)
}

/// Download, check and install `release` into `root`, then retire the
/// version it replaces.
///
/// The installed version with the same tag, still matching its record, is
/// reused and nothing is downloaded. Until the new version is in place and
/// recorded, the verified old one is never removed: a failure at any step
/// puts back what was there.
/// The most a Windows downloader folder may unpack to.
const WINDOWS_UNPACKED_MAX: u64 = 1 << 30;

/// Take the Windows program folder out of a release archive into `folder`:
/// every file under `windows/` (that prefix removed), and exactly one `.exe`
/// directly in it, which is the program. Entry names are plain relative
/// paths (no `..`, no drive or root, no backslash); links and anything
/// outside `windows/` are refused; at most [`WINDOWS_UNPACKED_MAX`] bytes.
fn extract_windows(archive: &Path, folder: &Path) -> Result<PathBuf> {
    let file = std::fs::File::open(archive).map_err(io(archive))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| refused(format!("The downloaded texture downloader archive could not be opened: {e}")))?;
    let mut program: Option<PathBuf> = None;
    let mut total = 0u64;
    // Two layouts. The fork's build script packs everything under one
    // `windows/` folder. The team's GitHub Actions artifact (its "Windows
    // Portable" upload: `*.exe` and `resources/` of the build folder) has the
    // program at the top. An archive with any `windows/` entry is the first
    // kind and may hold nothing outside it; one with none is the second.
    let foldered = zip.file_names().any(|n| n.starts_with("windows/"));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| refused(format!("The archive could not be read: {e}")))?;
        let name = entry.name().to_string();
        let rel = if foldered {
            let Some(rel) = name.strip_prefix("windows/") else {
                return Err(refused(format!("The texture downloader archive holds {name:?} outside windows/. Nothing was taken out.")));
            };
            rel
        } else {
            name.as_str()
        };
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        if name.contains('\\') || name.contains(':') || parts.iter().any(|p| *p == ".." || *p == ".") || entry.is_symlink() {
            return Err(refused(format!("The texture downloader archive holds an unsafe entry ({name:?}). Nothing was taken out.")));
        }
        if parts.is_empty() {
            continue;
        }
        let out = parts.iter().fold(folder.to_path_buf(), |p, part| p.join(part));
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(io(&out))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&out).map_err(io(&out))?;
        let n = std::io::copy(&mut (&mut entry).take(WINDOWS_UNPACKED_MAX - total + 1), &mut f).map_err(io(&out))?;
        total += n;
        if total > WINDOWS_UNPACKED_MAX {
            return Err(refused("The texture downloader archive unpacks to more than 1 GB. Nothing was taken out."));
        }
        f.sync_all().map_err(io(&out))?;
        if parts.len() == 1 && parts[0].to_ascii_lowercase().ends_with(".exe") {
            if program.is_some() {
                return Err(refused("The texture downloader archive holds more than one program in windows/."));
            }
            program = Some(out);
        }
    }
    program.ok_or_else(|| refused("The texture downloader archive holds no program (<name>.exe at its top, or windows/<name>.exe)."))
}

pub fn install(http: &dyn Http, root: &Path, release: &Release) -> Result<Installed> {
    if !usable_tag(&release.tag) {
        return Err(refused(format!(
            "The texture downloader's release tag {:?} cannot name a folder. Nothing was downloaded.",
            release.tag
        )));
    }
    std::fs::create_dir_all(root).map_err(io(root))?;
    let previous = installed(root);
    if let Some(prev) = &previous {
        if prev.tag == release.tag && prev.archive_sha256 == release.sha256 && verify(prev).is_ok() {
            return Ok(prev.clone());
        }
    }
    let partial = root.join(format!(".download-{}.zip.partial", release.tag));
    let _ = std::fs::remove_file(&partial);
    // Never more than GitHub declared: a server that keeps sending is cut
    // off rather than written to disk.
    let got = match http.get_to_file_capped(&release.url, &partial, release.size) {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
    };
    let checked = (|| {
        if got != release.size {
            return Err(refused(format!(
                "The texture downloader download was {got} bytes, but GitHub says {} is {} bytes. It was removed and \
                 nothing was installed.",
                release.asset, release.size
            )));
        }
        let sha = sha256_file(&partial)?;
        if sha != release.sha256 {
            return Err(refused(format!(
                "The texture downloader download does not match GitHub's digest for {} (got sha256 {sha}, expected \
                 {}). It was removed and nothing was installed.",
                release.asset, release.sha256
            )));
        }
        Ok(sha)
    })();
    let archive_sha256 = match checked {
        Ok(sha) => sha,
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
    };

    // Taken out into a staging folder, then renamed into place: a version
    // folder either holds a complete program or does not exist.
    let staging = root.join(format!(".staging-{}", release.tag));
    let _ = std::fs::remove_dir_all(&staging);
    let placed = (|| {
        std::fs::create_dir_all(&staging).map_err(io(&staging))?;
        let windows = release.asset == WINDOWS_ASSET;
        let program = if windows { extract_windows(&partial, &staging)? } else { extract_appimage(&partial, &staging)? };
        let program_sha256 = sha256_file(&program)?;
        let tree = if windows { Some(tree_sha256(&staging)?) } else { None };
        let name = program.file_name().expect("an extracted file has a name").to_owned();
        place(root, &staging, &release.tag, |folder| {
            let now = Installed {
                tag: release.tag.clone(),
                program: folder.join(&name),
                archive_sha256: archive_sha256.clone(),
                program_sha256,
                tree_sha256: tree,
            };
            write_record(root, &now)?;
            Ok(now)
        })
    })();
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_file(&partial);
    let now = placed?;

    // Only now is the replaced version retired, and only a folder that is
    // directly inside the root (never the root itself, a folder above it, or
    // a link), whatever the record names.
    if let Some(prev) = previous {
        if prev.tag != now.tag && usable_tag(&prev.tag) {
            let old = root.join(&prev.tag);
            if is_own_folder(root, &old) {
                let _ = std::fs::remove_dir_all(&old);
            }
        }
    }
    Ok(now)
}

/// Whether `folder` is a real folder (not a link) whose canonical parent is
/// the canonical `root`.
fn is_own_folder(root: &Path, folder: &Path) -> bool {
    let is_dir = std::fs::symlink_metadata(folder).map(|m| m.is_dir()).unwrap_or(false);
    let parent = std::fs::canonicalize(folder).ok().and_then(|f| f.parent().map(Path::to_path_buf));
    is_dir && parent.is_some() && parent == std::fs::canonicalize(root).ok()
}

/// Rename `staging` into `root/<tag>` and run `record` on it. A folder
/// already named by the tag (the same tag re-released with new bytes, or an
/// earlier attempt cut short) is moved aside first and put back if the
/// rename or `record` fails; it is removed only once both have succeeded.
fn place(root: &Path, staging: &Path, tag: &str, record: impl FnOnce(&Path) -> Result<Installed>) -> Result<Installed> {
    let folder = root.join(tag);
    let aside = root.join(format!(".replaced-{tag}"));
    let _ = std::fs::remove_dir_all(&aside);
    let moved = if std::fs::symlink_metadata(&folder).is_ok() {
        std::fs::rename(&folder, &aside).map_err(io(&folder))?;
        true
    } else {
        false
    };
    let done = std::fs::rename(staging, &folder).map_err(io(&folder)).and_then(|_| record(&folder));
    match done {
        Ok(now) => {
            if moved {
                let _ = std::fs::remove_dir_all(&aside);
            }
            Ok(now)
        }
        Err(e) => {
            if std::fs::symlink_metadata(staging).is_err() {
                let _ = std::fs::remove_dir_all(&folder);
            }
            if moved {
                let _ = std::fs::rename(&aside, &folder);
            }
            Err(e)
        }
    }
}

/// What [`ensure_latest`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub installed: Installed,
    /// A sentence for the player when something is worth saying (a new
    /// version installed, or the check could not be made).
    pub note: Option<String>,
}

/// The newest release installed and verified, or the installed one when the
/// check cannot be made.
pub fn ensure_latest(http: &dyn Http, root: &Path, asset: &str) -> Result<Ready> {
    let current = installed(root);
    match latest(http, asset) {
        Ok(release) => {
            let was = current.as_ref().map(|c| c.tag.clone());
            let now = install(http, root, &release)?;
            verify(&now)?;
            let note = match was {
                Some(t) if t == now.tag => None,
                Some(t) => Some(format!("The texture downloader was updated from {t} to {}.", now.tag)),
                None => Some(format!("The texture downloader {} was downloaded and checked.", now.tag)),
            };
            Ok(Ready { installed: now, note })
        }
        Err(why) => match current {
            Some(c) => {
                verify(&c)?;
                Ok(Ready {
                    note: Some(format!("Could not check for a newer texture downloader ({why}). Using {}.", c.tag)),
                    installed: c,
                })
            }
            None => Err(why),
        },
    }
}

/// Start the installed downloader as its own program, after checking it.
///
/// `args` is what the downloader is told on its command line: the launcher's
/// request ([`request_for`]) only when the downloader reads it
/// ([`takes_request`]); a downloader that does not (v2.0.6, 2026-11-28) is
/// started with nothing, since an argument it does not know would be ignored
/// at best.
pub fn start(installed: &Installed, args: &[OsString]) -> Result<u32> {
    verify(installed)?;
    let mut cmd = std::process::Command::new(&installed.program);
    crate::child_env::apply(&mut cmd);
    let mut child = cmd
        .args(args)
        .current_dir(installed.program.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| {
            refused(format!("The texture downloader at {} could not be started: {e}", installed.program.display()))
        })?;
    let pid = child.id();
    // Reaped when it exits, so it never lingers as a defunct process.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// The command line that asks the downloader to install a pack straight into
/// PenguinScreen2's texture folder at a release tag, as the downloader fork's
/// PenguinScreen2 install target defines it (`--target penguinscreen2
/// --textures-dir <dir> --ref <tag>`). The button passes [`request_for`]
/// instead, which also names the pack (`--pack-base`).
pub fn penguinscreen2_install_args(textures_dir: &Path, pack_ref: &str) -> Vec<OsString> {
    vec![
        "--target".into(),
        "penguinscreen2".into(),
        "--textures-dir".into(),
        textures_dir.as_os_str().to_os_string(),
        "--ref".into(),
        pack_ref.into(),
    ]
}

/// What the downloader's `--help` prints when it reads the launcher's request
/// (the downloader fork's PenguinScreen2 install target: `Usage: ...
/// [--target penguinscreen2 --textures-dir DIR --ref TAG]`).
pub const TAKES_REQUEST_MARK: &str = "--target penguinscreen2";

/// The texture repository's branch with the newest textures, which the
/// launcher asks for when the built version is the newest Deluxe version.
/// With `--pack-base` given the folder is named for the game version the
/// launcher built, whatever the release.
pub const PACK_REF: &str = "main";

/// The texture release for a built Deluxe version: [`PACK_REF`] (`main`)
/// when it is the newest version the team's update chain names (`newest`),
/// else the commit the chain gives it as `minTextures` (`pinned`, see
/// [`crate::update_chain::UpdateChain::min_textures_for`]), else the team's tag
/// for that version, `v<number>-beta` (`v0.6.1-beta`). `None` when the version
/// has neither a commit nor a number to name a tag by.
///
/// Why not always `main`: since the team's 0.7 update (texture repo
/// d30a1d5, 2026-12-14) `main` holds the 0.7 textures, so a 0.6.1 player got
/// 0.7 textures in the 0.6.1 folder. Why not always the tag: the team cut
/// `v0.7-beta` (89e741f) before those textures went in, so a version's tag can
/// lag its textures; once 0.8 is out, `v0.7-beta` would give a 0.7 player
/// textures without 0.7's files. Hence the commit first.
pub fn pack_ref_for(version: &str, newest: &str, pinned: Option<&str>) -> Option<String> {
    if version.trim() == newest.trim() {
        return Some(PACK_REF.to_string());
    }
    if let Some(commit) = pinned.map(str::trim).filter(|c| !c.is_empty()) {
        return Some(commit.to_string());
    }
    let number = version.split_whitespace().next().unwrap_or("");
    let ok = !number.is_empty()
        && number.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| format!("v{number}-beta"))
}

/// How long [`takes_request`] waits for `--help` to answer.
const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Whether the installed downloader reads the launcher's request, asked the
/// only way that opens no window in any release: `--help` with no display
/// (`DISPLAY` and `WAYLAND_DISPLAY` removed). A downloader that reads it
/// prints its usage with [`TAKES_REQUEST_MARK`] and exits 0 before it looks
/// for a display; v2.0.6 has no `--help` and, with no display, stops in its
/// window toolkit (exit 101) without a window. Checked against the recorded
/// sha256 first, like every start.
pub fn takes_request(installed: &Installed) -> Result<bool> {
    verify(installed)?;
    Ok(takes_request_at(&installed.program, ASK_WAIT, &[]))
}

/// [`takes_request`] for a program; `env` is set before the display is
/// removed (the tests set a display there to see it removed). Anything but
/// exit 0 with the mark on standard output within `wait` is a no; a program
/// still running at `wait` is killed.
pub(crate) fn takes_request_at(program: &Path, wait: std::time::Duration, env: &[(&str, &str)]) -> bool {
    abilities_at(program, wait, env).takes_request
}

/// What the downloader's `--help` prints when its Sync runs without a GitHub
/// token (the texture downloader's `SYNC_NEEDS_NO_TOKEN`). Only such a
/// downloader is sent to Sync for a player who may have no token: an older one's
/// window refuses Sync without one.
pub const SYNC_TOKENLESS_MARK: &str = "Sync needs no GitHub token";

/// What the downloader's `--help` prints when it runs with no window for a
/// launcher (`--headless install|sync`, progress as JSON lines) and updates
/// itself as a step of that run. Only such a downloader is run in the
/// background (texture_jobs.rs); the launcher then never fetches or replaces it.
pub const HEADLESS_MARK: &str = "--headless install|sync";

/// What the installed downloader can do, from one `--help`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abilities {
    /// It reads the launcher's request ([`TAKES_REQUEST_MARK`]).
    pub takes_request: bool,
    /// It reads the request and its Sync needs no GitHub token ([`SYNC_TOKENLESS_MARK`]).
    pub syncs_without_token: bool,
    /// It reads the request, runs with no window and updates itself ([`HEADLESS_MARK`]).
    pub headless: bool,
}

/// [`Abilities`] of the installed downloader, asked like [`takes_request`].
pub fn abilities(installed: &Installed) -> Result<Abilities> {
    verify(installed)?;
    Ok(abilities_at(&installed.program, ASK_WAIT, &[]))
}

/// [`Abilities`] of a program: anything but exit 0 within `wait` is neither.
pub(crate) fn abilities_at(program: &Path, wait: std::time::Duration, env: &[(&str, &str)]) -> Abilities {
    match help_answer_at(program, wait, env) {
        Some(text) => {
            let takes_request = text.contains(TAKES_REQUEST_MARK);
            let tokenless = text.contains(SYNC_TOKENLESS_MARK) || crate::mods::penguinscreen2::seeded("dl-tokenless-any");
            let headless = text.contains(HEADLESS_MARK) || crate::mods::penguinscreen2::seeded("dl-headless-any");
            Abilities { takes_request, syncs_without_token: takes_request && tokenless, headless: takes_request && headless }
        }
        None => Abilities::default(),
    }
}

/// `--help`'s standard output when the program exits 0 within `wait`; a program still
/// running then is killed. `env` is set before the display is removed.
fn help_answer_at(program: &Path, wait: std::time::Duration, env: &[(&str, &str)]) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    crate::child_env::apply(&mut cmd);
    cmd.arg("--help").envs(env.iter().copied());
    // Windows has no display to take away: the question is asked with no
    // window (a build that answers --help exits before opening one).
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if !crate::mods::penguinscreen2::seeded("dl-ask-with-display") {
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    }
    cmd.current_dir(program.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    // A program written a moment ago can still be held open for writing by a process another
    // thread is starting ("text file busy", ETXTBSY on Linux): asked again a few times.
    let mut tries = 0;
    let mut child = loop {
        match cmd.spawn() {
            Ok(c) => break c,
            Err(e) if e.raw_os_error() == Some(26) && cfg!(unix) && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    };
    // Read on a thread that hands the text over a channel: a helper the
    // program left behind (an AppImage's mount) can hold the pipe open after
    // the program is gone, and the answer is never waited for past `wait`.
    let mut out = child.stdout.take();
    let (send, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Some(o) = out.as_mut() else { return };
        let mut buf = [0u8; 4096];
        let mut total = 0;
        while let Ok(n) = o.read(&mut buf) {
            if n == 0 || total > 64 * 1024 || send.send(buf[..n].to_vec()).is_err() {
                break;
            }
            total += n;
        }
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < wait => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    // What was printed: everything sent until the pipe closes, or until a
    // short pause once the program has exited.
    let mut bytes = Vec::new();
    while let Ok(chunk) = answer.recv_timeout(std::time::Duration::from_millis(500)) {
        bytes.extend(chunk);
        if start.elapsed() > wait + std::time::Duration::from_secs(2) {
            break;
        }
    }
    status.is_some_and(|s| s.success()).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// The launcher's request for the button, or None to start the downloader
/// plainly: when it does not read a request (`takes`), no Deluxe version is
/// built yet, or the version has no texture release to name. It names the
/// launcher's own PenguinScreen2 texture folder, the built version's texture
/// release ([`pack_ref_for`]: `main` for the newest version in the update
/// chain, `newest`, else the version's tag) and the pack name the built
/// version's profile asks for (the settings' `texture_packs`, else
/// `madden09deluxe-<version>`), so the downloader installs the folder the
/// launcher and PenguinScreen2 look for (2026-12-12: a folder named after the
/// repository, `madden09deluxe--v0.6.1-beta`, was never loaded).
pub fn request_for(
    takes: bool,
    textures_dir: &Path,
    version: Option<&str>,
    newest: &str,
    pinned: Option<&str>,
    settings: &crate::settings::Settings,
) -> Option<Vec<OsString>> {
    use crate::mods::penguinscreen2 as pack;
    let version = version.filter(|_| takes)?;
    let git_ref = pack_ref_for(version, newest, pinned)?;
    Some(pack::downloader_args(textures_dir, &git_ref, Some(&pack::pack_base_for(settings, version))))
}

/// How a texture release reads in a sentence after "the team's": `v0.6.1-beta
/// textures`, `main textures`, or for a commit `textures at commit d30a1d5`.
pub fn release_words(release: &str) -> String {
    let r = release.trim();
    if (7..=40).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("textures at commit {}", &r[..7].to_ascii_lowercase())
    } else {
        format!("{r} textures")
    }
}

/// The downloader's folder under the launcher's data root.
pub fn root(data_root: &Path) -> PathBuf {
    data_root.join("tools").join("texture-downloader")
}

#[cfg(test)]
mod tests {
    /// W4: on Windows the button opens the download links page of the
    /// downloader's own repository (and fetches nothing); on Linux it does
    /// not. Checked on every system through the system flag.
    #[test]
    fn the_button_opens_the_download_page_on_windows_only() {
        let m09 = &crate::game_profile::MADDEN09;
        assert_eq!(super::downloads_page_on(m09, true), Some(super::DOWNLOADS_PAGE));
        assert_eq!(super::downloads_page_on(m09, false), None);
        assert!(super::DOWNLOADS_PAGE.starts_with(&format!("https://github.com/{}", super::REPOSITORY)));
        assert_eq!(super::downloads_page(m09).is_some(), cfg!(windows));
        // Windows fetches its own build like Linux (2026-12-15); the page is the fallback.
        assert_eq!(super::asset_name_on(m09, false, true), Some(super::WINDOWS_ASSET));
        assert_eq!(super::asset_name_on(m09, true, false), Some(super::LINUX_ASSET));
        assert_eq!(super::asset_name_on(m09, false, false), None, "macOS: none");
        assert_eq!(super::asset_name(m09).is_some(), cfg!(windows) || cfg!(target_os = "linux"));
        assert!(super::downloads_page_sentence(m09, "Why.").starts_with("Why. "));
    }
    use super::*;
    use crate::net::fake::FakeHttp;

    const ASSET: &str = "linux-madden09.texturedownloader.zip";

    fn archive(program: &[u8], extra_name: Option<&str>) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("appimage/Madden 09 Deluxe Downloader_9.9.9_amd64.AppImage", opts).unwrap();
            z.write_all(program).unwrap();
            z.start_file("deb/Madden 09 Deluxe Downloader_9.9.9_amd64.deb", opts).unwrap();
            z.write_all(b"deb").unwrap();
            if let Some(n) = extra_name {
                z.start_file(n, opts).unwrap();
                z.write_all(b"two").unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn release_json(tag: &str, bytes: &[u8], digest: Option<&str>) -> String {
        let digest = match digest {
            Some(d) => format!("\"digest\": \"{d}\","),
            None => String::new(),
        };
        format!(
            r#"{{"tag_name": "{tag}", "assets": [
                {{"name": "linux-madden04.texturedownloader.zip", "size": 1, "digest": "sha256:{z}",
                  "browser_download_url": "{DOWNLOAD_PREFIX}{tag}/linux-madden04.texturedownloader.zip"}},
                {{"name": "{ASSET}", "size": {size}, {digest}
                  "browser_download_url": "{DOWNLOAD_PREFIX}{tag}/{ASSET}"}}]}}"#,
            z = "0".repeat(64),
            size = bytes.len()
        )
    }

    fn http_for(tag: &str, bytes: &[u8], digest: Option<String>) -> FakeHttp {
        FakeHttp::default()
            .reply(LATEST_RELEASE_URL, 200, release_json(tag, bytes, digest.as_deref()))
            .reply(&format!("{DOWNLOAD_PREFIX}{tag}/{ASSET}"), 200, bytes)
    }

    /// The asset is picked by its exact name, with GitHub's digest; an asset
    /// without a digest is refused before anything is downloaded.
    #[test]
    fn a_release_asset_without_a_sha256_digest_is_refused() {
        let bytes = archive(b"program", None);
        let ok = parse_release(&release_json("v2.0.6", &bytes, Some(&format!("sha256:{}", sha(&bytes)))), ASSET).unwrap();
        assert_eq!(ok.tag, "v2.0.6");
        assert_eq!(ok.sha256, sha(&bytes));
        assert_eq!(ok.size, bytes.len() as u64);
        let e = parse_release(&release_json("v2.0.6", &bytes, None), ASSET).unwrap_err().to_string();
        assert!(e.contains("no sha256 digest"), "{e}");
        let e = parse_release(&release_json("v2.0.6", &bytes, Some("md5:abcd")), ASSET).unwrap_err().to_string();
        assert!(e.contains("no sha256 digest"), "{e}");
        let elsewhere = release_json("v2.0.6", &bytes, Some(&format!("sha256:{}", sha(&bytes))))
            .replace(&format!("{DOWNLOAD_PREFIX}v2.0.6/{ASSET}"), "https://example.com/x.zip");
        assert!(parse_release(&elsewhere, ASSET).unwrap_err().to_string().contains("not in the texture downloader's own releases"));
    }

    /// A download that does not match GitHub's digest is removed, and
    /// nothing runnable or recorded is left.
    #[test]
    fn a_download_that_does_not_match_the_digest_is_never_installed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("td");
        let bytes = archive(b"program", None);
        let http = http_for("v2.0.6", &bytes, Some(format!("sha256:{}", sha(b"something else"))));
        let e = ensure_latest(&http, &root, ASSET).unwrap_err().to_string();
        assert!(e.contains("does not match GitHub's digest"), "{e}");
        assert!(installed(&root).is_none());
        assert!(!root.join("v2.0.6").exists());
        let left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// The newest release is installed into its own folder with its sha256
    /// recorded; the older version stays until the new one is in place, then
    /// goes; the same release is reused without a download.
    #[test]
    fn a_new_release_replaces_the_old_only_once_it_is_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("td");
        let old = archive(b"old program", None);
        let first = ensure_latest(&http_for("v2.0.5", &old, Some(format!("sha256:{}", sha(&old)))), &root, ASSET).unwrap();
        assert_eq!(first.installed.tag, "v2.0.5");
        assert_eq!(std::fs::read(&first.installed.program).unwrap(), b"old program");
        assert_eq!(first.installed.program_sha256, sha(b"old program"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&first.installed.program).unwrap().permissions().mode() & 0o111, 0o111);
        }

        // A newer release whose download is bad: the old version stays.
        let new = archive(b"new program", None);
        let bad = http_for("v2.0.6", &new, Some(format!("sha256:{}", sha(b"nope"))));
        assert!(ensure_latest(&bad, &root, ASSET).is_err());
        assert_eq!(installed(&root).unwrap().tag, "v2.0.5");
        assert!(first.installed.program.is_file());

        let good = http_for("v2.0.6", &new, Some(format!("sha256:{}", sha(&new))));
        let second = ensure_latest(&good, &root, ASSET).unwrap();
        assert_eq!(second.installed.tag, "v2.0.6");
        assert!(second.note.unwrap().contains("updated from v2.0.5 to v2.0.6"));
        assert!(!root.join("v2.0.5").exists(), "the replaced version is retired");
        assert_eq!(installed(&root).unwrap(), second.installed);

        // The same release again: reused, nothing downloaded.
        let only_api = FakeHttp::default().reply(LATEST_RELEASE_URL, 200, release_json("v2.0.6", &new, Some(&format!("sha256:{}", sha(&new)))));
        let third = ensure_latest(&only_api, &root, ASSET).unwrap();
        assert_eq!(third.installed, second.installed);
        assert_eq!(third.note, None);
    }

    /// A program changed after it was checked is not started; with no
    /// network, the verified installed version is used and the player told.
    #[test]
    fn a_changed_program_is_never_started_and_no_network_uses_the_checked_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("td");
        let bytes = archive(b"#!/bin/sh\nexit 0\n", None);
        let done = ensure_latest(&http_for("v2.0.6", &bytes, Some(format!("sha256:{}", sha(&bytes)))), &root, ASSET).unwrap();
        let offline = FakeHttp::default();
        let ready = ensure_latest(&offline, &root, ASSET).unwrap();
        assert_eq!(ready.installed, done.installed);
        assert!(ready.note.unwrap().contains("Could not check for a newer texture downloader"));

        std::fs::write(&done.installed.program, b"#!/bin/sh\necho changed\n").unwrap();
        let e = start(&done.installed, &[]).unwrap_err().to_string();
        assert!(e.contains("not the file the launcher checked"), "{e}");
        assert!(ensure_latest(&offline, &root, ASSET).is_err());
    }

    /// Two AppImages, or one with a folder part outside `appimage/`, are
    /// refused rather than guessed between.
    #[test]
    fn an_archive_with_an_unexpected_appimage_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for extra in ["other/second.AppImage", "appimage/also.AppImage"] {
            let root = dir.path().join(extra.replace('/', "_"));
            let bytes = archive(b"program", Some(extra));
            let e = ensure_latest(&http_for("v2.0.6", &bytes, Some(format!("sha256:{}", sha(&bytes)))), &root, ASSET)
                .unwrap_err()
                .to_string();
            assert!(e.contains("more than one AppImage"), "{extra}: {e}");
            assert!(installed(&root).is_none());
        }
    }

    /// A shell script made executable at `dir/name`.
    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    /// 2026-12-12 (texture pack not loading): the launcher passes its request
    /// only to a downloader whose `--help` names it, asked with no display so
    /// no release opens a window. The fork answers (exit 0, the mark); v2.0.6
    /// stops in its toolkit with no display (exit 101); a downloader that
    /// opens a window when a display is set (seen here as a script that waits)
    /// is asked with the display removed: the test sets one, and seed
    /// `dl-ask-with-display` (the display kept) must turn the last case RED. A
    /// program that never answers is killed at the wait.
    #[cfg(unix)]
    #[test]
    fn the_request_goes_only_to_a_downloader_whose_help_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let wait = std::time::Duration::from_secs(5);
        let fork = script(dir.path(), "fork", "[ \"$1\" = --help ] && echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG]' && exit 0; exit 3");
        assert!(takes_request_at(&fork, wait, &[]));
        let released = script(dir.path(), "released", "echo 'Gtk-WARNING: cannot open display' >&2; exit 101");
        assert!(!takes_request_at(&released, wait, &[]));
        let silent = script(dir.path(), "silent", "echo 'Usage: x'; exit 0");
        assert!(!takes_request_at(&silent, wait, &[]), "the mark is needed");
        let failing = script(dir.path(), "failing", "echo '--target penguinscreen2'; exit 1");
        assert!(!takes_request_at(&failing, wait, &[]), "exit 0 is needed");
        // With a display it would open a window (it waits); without one it answers.
        let windowed = script(
            dir.path(),
            "windowed",
            "if [ -n \"$DISPLAY$WAYLAND_DISPLAY\" ]; then sleep 30; exit 0; fi; echo '--target penguinscreen2'; exit 0",
        );
        let t = std::time::Instant::now();
        let asked = takes_request_at(&windowed, wait, &[("DISPLAY", ":9"), ("WAYLAND_DISPLAY", "wayland-9")]);
        println!("ASK RESULT windowed: {asked} in {:?}", t.elapsed());
        assert!(asked, "the display was not removed");
        // Never answers: killed at the wait, a no.
        let hung = script(dir.path(), "hung", "sleep 30");
        let t = std::time::Instant::now();
        assert!(!takes_request_at(&hung, std::time::Duration::from_secs(1), &[]));
        assert!(t.elapsed() < std::time::Duration::from_secs(10), "not killed at the wait: {:?}", t.elapsed());
        assert!(!takes_request_at(&dir.path().join("missing"), wait, &[]));
    }

    /// Sync is offered only through a downloader whose
    /// `--help` says its Sync needs no GitHub token (the texture downloader's
    /// text), and only when it also reads the request. Seed `dl-tokenless-any`
    /// (the mark not required) must turn this RED.
    #[cfg(unix)]
    #[test]
    fn sync_is_offered_only_through_a_downloader_that_needs_no_token() {
        let dir = tempfile::tempdir().unwrap();
        let wait = std::time::Duration::from_secs(5);
        let new = script(
            dir.path(),
            "new",
            "echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG [--pack-base NAME]]'; echo 'Sync needs no GitHub token (one is optional).'; exit 0",
        );
        assert_eq!(abilities_at(&new, wait, &[]), Abilities { takes_request: true, syncs_without_token: true, headless: false });
        let fork = script(dir.path(), "fork", "echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG]'; exit 0");
        assert_eq!(abilities_at(&fork, wait, &[]), Abilities { takes_request: true, syncs_without_token: false, headless: false });
        let odd = script(dir.path(), "odd", "echo 'Sync needs no GitHub token'; exit 0");
        assert_eq!(abilities_at(&odd, wait, &[]), Abilities::default(), "the mark alone, without the request, is not enough");
        let failing = script(dir.path(), "failing", "echo '--target penguinscreen2 Sync needs no GitHub token'; exit 1");
        assert_eq!(abilities_at(&failing, wait, &[]), Abilities::default());
    }

    /// Background texture jobs: only a downloader whose `--help` says it runs
    /// headless (and reads the request) is run in the background; it updates
    /// itself, so the launcher stops fetching it. Seed `dl-headless-any` (the
    /// mark not required) must turn this RED.
    #[cfg(unix)]
    #[test]
    fn only_a_downloader_that_says_so_runs_in_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let wait = std::time::Duration::from_secs(5);
        let headless = script(
            dir.path(),
            "headless",
            "echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG [--pack-base NAME]] [--headless install|sync]'; echo 'Sync needs no GitHub token (one is optional).'; exit 0",
        );
        assert_eq!(abilities_at(&headless, wait, &[]), Abilities { takes_request: true, syncs_without_token: true, headless: true });
        let windowed = script(dir.path(), "windowed", "echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG]'; echo 'Sync needs no GitHub token'; exit 0");
        assert!(!abilities_at(&windowed, wait, &[]).headless);
        let alone = script(dir.path(), "alone", "echo '--headless install|sync'; exit 0");
        assert!(!abilities_at(&alone, wait, &[]).headless, "the mark alone, without the request, is not enough");
    }

    /// The installed downloader is asked only while its program is the one its record names.
    #[cfg(unix)]
    #[test]
    fn abilities_asks_only_a_program_whose_sha256_matches_its_record() {
        let dir = tempfile::tempdir().unwrap();
        let p = script(
            dir.path(),
            "dl",
            "echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG [--pack-base NAME]] [--headless install|sync]'; echo 'Sync needs no GitHub token (one is optional).'; exit 0",
        );
        let mut installed = Installed {
            tag: "v2.0.8-test".into(),
            program: p.clone(),
            archive_sha256: "0".repeat(64),
            program_sha256: sha256_file(&p).unwrap(),
            tree_sha256: None,
        };
        assert_eq!(abilities(&installed).unwrap(), Abilities { takes_request: true, syncs_without_token: true, headless: true });
        installed.program_sha256 = "0".repeat(64);
        assert!(abilities(&installed).is_err(), "a program that is not the recorded one is not asked");
    }

    /// `--help` is read to its end when short, and no further than 64 KiB (plus one read) when a
    /// program prints without end.
    #[cfg(unix)]
    #[test]
    fn help_is_read_whole_up_to_its_cap() {
        let dir = tempfile::tempdir().unwrap();
        let wait = std::time::Duration::from_secs(10);
        let padded = script(
            dir.path(),
            "padded",
            "head -c 2048 /dev/zero | tr '\\0' x; echo; echo 'Usage: x [--target penguinscreen2 --textures-dir DIR --ref TAG]'; exit 0",
        );
        assert!(abilities_at(&padded, wait, &[]).takes_request, "the usage after 2 KiB of other text is read");
        let flood = script(dir.path(), "flood", "head -c 1000000 /dev/zero | tr '\\0' x; exit 0");
        let text = help_answer_at(&flood, wait, &[]).expect("it exited 0");
        assert!(text.len() > 64 * 1024, "read up to the cap: {}", text.len());
        assert!(text.len() <= 64 * 1024 + 4096, "and no further: {}", text.len());
    }

    /// The request names the launcher's folder, the newest textures and the
    /// pack name for the built version (the settings' choice first); none
    /// when the downloader does not read it or no version is built.
    #[test]
    fn the_request_names_the_folder_and_the_built_versions_pack() {
        let tex = Path::new("/d/PenguinScreen2/textures");
        let mut settings = crate::settings::Settings::default();
        let text = |a: Vec<OsString>| a.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<String>>();
        // The newest version in the update chain: the newest textures.
        let args = request_for(true, tex, Some("0.7"), "0.7", None, &settings).unwrap();
        assert_eq!(
            text(args),
            ["--target", "penguinscreen2", "--textures-dir", "/d/PenguinScreen2/textures", "--ref", "main", "--pack-base", "madden09deluxe-0-7"]
        );
        // An older version: its own release, never main (2026-12-15: main holds 0.7's textures).
        let args = request_for(true, tex, Some("0.6.1"), "0.7", None, &settings).unwrap();
        assert_eq!(
            text(args),
            ["--target", "penguinscreen2", "--textures-dir", "/d/PenguinScreen2/textures", "--ref", "v0.6.1-beta", "--pack-base", "madden09deluxe-0-6-1"]
        );
        assert_eq!(request_for(false, tex, Some("0.6.1"), "0.7", None, &settings), None);
        assert_eq!(request_for(true, tex, None, "0.7", None, &settings), None);
        assert_eq!(request_for(true, tex, Some("original"), "0.7", None, &settings), None, "no release to name");
        settings.texture_packs.insert("0.6".into(), "madden09deluxe-0-6-1".into());
        let older = request_for(true, tex, Some("0.6"), "0.7", None, &settings).unwrap();
        assert_eq!(older[older.len() - 3], "v0.6-beta");
        assert_eq!(older.last().unwrap(), "madden09deluxe-0-6-1");
    }

    /// The release for each version the team's chain names today
    /// (2026-12-15, latestVersion 0.7) matches the texture repository's tags
    /// (v0.4-beta ... v0.6.1-beta, v0.7-beta), and the newest takes main.
    #[test]
    fn each_built_version_asks_for_its_own_texture_release() {
        for (version, want) in [
            ("0.7", Some("main")),
            ("0.6.1", Some("v0.6.1-beta")),
            ("0.6", Some("v0.6-beta")),
            ("0.5.1", Some("v0.5.1-beta")),
            ("0.5", Some("v0.5-beta")),
            ("0.4 online-fix", Some("v0.4-beta")),
            ("0.4", Some("v0.4-beta")),
            ("original", None),
            ("", None),
            ("0..6", None),
            ("v0.6", None),
        ] {
            assert_eq!(pack_ref_for(version, "0.7", None).as_deref(), want, "{version}");
        }
        assert_eq!(pack_ref_for(" 0.7 ", "0.7", None).as_deref(), Some("main"));
        assert_eq!(pack_ref_for("0.7", "0.8", None).as_deref(), Some("v0.7-beta"), "with no minTextures, 0.7 takes its tag once 0.8 is out");
    }

    /// A version's minTextures commit is also
    /// its texture release once it is not the newest, because the team's tag can
    /// sit before its textures (v0.7-beta is 89e741f, the 0.7 textures d30a1d5).
    /// The newest version stays on main whatever its minTextures says.
    #[test]
    fn an_older_version_takes_its_min_textures_commit_before_its_tag() {
        assert_eq!(pack_ref_for("0.7", "0.8", Some("d30a1d5")).as_deref(), Some("d30a1d5"));
        assert_eq!(pack_ref_for("0.7", "0.7", Some("d30a1d5")).as_deref(), Some("main"), "the newest stays on main");
        assert_eq!(pack_ref_for("0.7", "0.8", Some("  ")).as_deref(), Some("v0.7-beta"));
        let chain: crate::update_chain::UpdateChain = serde_json::from_str(
            r#"{"schemaVersion":1,"latestVersion":"0.8","versions":[{"version":"0.7","fileSize":1,"sha256":"aa","minTextures":"D30A1D5"},{"version":"0.6.1","fileSize":1,"sha256":"aa","minTextures":"v0.6.1-beta"},{"version":"0.6","fileSize":1,"sha256":"aa"}],"updates":[]}"#,
        )
        .unwrap();
        assert_eq!(chain.min_textures_for(" 0.7 ").as_deref(), Some("d30a1d5"));
        assert_eq!(chain.min_textures_for("0.6.1"), None, "a tag is not read as a commit");
        assert_eq!(chain.min_textures_for("0.6"), None);
        assert_eq!(chain.min_textures_for("0.5"), None);
        let tex = std::path::Path::new("/t");
        let settings = crate::settings::Settings::default();
        let args = request_for(true, tex, Some("0.7"), "0.8", chain.min_textures_for("0.7").as_deref(), &settings).unwrap();
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = args.iter().position(|a| a == "--ref").unwrap();
        assert_eq!(args[at + 1], "d30a1d5");
        assert_eq!(release_words("d30a1d5d7f8e80aebb531234cce516bfcbf58c2b"), "textures at commit d30a1d5");
        assert_eq!(release_words("v0.6.1-beta"), "v0.6.1-beta textures");
        assert_eq!(release_words("main"), "main textures");
    }
}

/// The Windows downloader, fetched and checked like the Linux one. Runs on every system: nothing here starts a program.
#[cfg(test)]
mod windows_downloader_tests {
    use super::*;
    use crate::net::fake::FakeHttp;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, bytes) in entries {
                if name.ends_with('/') {
                    z.add_directory(name.trim_end_matches('/'), opts).unwrap();
                } else {
                    z.start_file(*name, opts).unwrap();
                    z.write_all(bytes).unwrap();
                }
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    /// The fork's tools/windows-build/build.sh layout.
    fn good(program: &[u8]) -> Vec<u8> {
        zip_of(&[
            ("windows/", b""),
            ("windows/Madden09DeluxeDownloader.exe", program),
            ("windows/WebView2Loader.dll", b"loader"),
            ("windows/resources/icon.ico", b"icon"),
            ("windows/resources/mingit/x64/cmd/git.exe", b"git"),
            ("windows/resources/mingit/x64/LICENSE.txt", b"GPLv2"),
        ])
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn the_windows_folder_is_taken_out_whole_and_its_one_program_found() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(dir.path(), "a.zip", &good(b"exe"));
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let program = extract_windows(&a, &out).unwrap();
        assert_eq!(program, out.join("Madden09DeluxeDownloader.exe"));
        assert_eq!(std::fs::read(out.join("resources/mingit/x64/cmd/git.exe")).unwrap(), b"git");
        assert_eq!(std::fs::read(out.join("WebView2Loader.dll")).unwrap(), b"loader");
    }

    #[test]
    fn the_teams_build_artifact_layout_is_taken_out_too() {
        // The team's GitHub Actions "Windows Portable" artifact: the program and resources/ at the top.
        let dir = tempfile::tempdir().unwrap();
        let a = write(
            dir.path(),
            "a.zip",
            &zip_of(&[
                ("Madden 09 Deluxe Downloader.exe", b"exe"),
                ("resources/icon.ico", b"icon"),
                ("resources/mingit/x64/cmd/git.exe", b"git"),
            ]),
        );
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let program = extract_windows(&a, &out).unwrap();
        assert_eq!(program, out.join("Madden 09 Deluxe Downloader.exe"));
        assert_eq!(std::fs::read(out.join("resources/mingit/x64/cmd/git.exe")).unwrap(), b"git");
    }

    #[test]
    fn a_windows_archive_with_an_unsafe_or_missing_program_is_refused() {
        for (entries, why) in [
            (vec![("windows/a.exe", &b"x"[..]), ("other/b.txt", b"y")], "outside windows/"),
            (vec![("windows/a.exe", &b"x"[..]), ("windows/../evil.dll", b"y")], "unsafe entry"),
            (vec![("windows/a.exe", &b"x"[..]), ("windows/res\\evil.dll", b"y")], "unsafe entry"),
            (vec![("windows/a.exe", &b"x"[..]), ("windows/C:/evil.dll", b"y")], "unsafe entry"),
            (vec![("windows/a.exe", &b"x"[..]), ("windows/b.exe", b"y")], "more than one program"),
            (vec![("windows/resources/a.exe", &b"x"[..])], "holds no program"),
            (vec![("appimage/x.AppImage", &b"x"[..])], "holds no program"),
            (vec![("a.exe", &b"x"[..]), ("b.exe", b"y")], "more than one program"),
            (vec![("a.exe", &b"x"[..]), ("../evil.dll", b"y")], "unsafe entry"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let a = write(dir.path(), "a.zip", &zip_of(&entries));
            let out = dir.path().join("out");
            std::fs::create_dir_all(&out).unwrap();
            let e = extract_windows(&a, &out).unwrap_err().to_string();
            assert!(e.contains(why), "{why}: {e}");
            assert!(!dir.path().join("evil.dll").exists());
        }
    }

    #[test]
    fn the_folder_hash_changes_with_any_file_and_refuses_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("f");
        std::fs::create_dir_all(f.join("resources")).unwrap();
        write(&f, "p.exe", b"exe");
        write(&f.join("resources"), "a.dll", b"a");
        let first = tree_sha256(&f).unwrap();
        assert_eq!(tree_sha256(&f).unwrap(), first, "stable");
        write(&f.join("resources"), "a.dll", b"b");
        let changed = tree_sha256(&f).unwrap();
        assert_ne!(changed, first, "a changed file");
        write(&f.join("resources"), "b.dll", b"b");
        assert_ne!(tree_sha256(&f).unwrap(), changed, "an added file");
        std::fs::remove_file(f.join("resources/b.dll")).unwrap();
        std::fs::rename(f.join("resources/a.dll"), f.join("resources/c.dll")).unwrap();
        assert_ne!(tree_sha256(&f).unwrap(), changed, "a renamed file");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hostname", f.join("link")).unwrap();
            assert!(tree_sha256(&f).unwrap_err().to_string().contains("holds a link"));
        }
    }

    fn windows_release(tag: &str, bytes: &[u8]) -> String {
        format!(
            r#"{{"tag_name": "{tag}", "assets": [{{"name": "{WINDOWS_ASSET}", "size": {}, "digest": "sha256:{}",
               "browser_download_url": "{DOWNLOAD_PREFIX}{tag}/{WINDOWS_ASSET}"}}]}}"#,
            bytes.len(),
            sha(bytes)
        )
    }

    /// Fetched, checked against the digest, unpacked whole and recorded with
    /// the program's and the folder's sha256; a DLL changed afterwards stops
    /// the next start.
    #[test]
    fn the_windows_build_is_installed_and_checked_like_the_appimage() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("td");
        let bytes = good(b"downloader exe");
        let http = FakeHttp::default()
            .reply(LATEST_RELEASE_URL, 200, windows_release("v2.1.0", &bytes))
            .reply(&format!("{DOWNLOAD_PREFIX}v2.1.0/{WINDOWS_ASSET}"), 200, bytes.clone());
        let ready = ensure_latest(&http, &root, WINDOWS_ASSET).unwrap();
        let i = &ready.installed;
        assert_eq!(i.tag, "v2.1.0");
        assert_eq!(i.program, root.join("v2.1.0").join("Madden09DeluxeDownloader.exe"));
        assert_eq!(i.program_sha256, sha(b"downloader exe"));
        assert_eq!(i.tree_sha256.as_deref(), Some(tree_sha256(&root.join("v2.1.0")).unwrap().as_str()));
        assert_eq!(installed(&root).as_ref(), Some(i), "recorded");
        verify(i).unwrap();
        std::fs::write(root.join("v2.1.0").join("WebView2Loader.dll"), b"swapped").unwrap();
        assert!(verify(i).unwrap_err().to_string().contains("not the file the launcher checked"));
        // A record from before the folder hash (a Linux AppImage) still reads.
        let old: Installed = serde_json::from_str(r#"{"tag":"v2.0.6","program":"/x","archive_sha256":"a","program_sha256":"b"}"#).unwrap();
        assert_eq!(old.tree_sha256, None);
    }

    /// A release read from another source may only point at that source's
    /// own origin, and plain http only on the loopback host.
    #[test]
    fn a_release_from_another_source_must_stay_on_its_origin() {
        let bytes = good(b"x");
        let src = "http://127.0.0.1:8799/repos/x/releases/latest";
        let json = |url: &str| {
            format!(r#"{{"tag_name": "v2.1.0", "assets": [{{"name": "{WINDOWS_ASSET}", "size": {}, "digest": "sha256:{}", "browser_download_url": "{url}"}}]}}"#,
                bytes.len(), sha(&bytes))
        };
        let ok = parse_release_from(&json(&format!("http://127.0.0.1:8799/dl/v2.1.0/{WINDOWS_ASSET}")), WINDOWS_ASSET, Some(src)).unwrap();
        assert_eq!(ok.url, format!("http://127.0.0.1:8799/dl/v2.1.0/{WINDOWS_ASSET}"));
        for bad in [
            format!("http://127.0.0.1:8800/dl/{WINDOWS_ASSET}"),
            format!("http://example.com:8799/dl/{WINDOWS_ASSET}"),
            format!("http://127.0.0.1:8799/dl/../{WINDOWS_ASSET}?x=1"),
            "http://127.0.0.1:8799/dl/other.zip".to_string(),
            format!("{DOWNLOAD_PREFIX}v2.1.0/{WINDOWS_ASSET}"),
        ] {
            assert!(parse_release_from(&json(&bad), WINDOWS_ASSET, Some(src)).is_err(), "{bad}");
        }
        let remote = "http://mirror.example.com/latest";
        assert!(parse_release_from(&json(&format!("http://mirror.example.com/{WINDOWS_ASSET}")), WINDOWS_ASSET, Some(remote)).is_err(), "plain http off loopback");
        // GitHub stays the only place when no source is set.
        assert!(parse_release(&json(&format!("http://127.0.0.1:8799/dl/v2.1.0/{WINDOWS_ASSET}")), WINDOWS_ASSET).is_err());
    }
}
