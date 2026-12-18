//! PenguinScreen2 from its own releases: find, download, verify and keep.
//!
//! The pattern is the texture downloader's ([`crate::texture_downloader`]),
//! with the rules this program needs:
//!
//! 1. read the newest release from a source (GitHub's API by default; any
//!    origin serving the same JSON for tests and mirrors), and pick this
//!    system's asset by its exact name ([`asset_name`]);
//! 2. on Linux, read the release's `DEPENDENCIES.md` and refuse before the
//!    big download when this machine's glibc is older than the floor it
//!    states;
//! 3. download `SHA256SUMS` and the asset (never more bytes than the release
//!    declares), and refuse the asset unless its size is the declared size
//!    and its sha256 is its `SHA256SUMS` line (and GitHub's own digest, when
//!    the release gives one);
//! 4. keep each version in its own folder, `<data>/runtimes/penguinscreen2/<version>/`:
//!    the AppImage on Linux, the Windows zip unpacked whole on Windows. The
//!    folder is built under a temporary name and takes its real name only
//!    when complete; a folder that exists already is never replaced;
//! 5. offer, never force: [`check`] says what is newer, [`install`] is a
//!    separate call, and which kept version runs is the player's choice
//!    ([`select`] checks it again and hands back the program to keep in
//!    Settings). The picker and a path the player types stay as the fallback.
//!
//! A version is removed only when the player asks ([`remove`]), and never the
//! one in use or one that is running.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::net::Http;
use crate::{Error, Result};

/// The newest release of PenguinScreen2, as GitHub's API describes it.
pub const DEFAULT_SOURCE: &str = "https://api.github.com/repos/PenguinVRLab/PenguinScreen2/releases?per_page=30";

/// Where PenguinScreen2's own release files are downloaded from when the
/// source is [`DEFAULT_SOURCE`]. An address anywhere else is refused.
pub const DEFAULT_DOWNLOAD_PREFIX: &str = "https://github.com/PenguinVRLab/PenguinScreen2/releases/download/";

/// Set to another release source (an origin serving the same JSON): tests, a
/// mirror. The window and the command line read it; `--source` wins.
pub const SOURCE_ENV: &str = "MDL_PS2_RELEASE_SOURCE";

/// The checksum list every release carries.
pub const SUMS_ASSET: &str = "SHA256SUMS";

/// The AppImage's dependency statement, with its glibc floor (Linux).
pub const DEPENDENCIES_ASSET: &str = "DEPENDENCIES.md";

/// The record in each kept version's folder.
pub const RECORD_FILE: &str = "kept.json";

/// The program in the Windows zip.
pub const WINDOWS_PROGRAM: &str = "pscreen2-qt.exe";

/// Small files are never more than this.
const SMALL_MAX: u64 = 1 << 20;

/// Unpacked, a Windows release is never more than this (a guard against a
/// zip that expands without end).
const UNPACKED_MAX: u64 = 8 << 30;

/// Which system's asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Linux,
    Windows,
}

impl Os {
    /// This system, when PenguinScreen2 releases a build for it.
    pub fn this() -> Option<Os> {
        if cfg!(windows) {
            Some(Os::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Os::Linux)
        } else {
            None
        }
    }
}

/// The asset name patterns, `{version}` standing for the release version.
/// Linux: the AppImage's release name. Windows: the name PenguinScreen2's
/// one-program build already produces (`PenguinScreen2-1.0rc4-windows-x64.zip`,
/// unpacking to one folder that holds the program). Both are kept in this one
/// place, and each can be changed without a rebuild through
/// [`LINUX_ASSET_ENV`] / [`WINDOWS_ASSET_ENV`].
pub const LINUX_ASSET_PATTERN: &str = "PenguinScreen2-{version}-x86_64.AppImage";
pub const WINDOWS_ASSET_PATTERN: &str = "PenguinScreen2-{version}-windows-x64.zip";
pub const LINUX_ASSET_ENV: &str = "MDL_PS2_LINUX_ASSET";
pub const WINDOWS_ASSET_ENV: &str = "MDL_PS2_WINDOWS_ASSET";

/// The release asset for `os`, by its exact name: the pattern (or the
/// environment's, when it holds `{version}`) with the version put in.
pub fn asset_name(os: Os, version: &str) -> String {
    let (env, pattern) = match os {
        Os::Linux => (LINUX_ASSET_ENV, LINUX_ASSET_PATTERN),
        Os::Windows => (WINDOWS_ASSET_ENV, WINDOWS_ASSET_PATTERN),
    };
    let given = std::env::var(env).ok().filter(|p| p.contains("{version}") && !p.contains(['/', '\\']));
    given.as_deref().unwrap_or(pattern).replace("{version}", version)
}

/// The VR-only Windows program of the older two-zip layout. A zip holding
/// only it is refused: the launcher runs the one-program build.
pub const WINDOWS_VR_ONLY_PROGRAM: &str = "pscreen2-qt-vr.exe";

/// Who signs every Windows binary in a release (Microsoft Artifact Signing,
/// 2026-12-10). The certificates live about three days, so no thumbprint is
/// ever pinned: the system's trust verdict and this subject are checked.
pub const WINDOWS_SIGNER_CN: &str = "Patrick Carey";

