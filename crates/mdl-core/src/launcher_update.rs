//! The launcher updating itself from its own GitHub releases.
//!
//! The NFL Street launcher this one grew from updated itself from that game's
//! own server, so that code went with the rest of it. This is the Madden
//! version, built the way PenguinScreen2 downloads already are
//! ([`crate::ps2_release`]):
//!
//! 1. [`check`]: read the newest release of the launcher repo and compare its
//!    version with this build's. Never an error: a launcher that cannot reach
//!    GitHub still plays.
//! 2. [`download`]: fetch the release's `SHA256SUMS`, then this system's file,
//!    never more bytes than the release says, and refuse it unless its sha256
//!    is its `SHA256SUMS` line (and GitHub's own digest, when it gives one).
//!    That is the check a player downloading by hand could make; a signed
//!    Windows installer can add Windows' own check later.
//! 3. Apply:
//!    - Windows, [`apply_windows`]: start the installer silently with
//!      `/RELAUNCH=1` and `/DIR=` the running launcher's own folder, and
//!      leave. The player may have installed it anywhere, and the installer
//!      does not remember where, so the folder is passed every time. Inno
//!      replaces the program files there, keeps the data root, and its
//!      `[Run]` entry starts the new launcher.
//!    - Linux, [`apply_appimage`]: the new AppImage is downloaded beside the
//!      running one, checked, and renamed over it; the old one is kept as
//!      `<name>.previous`, so a bad update can be put back by hand.
//!
//! A launcher that was not installed this way (a build run from a folder, no
//! `unins000.exe` beside it on Windows, no `APPIMAGE` on Linux) cannot replace
//! itself and says where to download instead.
//!
//! [`auto_due`] keeps automatic updates from looping: a version that was
//! applied automatically once and is still not running is never applied
//! automatically again.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::net::Http;
use crate::ps2_release::{compare_versions, sum_for, version_of_tag, Os};
use crate::{Error, Result};

/// The launcher repo's newest release.
/// The release LIST, not `releases/latest`, which leaves out a release marked
/// pre-release: see [`crate::ps2_release::releases_in`] for the order used
/// (full releases first; a pre-release only until a full release has this
/// system's file).
pub const DEFAULT_SOURCE: &str = "https://api.github.com/repos/maddendeluxe/madden-deluxe-launcher/releases?per_page=30";
/// Where that repo's release files are downloaded from.
pub const DEFAULT_DOWNLOAD_PREFIX: &str = "https://github.com/maddendeluxe/madden-deluxe-launcher/releases/download/";
/// The page a player is sent to when the launcher cannot update itself.
pub const RELEASES_PAGE: &str = "https://github.com/maddendeluxe/madden-deluxe-launcher/releases";
/// Another release source (a test origin), in place of [`DEFAULT_SOURCE`].
pub const SOURCE_ENV: &str = "MDL_LAUNCHER_RELEASE_SOURCE";
/// The checksum list every release carries.
pub const SUMS_ASSET: &str = "SHA256SUMS";
/// The Windows installer's name in a release. No spaces: GitHub turns a space
/// in an uploaded file's name into a dot.
pub const WINDOWS_ASSET_PATTERN: &str = "Madden-09-Deluxe-Launcher-Setup-{version}.exe";
/// The Linux AppImage's name in a release.
pub const LINUX_ASSET_PATTERN: &str = "Madden-09-Deluxe-Launcher-{version}-x86_64.AppImage";
/// The switches the installer is started with. `/RELAUNCH=1` is the
/// installer's own parameter (`RelaunchRequested` in `mdl-launcher.iss`).
pub const WINDOWS_SWITCHES: [&str; 4] = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"];
/// The file under the data root that remembers automatic attempts.
pub const RECORD_FILE: &str = "launcher-update.json";

const SUMS_MAX: u64 = 1 << 20;
const PROGRAM_MAX: u64 = 1 << 30;