/// The Microsoft Visual C++ runtime a Windows release carries beside
/// `pscreen2-qt.exe` (1.0rc4, 2026-12-15: 5 of its 44 binaries). Microsoft
/// signs these itself, so they never carry [`WINDOWS_SIGNER_CN`]. Each is
/// accepted only under exactly this name, in the program's own folder, with a
/// `Valid` verdict, a CN in [`MICROSOFT_RUNTIME_SIGNERS`] and the O
/// [`MICROSOFT_ORGANIZATION`]. Any other file signed by Microsoft is refused
/// like any other stranger's.
pub const MICROSOFT_RUNTIME_FILES: [&str; 5] =
    ["msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// The CNs Microsoft signs [`MICROSOFT_RUNTIME_FILES`] with (rc4: msvcp140,
/// vcruntime140 and vcruntime140_1 by the first; msvcp140_1 and msvcp140_2 by
/// the second).
pub const MICROSOFT_RUNTIME_SIGNERS: [&str; 2] = ["Microsoft Windows", "Microsoft Windows Software Compatibility Publisher"];

/// The O of every subject in [`MICROSOFT_RUNTIME_SIGNERS`].
pub const MICROSOFT_ORGANIZATION: &str = "Microsoft Corporation";

/// The version a release tag names: the tag without a leading `v`
/// (`v1.0-rc2` -> `1.0-rc2`).
pub fn version_of_tag(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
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

/// A release, with this system's asset picked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub os: Os,
    pub program: Asset,
    pub sums: Asset,
    /// Linux only; `None` on Windows.
    pub dependencies: Option<Asset>,
}

/// One kept version, as its record says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub version: String,
    pub tag: String,
    pub os: Os,
    /// The release file it came from, and that file's sha256 (its
    /// `SHA256SUMS` line).
    pub asset: String,
    pub asset_sha256: String,
    /// The program the player starts: the AppImage, or `pscreen2-qt.exe`.
    pub program: PathBuf,
    /// Checked again before it is chosen.
    pub program_sha256: String,
    /// The version the program's own metainfo states, when it can be read.
    #[serde(default)]
    pub stamp: Option<String>,
}

/// What [`check`] found. Never an error: an unreachable source is a state,
/// and the kept versions still play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// The newest release with an asset for this system.
    pub latest: Option<Release>,
    /// Why there is no `latest`, in words, when there is none.
    pub note: Option<String>,
    pub kept: Vec<Kept>,
    /// The kept version the player's chosen program is, if it is one.
    pub in_use: Option<String>,
    /// A release newer than every kept version, not yet kept: the update to
    /// offer.
    pub offer: bool,
}

fn refused(message: impl Into<String>) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into()))
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io { path: path.to_path_buf(), source }
}

/// The folder every kept version lives in.
pub fn root(data_root: &Path) -> PathBuf {
    data_root.join("runtimes").join("penguinscreen2")
}

/// The release source: `given`, else [`SOURCE_ENV`], else [`DEFAULT_SOURCE`].
pub fn source(given: Option<&str>) -> String {
    given
        .map(str::to_string)
        .or_else(|| std::env::var(SOURCE_ENV).ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_SOURCE.to_string())
}

/// Whether `url` may be downloaded for `name` of release `tag` read from
/// `source`. From the default source: only PenguinScreen2's own release
/// downloads, `<prefix><tag>/<name>`. From another source: the same scheme,
/// host and port as the source, a path ending in `/<name>`, no user, query or
/// fragment; plain `http` only on the loopback host (a local test origin).
fn allowed_url(source: &str, url: &str, tag: &str, name: &str) -> Option<String> {
    release_url_allowed(DEFAULT_SOURCE, DEFAULT_DOWNLOAD_PREFIX, source, url, tag, name)
}

/// [`allowed_url`] for any GitHub repo's releases: from `default_source`, only
/// `<default_prefix><tag>/<name>` on github.com over https; from another
/// source, the same origin as that source (plain http only on loopback).
/// The launcher's own self-update ([`crate::launcher_update`]) uses it too.
pub(crate) fn release_url_allowed(
    default_source: &str,
    default_prefix: &str,
    source: &str,
    url: &str,
    tag: &str,
    name: &str,
) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
        return None;
    }
    if source == default_source {
        if u.scheme() != "https" || u.host_str() != Some("github.com") || u.port().is_some() {
            return None;
        }
        let prefix = url::Url::parse(default_prefix).ok()?;
        let rest = u.path().strip_prefix(prefix.path())?;
        return (rest == format!("{tag}/{name}")).then(|| u.as_str().to_string());
    }
    let s = url::Url::parse(source).ok()?;
    let loopback = matches!(u.host_str(), Some("127.0.0.1") | Some("localhost") | Some("[::1]"));
    let scheme_ok = u.scheme() == "https" || (u.scheme() == "http" && loopback);
    let same = u.scheme() == s.scheme() && u.host_str() == s.host_str() && u.port_or_known_default() == s.port_or_known_default();
    let last = u.path_segments().and_then(|mut p| p.next_back()).unwrap_or("");
    (scheme_ok && same && last == name && !u.path().split('/').any(|p| p == ".." || p == "."))
        .then(|| u.as_str().to_string())
}

fn asset_from(v: &serde_json::Value, source: &str, tag: &str, name: &str) -> Result<Option<Asset>> {
    let assets = v.get("assets").and_then(|a| a.as_array()).cloned().unwrap_or_default();
    let Some(found) = assets.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name)) else {
        return Ok(None);
    };
    let size = found
        .get("size")
        .and_then(|s| s.as_u64())
        .ok_or_else(|| refused(format!("PenguinScreen2's release {tag} gives no size for {name}.")))?;
    let given = found.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or("");
    let url = allowed_url(source, given, tag, name).ok_or_else(|| {
        refused(format!(
            "The address of {name} ({given:?}) is not one of PenguinScreen2's own release downloads. Nothing was downloaded."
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

/// The releases a source's reply holds, the one to use first.
///
/// GitHub's `releases/latest` leaves out every release marked pre-release, and
/// PenguinScreen2's release candidates are marked that way (2026-12-16: its
/// one public release, `v1.0-rc2`, is a pre-release, so `releases/latest`
/// answers 404). So the default source is the release LIST, and the order
/// here is the rule: full releases first, newest version first; then
/// pre-releases, newest version first. Drafts are never used. Within a group,
/// a tag whose version cannot be compared comes last, in the list's own
/// order. The caller takes the first release that has its system's files, so
/// a pre-release is used only until a full release carries them.
///
/// A reply that is one release (a JSON object: `releases/latest`, a tag's own
/// address, a test origin) is that release.
pub(crate) fn releases_in(body: &str, whose: &str) -> Result<Vec<serde_json::Value>> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| refused(format!("{whose} release description could not be read: {e}")))?;
    let list = match v {
        serde_json::Value::Array(list) => list,
        one => return Ok(vec![one]),
    };
    let flag = |r: &serde_json::Value, key: &str| r.get(key).and_then(|d| d.as_bool()) == Some(true);
    let version = |r: &serde_json::Value| r.get("tag_name").and_then(|t| t.as_str()).map(|t| version_of_tag(t).to_string());
    let ordered = |group: Vec<serde_json::Value>| {
        let (mut known, unknown): (Vec<_>, Vec<_>) =
            group.into_iter().partition(|r| version(r).is_some_and(|v| compare_versions(&v, &v).is_some()));
        known.sort_by(|a, b| {
            let (a, b) = (version(a).unwrap_or_default(), version(b).unwrap_or_default());
            compare_versions(&b, &a).unwrap_or(std::cmp::Ordering::Equal)
        });
        known.into_iter().chain(unknown)
    };
    let (pre, full): (Vec<_>, Vec<_>) = list.into_iter().filter(|r| !flag(r, "draft")).partition(|r| flag(r, "prerelease"));
    Ok(ordered(full).chain(ordered(pre)).collect())
}

/// The first of `body`'s releases ([`releases_in`]) that `parse` accepts. With
/// none, the reason the first choice was not usable.
pub(crate) fn pick_release<T>(body: &str, whose: &str, parse: impl Fn(&serde_json::Value) -> Result<T>) -> Result<T> {
    let mut first: Option<Error> = None;
    for v in releases_in(body, whose)? {
        match parse(&v) {
            Ok(found) => return Ok(found),
            Err(e) => {
                first.get_or_insert(e);
            }
        }
    }
    Err(first.unwrap_or_else(|| refused(format!("{whose} releases: none is published yet."))))
}

/// Read a release description and pick `os`'s files from it. A list of
/// releases gives the first usable one ([`releases_in`]).
pub fn parse_release(body: &str, source: &str, os: Os) -> Result<Release> {
    pick_release(body, "PenguinScreen2's", |v| release_from(v, source, os))
}

fn release_from(v: &serde_json::Value, source: &str, os: Os) -> Result<Release> {
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .filter(|t| crate::texture_downloader::usable_tag(t) && crate::texture_downloader::usable_tag(version_of_tag(t)))
        .ok_or_else(|| refused("PenguinScreen2's newest release has no usable tag."))?
        .to_string();
    let version = version_of_tag(&tag).to_string();
    let wanted = asset_name(os, &version);
    let program = asset_from(v, source, &tag, &wanted)?
        .ok_or_else(|| refused(format!("PenguinScreen2's release {tag} has no {wanted}. Nothing was downloaded.")))?;
    let sums = asset_from(v, source, &tag, SUMS_ASSET)?.ok_or_else(|| {
        refused(format!("PenguinScreen2's release {tag} has no {SUMS_ASSET}, so {wanted} could not be checked. Nothing was downloaded."))
    })?;
    let dependencies = match os {
        Os::Linux => Some(asset_from(v, source, &tag, DEPENDENCIES_ASSET)?.ok_or_else(|| {
            refused(format!(
                "PenguinScreen2's release {tag} has no {DEPENDENCIES_ASSET}, so the oldest system it runs on is not known. Nothing was downloaded."
            ))
        })?),
        Os::Windows => None,
    };
    Ok(Release { tag, version, os, program, sums, dependencies })
}

/// Ask the source for the newest release.
pub fn latest(http: &dyn Http, source: &str, os: Os) -> Result<Release> {
    let reply = http.get_text(source)?;
    if reply.status == 404 {
        return Err(refused("PenguinScreen2 has no published release yet."));
    }
    if !reply.is_success() {
        return Err(refused(format!("The release source answered {} when asked for PenguinScreen2's newest release.", reply.status)));
    }
    parse_release(&reply.body, source, os)
}

/// The sha256 a `SHA256SUMS` text gives `name` (`<hex>  <name>` or
/// `<hex> *<name>`). Two different lines for one name are refused.
pub fn sum_for(sums: &str, name: &str) -> Result<String> {
    let mut found: Option<String> = None;
    for line in sums.lines() {
        let line = line.trim_end_matches('\r');
        let Some((hex, rest)) = line.split_once(char::is_whitespace) else { continue };
        let file = rest.trim_start().trim_start_matches('*');
        if file != name {
            continue;
        }
        if !crate::update_chain::is_sha256(hex) {
            return Err(refused(format!("{SUMS_ASSET} lists {name} without a valid sha256.")));
        }
        let hex = hex.to_ascii_lowercase();
        if found.as_ref().is_some_and(|f| *f != hex) {
            return Err(refused(format!("{SUMS_ASSET} lists {name} twice, with different sha256s.")));
        }
        found = Some(hex);
    }
    found.ok_or_else(|| refused(format!("{SUMS_ASSET} does not list {name}, so it could not be checked. Nothing was installed.")))
}

/// The glibc floor a `DEPENDENCIES.md` states. The release's file (written by
/// its `appimage-deps` step) names glibc twice: the build machine's
/// (`Built against: ubuntu 22.04, glibc 2.35`) and, under "Minimum C library",
/// the floor measured from the files (`glibc 2.35 or newer`). The two can
/// differ, so a `glibc <major>.<minor>` followed by "or newer" wins; without
/// one, the first `glibc <major>.<minor>` (up to a dozen other characters
/// between, e.g. `glibc >= 2.35`).
pub fn glibc_floor(text: &str) -> Option<(u32, u32)> {
    let lower = text.to_ascii_lowercase();
    let mut first = None;
    let mut from = 0;
    while let Some(at) = lower[from..].find("glibc") {
        let start = from + at + 5;
        let tail: String = lower[start..].chars().take(24).collect();
        let skip = tail.find(|c: char| c.is_ascii_digit());
        if let Some(skip) = skip.filter(|s| *s <= 12) {
            let num: String = tail[skip..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let mut parts = num.split('.');
            if let (Some(a), Some(b)) = (parts.next().and_then(|a| a.parse().ok()), parts.next().and_then(|b| b.parse().ok())) {
                let after: String = lower[start..].chars().skip(skip + num.chars().count()).take(12).collect();
                if after.trim_start().starts_with("or newer") {
                    return Some((a, b));
                }
                first.get_or_insert((a, b));
            }
        }
        from = start;
    }
    first
}

/// This machine's glibc, `(major, minor)`, as `getconf GNU_LIBC_VERSION`
/// states it (`glibc 2.35`). `None` on a system without glibc, or when it
/// cannot be read (the crate allows no `unsafe`, so glibc's own
/// `gnu_get_libc_version` is not called).
pub fn local_glibc() -> Option<(u32, u32)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mut getconf = std::process::Command::new(crate::child_env::system_program("getconf"));
    crate::child_env::apply(&mut getconf);
    let out = getconf.arg("GNU_LIBC_VERSION").output().ok()?;
    if !out.status.success() {
        return None;
    }
    glibc_floor(&String::from_utf8_lossy(&out.stdout))
}

/// Refuse when `have` is older than `floor`, or unknown.
pub fn check_glibc(floor: (u32, u32), have: Option<(u32, u32)>) -> Result<()> {
    match have {
        Some(h) if h >= floor => Ok(()),
        Some(h) => Err(refused(format!(
            "This PenguinScreen2 needs glibc {}.{} or newer, and this computer has {}.{}. Nothing was downloaded; \
             the version you have keeps working.",
            floor.0, floor.1, h.0, h.1
        ))),
        None => Err(refused(format!(
            "This PenguinScreen2 needs glibc {}.{} or newer, and this computer's glibc could not be read. Nothing was downloaded.",
            floor.0, floor.1
        ))),
    }
}

/// The order of two release versions (`1.0`, `1.0.1`, `1.0-rc2`, `1.0rc3`):
/// numbers first, then a release before its own release candidates
/// (`1.0` > `1.0-rc9`). `None` when either is not of that form.
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    fn key(v: &str) -> Option<(Vec<u64>, u64)> {
        let v = v.trim();
        let (num, rc) = match v.find("rc") {
            Some(at) => (v[..at].trim_end_matches(['-', '.', '_']), Some(&v[at + 2..])),
            None => (v, None),
        };
        let nums: Option<Vec<u64>> = num.split('.').map(|p| p.parse().ok()).collect();
        let nums = nums.filter(|n| !n.is_empty())?;
        let rc = match rc {
            None => u64::MAX,
            Some(r) => r.parse().ok()?,
        };
        Some((nums, rc))
    }
    let (mut a, b) = (key(a)?, key(b)?);
    let mut bn = b.0.clone();
    let len = a.0.len().max(bn.len());
    a.0.resize(len, 0);
    bn.resize(len, 0);
    Some((a.0, a.1).cmp(&(bn, b.1)))
}

/// The kept versions, by their records. A folder whose record is missing or
/// unreadable is not listed (and never removed by this module).
pub fn kept(root: &Path) -> Vec<Kept> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else { return out };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        if let Some(k) = read_record(&e.path()).filter(|k| k.version == name) {
            out.push(k);
        }
    }
    out.sort_by(|a, b| compare_versions(&a.version, &b.version).unwrap_or_else(|| a.version.cmp(&b.version)));
    out
}