fn refused(message: impl Into<String>) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into()))
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io { path: path.to_path_buf(), source }
}

/// This system's file name in release `version`.
pub fn asset_name(os: Os, version: &str) -> String {
    match os {
        Os::Windows => WINDOWS_ASSET_PATTERN,
        Os::Linux => LINUX_ASSET_PATTERN,
    }
    .replace("{version}", version)
}

/// The release source: `given`, else [`SOURCE_ENV`], else [`DEFAULT_SOURCE`].
pub fn source(given: Option<&str>) -> String {
    given
        .map(str::to_string)
        .or_else(|| std::env::var(SOURCE_ENV).ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_SOURCE.to_string())
}

/// One file of a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// GitHub's own sha256 for the file, lower case, when it gives one.
    pub digest: Option<String>,
}

/// The newest release, with this system's file picked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub os: Os,
    pub program: Asset,
    pub sums: Asset,
}

fn asset_from(v: &serde_json::Value, source: &str, tag: &str, name: &str) -> Result<Option<Asset>> {
    let assets = v.get("assets").and_then(|a| a.as_array()).cloned().unwrap_or_default();
    let Some(found) = assets.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name)) else {
        return Ok(None);
    };
    let size = found
        .get("size")
        .and_then(|s| s.as_u64())
        .ok_or_else(|| refused(format!("The launcher's release {tag} gives no size for {name}.")))?;
    let given = found.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or("");
    let url = crate::ps2_release::release_url_allowed(DEFAULT_SOURCE, DEFAULT_DOWNLOAD_PREFIX, source, given, tag, name)
        .ok_or_else(|| {
            refused(format!(
                "The address of {name} ({given:?}) is not one of the launcher's own release downloads. Nothing was downloaded."
            ))
        })?;
    let digest = found
        .get("digest")
        .and_then(|d| d.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| crate::update_chain::is_sha256(h))
        .map(|h| h.to_ascii_lowercase());
    Ok(Some(Asset { name: name.to_string(), size, url, digest }))
}

/// Read a release description and pick `os`'s file from it. A list of
/// releases gives the first usable one ([`crate::ps2_release::releases_in`]).
pub fn parse_release(body: &str, source: &str, os: Os) -> Result<Release> {
    crate::ps2_release::pick_release(body, "The launcher's", |v| release_from(v, source, os))
}

fn release_from(v: &serde_json::Value, source: &str, os: Os) -> Result<Release> {
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .filter(|t| crate::texture_downloader::usable_tag(t) && crate::texture_downloader::usable_tag(version_of_tag(t)))
        .ok_or_else(|| refused("The launcher's newest release has no usable tag."))?
        .to_string();
    let version = version_of_tag(&tag).to_string();
    let wanted = asset_name(os, &version);
    let program = asset_from(v, source, &tag, &wanted)?
        .ok_or_else(|| refused(format!("The launcher's release {tag} has no {wanted}.")))?;
    let sums = asset_from(v, source, &tag, SUMS_ASSET)?
        .ok_or_else(|| refused(format!("The launcher's release {tag} has no {SUMS_ASSET}, so {wanted} could not be checked.")))?;
    Ok(Release { tag, version, os, program, sums })
}

/// Ask the source for the newest release.
pub fn latest(http: &dyn Http, source: &str, os: Os) -> Result<Release> {
    let reply = http.get_text(source)?;
    if reply.status == 404 {
        return Err(refused("The launcher has no published release yet."));
    }
    if !reply.is_success() {
        return Err(refused(format!("The release source answered {} when asked for the launcher's newest release.", reply.status)));
    }
    parse_release(&reply.body, source, os)
}

/// Whether `candidate` is newer than `current`. A version either side cannot
/// read is never newer, so a test or odd build is never offered an update.
pub fn newer(candidate: &str, current: &str) -> bool {
    compare_versions(candidate, current) == Some(std::cmp::Ordering::Greater)
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// This build's version.
    pub current: String,
    /// The newest release, when it could be read.
    pub latest: Option<Release>,
    /// A newer release this system can use: the update to offer.
    pub offer: bool,
    /// Why there is nothing to offer, in words, when it is not simply "up to date".
    pub note: Option<String>,
}