fn read_record(folder: &Path) -> Option<Kept> {
    let text = std::fs::read_to_string(folder.join(RECORD_FILE)).ok()?;
    let mut k: Kept = serde_json::from_str(&text).ok()?;
    // The record names the program relative to its folder; anything that
    // climbs out of it is not this launcher's record.
    if k.program.is_absolute() || k.program.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    k.program = folder.join(&k.program);
    Some(k)
}

/// Check a kept version's program is still the file that was verified.
pub fn verify(k: &Kept) -> Result<()> {
    let now = crate::texture_downloader::sha256_file(&k.program)?;
    if now != k.program_sha256 {
        return Err(refused(format!(
            "PenguinScreen2 {} at {} is not the file the launcher checked (its sha256 changed). Install it again, or \
             choose another version.",
            k.version,
            k.program.display()
        )));
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// What is kept, what is newest, and whether to offer it. `in_use` is the
/// program in the player's Settings.
pub fn check(http: &dyn Http, source: &str, root: &Path, in_use: Option<&Path>, os: Os) -> Check {
    let kept = kept(root);
    let in_use_version = in_use.and_then(|p| kept.iter().find(|k| same_file(&k.program, p)).map(|k| k.version.clone()));
    let (latest, note) = match latest(http, source, os) {
        Ok(r) => (Some(r), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let offer = latest.as_ref().is_some_and(|r| {
        !kept.iter().any(|k| k.version == r.version)
            && kept.iter().all(|k| compare_versions(&r.version, &k.version) != Some(std::cmp::Ordering::Less))
    });
    Check { latest, note, kept, in_use: in_use_version, offer }
}

fn download_small(http: &dyn Http, asset: &Asset, to: &Path) -> Result<String> {
    let max = asset.size.min(SMALL_MAX);
    let got = http.get_to_file_capped(&asset.url, to, max)?;
    if got != asset.size {
        return Err(refused(format!("{} was {got} bytes, but the release says {} bytes. Nothing was installed.", asset.name, asset.size)));
    }
    let bytes = std::fs::read(to).map_err(io(to))?;
    if let Some(d) = &asset.digest {
        if hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes)) != *d {
            return Err(refused(format!("{} does not match GitHub's digest for it. Nothing was installed.", asset.name)));
        }
    }
    String::from_utf8(bytes).map_err(|_| refused(format!("{} is not text. Nothing was installed.", asset.name)))
}

/// Download, check and keep `release` in its own folder under `root`. The
/// kept versions are never touched, and nothing is selected: the caller
/// offers the new version to the player. A version already kept, still
/// matching its record, is returned as it is.
pub fn install(http: &dyn Http, root: &Path, release: &Release) -> Result<Kept> {
    install_checked(http, root, release, local_glibc(), &authenticode_check)
}

/// [`install`] with the machine's glibc given and the system's signature
/// check (tests).
pub fn install_with(http: &dyn Http, root: &Path, release: &Release, glibc: Option<(u32, u32)>) -> Result<Kept> {
    install_checked(http, root, release, glibc, &authenticode_check)
}

/// [`install`] with the glibc and the Windows signature check given. The
/// check is run on the unpacked folder of a Windows release on Windows, after
/// the zip's sha256 and the unpack, before the folder takes its name.
pub fn install_checked(
    http: &dyn Http,
    root: &Path,
    release: &Release,
    glibc: Option<(u32, u32)>,
    signature: &dyn Fn(&Path) -> Result<()>,
) -> Result<Kept> {
    if !crate::texture_downloader::usable_tag(&release.version) {
        return Err(refused(format!("PenguinScreen2's release version {:?} cannot name a folder. Nothing was downloaded.", release.version)));
    }
    std::fs::create_dir_all(root).map_err(io(root))?;
    let folder = root.join(&release.version);
    if std::fs::symlink_metadata(&folder).is_ok() {
        return match read_record(&folder) {
            Some(k) if k.version == release.version && verify(&k).is_ok() => Ok(k),
            _ => Err(refused(format!(
                "{} already exists and is not a version this launcher kept intact. It was left untouched; move it aside to \
                 install this version again.",
                folder.display()
            ))),
        };
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let staging = root.join(format!(".staging-{}-{nonce}", release.version));
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    std::fs::create_dir(&staging).map_err(io(&staging))?;
    let _scratch = Scratch(staging.clone());

    // The small files first: the checksum list, and on Linux the floor, so a
    // machine that cannot run the release downloads nothing big.
    let sums = download_small(http, &release.sums, &staging.join(".sums"))?;
    let want = sum_for(&sums, &release.program.name)?;
    if release.program.digest.as_ref().is_some_and(|d| *d != want) {
        return Err(refused(format!(
            "{} and GitHub's own digest disagree about {}. Nothing was downloaded.",
            SUMS_ASSET, release.program.name
        )));
    }
    if let Some(dep) = &release.dependencies {
        let text = download_small(http, dep, &staging.join(".deps"))?;
        let floor = glibc_floor(&text).ok_or_else(|| {
            refused(format!("{DEPENDENCIES_ASSET} in release {} states no glibc version. Nothing was downloaded.", release.tag))
        })?;
        check_glibc(floor, glibc)?;
    }

    // The program, never more than declared, then its size and sha256.
    let part = staging.join(".download.part");
    let got = http.get_to_file_capped(&release.program.url, &part, release.program.size)?;
    if got != release.program.size {
        return Err(refused(format!(
            "The download of {} stopped at {got} of {} bytes. It was removed and nothing was installed; the version you \
             have keeps working.",
            release.program.name, release.program.size
        )));
    }
    let sha = crate::texture_downloader::sha256_file(&part)?;
    if sha != want {
        return Err(refused(format!(
            "{} does not match its {} line (got sha256 {sha}, expected {want}). It was removed and nothing was installed.",
            release.program.name, SUMS_ASSET
        )));
    }

    let program_rel = match release.os {
        Os::Linux => {
            let to = staging.join(&release.program.name);
            std::fs::rename(&part, &to).map_err(io(&to))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755)).map_err(io(&to))?;
            }
            PathBuf::from(&release.program.name)
        }
        Os::Windows => {
            let rel = unpack_windows(&part, &staging)?;
            std::fs::remove_file(&part).map_err(io(&part))?;
            if cfg!(windows) {
                signature(&staging)?;
            }
            rel
        }
    };
    let program = staging.join(&program_rel);
    // Every release is checked by its headers first, on any system and before
    // anything could run it: a Linux release must be an AppImage, a Windows
    // one a Windows program.
    match release.os {
        Os::Windows if !crate::appimage::is_pe_program(&program) => {
            return Err(refused(format!("{WINDOWS_PROGRAM} in {} is not a Windows program. Nothing was installed.", release.program.name)));
        }
        Os::Linux if !crate::appimage::is_appimage(&program) => {
            return Err(refused(format!("{} is not an AppImage. Nothing was installed.", release.program.name)));
        }
        _ => {}
    }
    // On its own system, also the same check the picker makes: it is
    // PenguinScreen2, it can run, it is not a portable copy.
    if Os::this() == Some(release.os) {
        crate::first_run_ps2::check_emulator(&program)?;
    }
    let program_sha256 = crate::texture_downloader::sha256_file(&program)?;
    let stamp = match crate::ps2_version::runtime_version(&program) {
        crate::ps2_version::RuntimeVersion::Release(v) => Some(v),
        // A dev build's stamp as its metainfo writes it, so the record keeps
        // the commit (it still counts by its base wherever a version counts).
        crate::ps2_version::RuntimeVersion::Dev { base, commit, dirty } => {
            Some(format!("{base}-dev.g{commit}{}", if dirty { "-dirty" } else { "" }))
        }
        crate::ps2_version::RuntimeVersion::Unknown(_) => None,
    };
    let record = Kept {
        version: release.version.clone(),
        tag: release.tag.clone(),
        os: release.os,
        asset: release.program.name.clone(),
        asset_sha256: sha,
        program: program_rel.clone(),
        program_sha256,
        stamp,
    };
    let text = serde_json::to_string_pretty(&record).map_err(|e| Error::PlainIo(std::io::Error::other(e.to_string())))?;
    let rec = staging.join(RECORD_FILE);
    let mut f = std::fs::File::create(&rec).map_err(io(&rec))?;
    f.write_all(text.as_bytes()).map_err(io(&rec))?;
    f.sync_all().map_err(io(&rec))?;
    drop(f);
    for leftover in [".sums", ".deps"] {
        let _ = std::fs::remove_file(staging.join(leftover));
    }
    // The real name only now, and only if nothing took it meanwhile.
    if std::fs::symlink_metadata(&folder).is_ok() {
        return Err(refused(format!("{} appeared while this version was installing. It was left untouched.", folder.display())));
    }
    std::fs::rename(&staging, &folder).map_err(io(&folder))?;
    Ok(Kept { program: folder.join(&program_rel), ..record })
}

/// Unpack a Windows release zip whole into `into`, and say where its one
/// `pscreen2-qt.exe` is (relative). Every entry must be a plain relative
/// path (no `..`, no drive, no root, no link); exactly one program by that
/// name; at most [`UNPACKED_MAX`] bytes in all.
fn unpack_windows(zip_path: &Path, into: &Path) -> Result<PathBuf> {
    let file = std::fs::File::open(zip_path).map_err(io(zip_path))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| refused(format!("The PenguinScreen2 archive could not be opened: {e}")))?;
    let mut program: Option<PathBuf> = None;
    let mut vr_only = false;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| refused(format!("The PenguinScreen2 archive could not be read: {e}")))?;
        let raw = entry.name().to_string();
        let Some(rel) = entry.enclosed_name().filter(|p| {
            !raw.contains('\\') && !raw.contains(':') && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
        }) else {
            return Err(refused(format!("The PenguinScreen2 archive holds an entry with an unsafe name ({raw:?}). Nothing was installed.")));
        };
        if entry.is_symlink() {
            return Err(refused(format!("The PenguinScreen2 archive holds a link ({raw:?}). Nothing was installed.")));
        }
        let out = into.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(io(&out))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&out).map_err(io(&out))?;
        let budget = UNPACKED_MAX.saturating_sub(total);
        let n = std::io::copy(&mut (&mut entry).take(budget + 1), &mut f).map_err(io(&out))?;
        total += n;
        if total > UNPACKED_MAX {
            return Err(refused("The PenguinScreen2 archive unpacks to more than 8 GB. Nothing was installed."));
        }
        f.flush().map_err(io(&out))?;
        vr_only |= rel.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(WINDOWS_VR_ONLY_PROGRAM));
        if rel.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(WINDOWS_PROGRAM)) {
            if program.is_some() {
                return Err(refused(format!("The PenguinScreen2 archive holds more than one {WINDOWS_PROGRAM}. Nothing was installed.")));
            }
            if rel.components().count() > 2 {
                return Err(refused(format!("{WINDOWS_PROGRAM} is too deep in the PenguinScreen2 archive ({raw:?}). Nothing was installed.")));
            }
            program = Some(rel);
        }
    }
    match program {
        Some(p) => Ok(p),
        None if vr_only => Err(refused(format!(
            "This PenguinScreen2 archive is the VR-only build ({WINDOWS_VR_ONLY_PROGRAM}). The launcher needs the one-program \
             build, with {WINDOWS_PROGRAM}. Nothing was installed."
        ))),
        None => Err(refused(format!("The PenguinScreen2 archive holds no {WINDOWS_PROGRAM}. Nothing was installed."))),
    }
}