/// Look for a newer launcher. Never an error.
pub fn check(http: &dyn Http, source: &str, os: Os, current: &str) -> Check {
    match latest(http, source, os) {
        Ok(r) => {
            let offer = newer(&r.version, current);
            Check { current: current.to_string(), latest: Some(r), offer, note: None }
        }
        Err(e) => Check { current: current.to_string(), latest: None, offer: false, note: Some(e.to_string()) },
    }
}

fn sha256_bytes(bytes: &[u8]) -> String {
    hex::encode(<sha2::Sha256 as sha2::Digest>::digest(bytes))
}

/// Download `release`'s file into `dir` and check it. Returns the checked
/// file. A file that fails any check is deleted.
pub fn download(http: &dyn Http, release: &Release, dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let sums_path = dir.join(format!(".mdl-update-sums-{nonce}"));
    let part = dir.join(format!(".mdl-update-{}-{nonce}.part", release.version));
    struct Gone<'a>(&'a Path);
    impl Drop for Gone<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0);
        }
    }
    let _sums_gone = Gone(&sums_path);
    let _part_gone = Gone(&part);

    let s = &release.sums;
    let got = http.get_to_file_capped(&s.url, &sums_path, s.size.min(SUMS_MAX))?;
    if got != s.size {
        return Err(refused(format!("{} was {got} bytes, but the release says {} bytes. Nothing was changed.", s.name, s.size)));
    }
    let sums_bytes = std::fs::read(&sums_path).map_err(io(&sums_path))?;
    if s.digest.as_ref().is_some_and(|d| *d != sha256_bytes(&sums_bytes)) {
        return Err(refused(format!("{} does not match GitHub's digest for it. Nothing was changed.", s.name)));
    }
    let sums = String::from_utf8(sums_bytes).map_err(|_| refused(format!("{} is not text. Nothing was changed.", s.name)))?;
    let p = &release.program;
    let want = sum_for(&sums, &p.name)?;
    if p.digest.as_ref().is_some_and(|d| *d != want) {
        return Err(refused(format!("{} and GitHub's digest disagree about {}. Nothing was changed.", SUMS_ASSET, p.name)));
    }
    if p.size > PROGRAM_MAX {
        return Err(refused(format!("The release says {} is {} bytes, more than a launcher can be. Nothing was changed.", p.name, p.size)));
    }
    let got = http.get_to_file_capped(&p.url, &part, p.size)?;
    if got != p.size {
        return Err(refused(format!("{} was {got} bytes, but the release says {} bytes. Nothing was changed.", p.name, p.size)));
    }
    let have = crate::texture_downloader::sha256_file(&part)?;
    if have != want {
        return Err(refused(format!("{} does not match its {} line. Nothing was changed.", p.name, SUMS_ASSET)));
    }
    let done = dir.join(&p.name);
    std::fs::rename(&part, &done).map_err(io(&done))?;
    Ok(done)
}

/// The folder a Windows launcher was installed into by its installer: the
/// program's own folder, when the installer's `unins000.exe` is beside it.
pub fn installed_windows_dir(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    dir.join("unins000.exe").is_file().then(|| dir.to_path_buf())
}

/// The AppImage this launcher runs from: the `APPIMAGE` the AppImage runtime
/// sets, when it names an existing file.
pub fn running_appimage(env_value: Option<&str>) -> Option<PathBuf> {
    let p = PathBuf::from(env_value.filter(|v| !v.trim().is_empty())?);
    (p.is_absolute() && p.is_file()).then_some(p)
}