/// The CN of a certificate subject (`CN=Patrick Carey, O=..., C=US`; a
/// quoted value is read whole).
pub fn subject_cn(subject: &str) -> Option<String> {
    subject_attr(subject, "CN")
}

/// One attribute (`CN`, `O`, ...) of a certificate subject; a quoted value
/// is read whole. The first one wins.
pub fn subject_attr(subject: &str, key: &str) -> Option<String> {
    let quoted = format!("{key}=\"");
    let plain = format!("{key}=");
    let mut rest = subject.trim();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(quoted.as_str()) {
            let end = after.find('"')?;
            return Some(after[..end].to_string());
        }
        let (part, next) = match rest.find(',') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, ""),
        };
        if let Some(v) = part.trim().strip_prefix(plain.as_str()) {
            return Some(v.trim().to_string());
        }
        rest = next.trim_start();
    }
    None
}

/// Read the signature report [`authenticode_check`] gets from Windows (one
/// line per binary: `<status>\t<subject>\t<path>`) and refuse unless there
/// is at least one line, one of them for `pscreen2-qt.exe`, and every line is
/// `Valid` with the CN [`WINDOWS_SIGNER_CN`], or is one of
/// [`MICROSOFT_RUNTIME_FILES`] in the program's folder signed by Microsoft
/// (see there).
pub fn judge_signatures(report: &str) -> Result<()> {
    let lines: Vec<(&str, &str, &str)> = report
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let mut parts = line.splitn(3, '\t');
            (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""))
        })
        .collect();
    let split = |path: &str| -> (String, String) {
        match path.rfind(['\\', '/']) {
            Some(i) => (path[..i].to_ascii_lowercase(), path[i + 1..].to_string()),
            None => (String::new(), path.to_string()),
        }
    };
    let program_dirs: Vec<String> = lines
        .iter()
        .map(|(_, _, path)| split(path))
        .filter(|(_, name)| name.eq_ignore_ascii_case(WINDOWS_PROGRAM))
        .map(|(dir, _)| dir)
        .collect();
    for (status, subject, path) in &lines {
        let (dir, name) = split(path);
        if *status != "Valid" {
            return Err(refused(format!(
                "{name} in this PenguinScreen2 is not validly signed (Windows says {status:?}). Nothing was installed."
            )));
        }
        let cn = subject_cn(subject);
        if cn.as_deref() == Some(WINDOWS_SIGNER_CN) {
            continue;
        }
        let microsoft = cn.as_deref().is_some_and(|c| MICROSOFT_RUNTIME_SIGNERS.contains(&c))
            && subject_attr(subject, "O").as_deref() == Some(MICROSOFT_ORGANIZATION);
        let runtime_file = MICROSOFT_RUNTIME_FILES.iter().any(|f| name.eq_ignore_ascii_case(f));
        // With no program at all, the check after the loop says so; "not beside
        // it" would name a file that is not there.
        if microsoft && runtime_file && (program_dirs.contains(&dir) || program_dirs.is_empty()) {
            continue;
        }
        let why = if microsoft && runtime_file {
            format!("{name} is signed by Microsoft but is not beside {WINDOWS_PROGRAM}")
        } else if microsoft {
            format!("{name} is signed by Microsoft, which is accepted only for the Visual C++ runtime files")
        } else {
            format!("{name} in this PenguinScreen2 is signed by {subject:?}, not by {WINDOWS_SIGNER_CN}")
        };
        return Err(refused(format!("{why}. Nothing was installed.")));
    }
    if lines.is_empty() || program_dirs.is_empty() {
        return Err(refused(format!(
            "The signatures of this PenguinScreen2 could not be read ({} binaries reported, {WINDOWS_PROGRAM} {}). Nothing was installed.",
            lines.len(),
            if program_dirs.is_empty() { "not among them" } else { "among them" }
        )));
    }
    Ok(())
}