/// Why this launcher cannot update itself, when it cannot. `None` when it can.
pub fn cannot_replace_itself(os: Os, exe: &Path, appimage_env: Option<&str>) -> Option<String> {
    let able = match os {
        Os::Windows => installed_windows_dir(exe).is_some(),
        Os::Linux => running_appimage(appimage_env).is_some(),
    };
    (!able).then(|| {
        format!(
            "This launcher was not installed from a release {}, so it cannot replace itself. Download the new version from {RELEASES_PAGE}.",
            match os {
                Os::Windows => "installer",
                Os::Linux => "AppImage",
            }
        )
    })
}

/// The installer's arguments: [`WINDOWS_SWITCHES`], then `/DIR=` the folder
/// the running launcher is in, when it is known. Without `/DIR` the update
/// would go to the default folder and leave a copy the player installed
/// elsewhere as it was.
pub fn windows_installer_args(install_dir: Option<&Path>) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = WINDOWS_SWITCHES.iter().map(|a| (*a).into()).collect();
    if let Some(dir) = install_dir {
        let mut d = std::ffi::OsString::from("/DIR=");
        d.push(dir.as_os_str());
        args.push(d);
    }
    args
}

/// The folder the running launcher program is in: where the update goes.
pub fn running_program_folder() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Windows: start the checked installer silently, for `install_dir`. The
/// caller exits next so the installer can replace the program.
pub fn apply_windows(installer: &Path, install_dir: Option<&Path>) -> Result<()> {
    std::process::Command::new(installer)
        .args(windows_installer_args(install_dir))
        .spawn()
        .map(|_| ())
        .map_err(|e| refused(format!("The installer {} could not be started: {e}", installer.display())))
}