/// Windows: ask Windows itself (PowerShell's `Get-AuthenticodeSignature`,
/// which is WinVerifyTrust) about every `.exe` and `.dll` under `folder`, and
/// judge the answer with [`judge_signatures`]. No `unsafe` and no pinned
/// thumbprint. Anything that stops the check (no PowerShell, a policy that
/// blocks it) refuses: an unchecked program is never kept. Elsewhere: Ok.
pub fn authenticode_check(folder: &Path) -> Result<()> {
    if !cfg!(windows) {
        return Ok(());
    }
    let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let ps = PathBuf::from(system_root).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script = "Get-ChildItem -LiteralPath $env:MDL_SIGN_DIR -Recurse -File | Where-Object { $_.Extension -in '.exe','.dll' } | \
        ForEach-Object { $s = Get-AuthenticodeSignature -LiteralPath $_.FullName; \
        $subj = if ($s.SignerCertificate) { $s.SignerCertificate.Subject } else { '' }; \
        [Console]::Out.WriteLine(\"$($s.Status)`t$subj`t$($_.FullName)\") }";
    let mut cmd = std::process::Command::new(&ps);
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]).env("MDL_SIGN_DIR", folder);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| {
        refused(format!("The signatures of this PenguinScreen2 could not be checked ({} could not start: {e}). Nothing was installed.", ps.display()))
    })?;
    if !out.status.success() {
        return Err(refused(format!(
            "The signatures of this PenguinScreen2 could not be checked (PowerShell exited {}). Nothing was installed.",
            out.status
        )));
    }
    judge_signatures(&String::from_utf8_lossy(&out.stdout))
}