/// Linux: put the checked AppImage `new` in place of `current`, by rename,
/// so `new` must be on the same file system (see [`update_appimage`], which
/// downloads into a folder beside `current`). The old file is kept as
/// `<current>.previous`, replacing an older one. If the second rename fails,
/// the first is undone. Returns the path the new launcher runs from
/// (`current`).
pub fn apply_appimage(new: &Path, current: &Path) -> Result<PathBuf> {
    if new == current {
        return Err(refused(format!("{} is already the running AppImage. Nothing was changed.", new.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).map_err(io(new))?;
    }
    let mut previous = current.as_os_str().to_owned();
    previous.push(".previous");
    let previous = PathBuf::from(previous);
    std::fs::rename(current, &previous).map_err(io(current))?;
    if let Err(e) = std::fs::rename(new, current) {
        let _ = std::fs::rename(&previous, current);
        return Err(io(current)(e));
    }
    Ok(current.to_path_buf())
}

/// The folder beside the running AppImage a new one is downloaded into, so
/// the swap is a rename on one file system and never touches the running
/// file's name before it is checked.
pub const APPIMAGE_DOWNLOAD_DIR: &str = ".mdl-launcher-update";

/// Linux: download and check `release`'s AppImage, then put it in place of
/// `current`. The download folder is removed afterwards.
pub fn update_appimage(http: &dyn Http, release: &Release, current: &Path) -> Result<PathBuf> {
    let dir = current
        .parent()
        .ok_or_else(|| refused(format!("{} has no folder. Nothing was changed.", current.display())))?
        .join(APPIMAGE_DOWNLOAD_DIR);
    let result = download(http, release, &dir).and_then(|new| apply_appimage(&new, current));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Windows: download and check `release`'s installer into
/// `<data root>/downloads/launcher`, then start it for the folder this
/// launcher runs from ([`running_program_folder`]). The caller exits next.
pub fn update_windows(http: &dyn Http, release: &Release, data_root: &Path) -> Result<PathBuf> {
    let installer = download(http, release, &data_root.join("downloads").join("launcher"))?;
    apply_windows(&installer, running_program_folder().as_deref())?;
    Ok(installer)
}

/// What [`RECORD_FILE`] remembers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The last version applied automatically.
    pub auto_applied: Option<String>,
}

pub fn record_path(data_root: &Path) -> PathBuf {
    data_root.join(RECORD_FILE)
}

pub fn read_record(data_root: &Path) -> Record {
    std::fs::read(record_path(data_root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn write_record(data_root: &Path, record: &Record) -> Result<()> {
    let path = record_path(data_root);
    let body = serde_json::to_vec_pretty(record).map_err(|e| refused(e.to_string()))?;
    std::fs::write(&path, body).map_err(io(&path))
}

/// Whether `version` should be applied automatically now: it is newer than
/// this build and was not applied automatically before. A version applied
/// once that is still not running failed somewhere; asking again is better
/// than starting the installer at every start.
pub fn auto_due(record: &Record, version: &str, current: &str) -> bool {
    newer(version, current) && record.auto_applied.as_deref() != Some(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::fake::FakeHttp;

    const SRC: &str = "http://127.0.0.1:9/releases/latest";

    fn release_json(tag: &str, files: &[(&str, &[u8])], origin: &str) -> String {
        let assets: Vec<_> = files
            .iter()
            .map(|(n, b)| {
                serde_json::json!({ "name": n, "size": b.len(), "browser_download_url": format!("{origin}/{tag}/{n}") })
            })
            .collect();
        serde_json::json!({ "tag_name": tag, "assets": assets }).to_string()
    }

    fn served(tag: &str, version: &str, program: &[u8], sums_for: Option<&[u8]>) -> FakeHttp {
        let origin = "http://127.0.0.1:9/dl";
        let name = asset_name(Os::Linux, version);
        let sums = format!("{}  {}\n", sha256_bytes(sums_for.unwrap_or(program)), name);
        let body = release_json(tag, &[(&name, program), (SUMS_ASSET, sums.as_bytes())], origin);
        FakeHttp::default()
            .reply(SRC, 200, body)
            .reply(&format!("{origin}/{tag}/{name}"), 200, program)
            .reply(&format!("{origin}/{tag}/{SUMS_ASSET}"), 200, sums)
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "mdl-launcher-update-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_windows_installer_is_told_the_folder_the_launcher_runs_from() {
        let none: Vec<String> = windows_installer_args(None).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(none, WINDOWS_SWITCHES.to_vec());
        let dir = Path::new("D:/Games/Madden Launcher");
        let args: Vec<String> = windows_installer_args(Some(dir)).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(&args[..WINDOWS_SWITCHES.len()], &WINDOWS_SWITCHES[..]);
        assert_eq!(args.last().unwrap(), "/DIR=D:/Games/Madden Launcher", "one argument, spaces kept: {args:?}");
        assert_eq!(args.len(), WINDOWS_SWITCHES.len() + 1);
    }

    #[test]
    fn asset_names_have_no_spaces() {
        assert_eq!(asset_name(Os::Windows, "1.2.0"), "Madden-09-Deluxe-Launcher-Setup-1.2.0.exe");
        assert_eq!(asset_name(Os::Linux, "1.2.0"), "Madden-09-Deluxe-Launcher-1.2.0-x86_64.AppImage");
        assert!(!asset_name(Os::Windows, "1").contains(' '));
    }

    #[test]
    fn a_newer_release_is_offered_and_an_equal_or_odd_one_is_not() {
        let http = served("v1.1.0", "1.1.0", b"new", None);
        let c = check(&http, SRC, Os::Linux, "1.0.0");
        assert!(c.offer, "{c:?}");
        assert_eq!(c.latest.unwrap().version, "1.1.0");
        assert!(!check(&http, SRC, Os::Linux, "1.1.0").offer);
        assert!(!check(&http, SRC, Os::Linux, "1.2.0").offer);
        assert!(!check(&http, SRC, Os::Linux, "0.9.0-test").offer, "an unreadable current version is never offered one");
    }

    #[test]
    fn a_release_marked_pre_release_is_still_found_until_a_full_one_exists() {
        let origin = "http://127.0.0.1:9/dl";
        let entry = |tag: &str, pre: bool, draft: bool| {
            let v = version_of_tag(tag).to_string();
            let name = asset_name(Os::Linux, &v);
            serde_json::json!({ "tag_name": tag, "prerelease": pre, "draft": draft, "assets": [
                { "name": name, "size": 1, "browser_download_url": format!("{origin}/{tag}/{name}") },
                { "name": SUMS_ASSET, "size": 1, "browser_download_url": format!("{origin}/{tag}/{SUMS_ASSET}") } ] })
        };
        let only_pre = serde_json::json!([entry("v1.0.1", true, false), entry("v1.0.0", true, false)]).to_string();
        assert_eq!(parse_release(&only_pre, SRC, Os::Linux).unwrap().version, "1.0.1");
        // GitHub lists by creation date: a full release wins over a newer pre-release, and order is by version.
        let mixed = serde_json::json!([entry("v1.2.0", true, false), entry("v1.0.0", false, false), entry("v1.1.0", false, false)]).to_string();
        assert_eq!(parse_release(&mixed, SRC, Os::Linux).unwrap().version, "1.1.0");
        let draft = serde_json::json!([entry("v2.0.0", false, true), entry("v1.0.0", false, false)]).to_string();
        assert_eq!(parse_release(&draft, SRC, Os::Linux).unwrap().version, "1.0.0");
        assert!(parse_release("[]", SRC, Os::Linux).unwrap_err().to_string().contains("none is published"));
    }

    #[test]
    fn an_unreachable_source_is_a_note_not_an_error() {
        let c = check(&FakeHttp::default(), SRC, Os::Linux, "1.0.0");
        assert!(!c.offer);
        assert!(c.latest.is_none());
        assert!(c.note.is_some());
    }

    #[test]
    fn a_release_without_sums_or_without_this_systems_file_is_refused() {
        let origin = "http://127.0.0.1:9/dl";
        let name = asset_name(Os::Linux, "1.1.0");
        let no_sums = release_json("v1.1.0", &[(&name, b"x")], origin);
        assert!(parse_release(&no_sums, SRC, Os::Linux).unwrap_err().to_string().contains(SUMS_ASSET));
        let only_linux = release_json("v1.1.0", &[(&name, b"x"), (SUMS_ASSET, b"y")], origin);
        assert!(parse_release(&only_linux, SRC, Os::Windows).is_err());
    }

    #[test]
    fn a_download_from_another_origin_is_refused() {
        let body = release_json(
            "v1.1.0",
            &[(&asset_name(Os::Linux, "1.1.0"), b"x"), (SUMS_ASSET, b"y")],
            "http://198.51.100.7/dl",
        );
        assert!(parse_release(&body, SRC, Os::Linux).unwrap_err().to_string().contains("not one of the launcher's own"));
        // From the default source, only the repo's own release downloads.
        let gh = release_json(
            "v1.1.0",
            &[(&asset_name(Os::Linux, "1.1.0"), b"x"), (SUMS_ASSET, b"y")],
            "https://github.com/someone-else/madden-deluxe-launcher/releases/download",
        );
        assert!(parse_release(&gh, DEFAULT_SOURCE, Os::Linux).is_err());
        let ours = release_json(
            "v1.1.0",
            &[(&asset_name(Os::Linux, "1.1.0"), b"x"), (SUMS_ASSET, b"y")],
            "https://github.com/maddendeluxe/madden-deluxe-launcher/releases/download",
        );
        assert!(parse_release(&ours, DEFAULT_SOURCE, Os::Linux).is_ok());
    }

    #[test]
    fn a_checked_download_lands_and_a_wrong_one_leaves_nothing() {
        let dir = scratch("dl");
        let http = served("v1.1.0", "1.1.0", b"the new launcher", None);
        let r = latest(&http, SRC, Os::Linux).unwrap();
        let got = download(&http, &r, &dir).unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"the new launcher");

        let bad_dir = scratch("dl-bad");
        let bad = served("v1.1.0", "1.1.0", b"tampered bytes!!", Some(b"the new launcher"));
        let r = latest(&bad, SRC, Os::Linux).unwrap();
        let e = download(&bad, &r, &bad_dir).unwrap_err().to_string();
        assert!(e.contains("does not match"), "{e}");
        assert_eq!(std::fs::read_dir(&bad_dir).unwrap().count(), 0, "a refused download leaves nothing behind");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(bad_dir);
    }

    #[test]
    fn the_appimage_swap_keeps_the_previous_one() {
        let dir = scratch("swap");
        let current = dir.join("Madden-09-Deluxe-Launcher.AppImage");
        let new = dir.join("Madden-09-Deluxe-Launcher-1.1.0-x86_64.AppImage");
        std::fs::write(&current, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        let ran = apply_appimage(&new, &current).unwrap();
        assert_eq!(ran, current);
        assert_eq!(std::fs::read(&current).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("Madden-09-Deluxe-Launcher.AppImage.previous")).unwrap(), b"old");
        assert!(!new.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&current).unwrap().permissions().mode() & 0o777, 0o755);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_running_appimage_is_never_swapped_with_itself() {
        let a = scratch("swap-self");
        std::fs::write(a.join("cur"), b"old").unwrap();
        assert!(apply_appimage(&a.join("cur"), &a.join("cur")).is_err());
        assert_eq!(std::fs::read(a.join("cur")).unwrap(), b"old");
        assert!(!a.join("cur.previous").exists());
        let _ = std::fs::remove_dir_all(a);
    }

    #[test]
    fn update_appimage_replaces_the_file_and_cleans_up() {
        let dir = scratch("update");
        let current = dir.join(asset_name(Os::Linux, "1.1.0"));
        std::fs::write(&current, b"old").unwrap();
        let http = served("v1.1.0", "1.1.0", b"the new launcher", None);
        let r = latest(&http, SRC, Os::Linux).unwrap();
        update_appimage(&http, &r, &current).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"the new launcher");
        assert!(!dir.join(APPIMAGE_DOWNLOAD_DIR).exists());

        let bad = served("v1.2.0", "1.2.0", b"tampered", Some(b"the right bytes"));
        let r = latest(&bad, SRC, Os::Linux).unwrap();
        assert!(update_appimage(&bad, &r, &current).is_err());
        assert_eq!(std::fs::read(&current).unwrap(), b"the new launcher", "a refused update changes nothing");
        assert!(!dir.join(APPIMAGE_DOWNLOAD_DIR).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_an_installed_launcher_replaces_itself() {
        let dir = scratch("installed");
        let exe = dir.join("mdl-launcher.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert!(cannot_replace_itself(Os::Windows, &exe, None).unwrap().contains(RELEASES_PAGE));
        std::fs::write(dir.join("unins000.exe"), b"x").unwrap();
        assert!(cannot_replace_itself(Os::Windows, &exe, None).is_none());
        assert!(cannot_replace_itself(Os::Linux, &exe, None).is_some());
        assert!(cannot_replace_itself(Os::Linux, &exe, Some("relative.AppImage")).is_some());
        assert!(cannot_replace_itself(Os::Linux, &exe, Some(exe.to_str().unwrap())).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_automatic_update_is_tried_once_per_version() {
        let dir = scratch("record");
        let mut r = read_record(&dir);
        assert!(auto_due(&r, "1.1.0", "1.0.0"));
        r.auto_applied = Some("1.1.0".into());
        write_record(&dir, &r).unwrap();
        let r = read_record(&dir);
        assert!(!auto_due(&r, "1.1.0", "1.0.0"), "the same version is never applied automatically twice");
        assert!(auto_due(&r, "1.2.0", "1.0.0"));
        assert!(!auto_due(&r, "1.0.0", "1.0.0"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