/// The kept version the player chose to run: checked again, and its program
/// returned for Settings. Nothing else changes.
pub fn select(root: &Path, version: &str) -> Result<Kept> {
    let k = kept(root)
        .into_iter()
        .find(|k| k.version == version)
        .ok_or_else(|| refused(format!("PenguinScreen2 {version} is not kept here.")))?;
    verify(&k)?;
    if k.os == Os::this().unwrap_or(k.os) {
        crate::first_run_ps2::check_emulator(&k.program)?;
    }
    Ok(k)
}

/// Remove a kept version the player no longer wants. Refused for the one in
/// use (`in_use`), and for one that is running. The folder is first renamed
/// aside, which fails while any of its files is held open (Windows), so a
/// removal either takes the whole folder or leaves it as it was.
pub fn remove(root: &Path, version: &str, in_use: Option<&Path>) -> Result<()> {
    let k = kept(root)
        .into_iter()
        .find(|k| k.version == version)
        .ok_or_else(|| refused(format!("PenguinScreen2 {version} is not kept here.")))?;
    if in_use.is_some_and(|p| same_file(&k.program, p)) {
        return Err(refused(format!("PenguinScreen2 {version} is the version you play with. Choose another one first.")));
    }
    if crate::runtime::runtime_is_running(&k.program).unwrap_or(false) {
        return Err(refused(format!("PenguinScreen2 {version} is running. Close it first.")));
    }
    let folder = root.join(version);
    // Every file is opened with no sharing first: one held open by any
    // program stops the removal before anything is moved or deleted (Wine,
    // and perhaps Windows, lets a folder holding an open file be renamed,
    // and a delete would then stop half way).
    if let Some(held) = held_file(&folder) {
        return Err(refused(format!(
            "PenguinScreen2 {version} could not be removed ({} is in use); it is left as it was. Is it still open?",
            held.display()
        )));
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let aside = root.join(format!(".removing-{version}-{nonce}"));
    std::fs::rename(&folder, &aside).map_err(|e| {
        refused(format!("PenguinScreen2 {version} could not be removed ({e}); it is left as it was. Is it still open?"))
    })?;
    std::fs::remove_dir_all(&aside).map_err(io(&aside))
}

/// A file under `folder` that another program holds open, found by opening
/// each with no sharing allowed (Windows). Elsewhere files are not locked, so
/// none.
fn held_file(folder: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut stack = vec![folder.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { return Some(dir) };
            for e in entries.flatten() {
                let path = e.path();
                match e.file_type() {
                    Ok(t) if t.is_dir() => stack.push(path),
                    Ok(t) if t.is_file() => {
                        if std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).is_err() {
                            return Some(path);
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        None
    }
}

#[cfg(test)]
#[path = "ps2_release_tests.rs"]
mod tests;
