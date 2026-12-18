//! Import a player's stock disc through the game's update chain, into one file per version.
use std::{fs::File, io::{Read,Write}, path::{Path,PathBuf}, process::Command};
use sha2::{Digest,Sha256};

pub fn hash(path:&Path)->Result<String,String> { hash_progress(path, |_|{}) }
pub fn hash_progress(path:&Path,progress:impl Fn(u64))->Result<String,String> {
    let mut read=0;
    let mut file=File::open(path).map_err(|e|e.to_string())?;
    let mut hash=Sha256::new();let mut buf=vec![0;1024*1024];
    loop {let n=file.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break}hash.update(&buf[..n]);read+=n as u64;progress(read);}
    Ok(hex::encode(hash.finalize()))
}
fn run(exe:&Path,args:&[&std::ffi::OsStr],log:&Path,tick:impl Fn())->Result<(),String> {
    let mut cmd=Command::new(exe);crate::child_env::apply(&mut cmd);cmd.args(args);
    #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    cmd.stdout(std::process::Stdio::null()).stderr(File::create(log).map_err(|e|e.to_string())?);
    let mut child=cmd.spawn().map_err(|e|format!("Could not start {}: {e}",exe.display()))?;
    let status=loop {
        match child.try_wait() {
            Ok(Some(status))=>break status,
            Ok(None)=>{tick();std::thread::sleep(std::time::Duration::from_millis(150));},
            Err(e)=>{let _=child.kill();let _=child.wait();return Err(e.to_string());}
        }
    };
    if !status.success(){return Err(format!("{} failed: {}",exe.file_name().unwrap().to_string_lossy(),std::fs::read_to_string(log).unwrap_or_default()));}
    Ok(())
}

/// The xdelta3 program's file name on this system.
pub const XDELTA_FILE: &str = if cfg!(windows) { "xdelta3.exe" } else { "xdelta3" };

/// The xdelta3 the import runs when none is named: the one shipped beside the
/// launcher (`beside`, the running program's folder) when it is there, else
/// `xdelta3` from the search path. The Windows installer ships it beside the
/// launcher; Linux may have it from the system.
pub fn xdelta_program(beside: Option<&Path>) -> PathBuf {
    beside
        .map(|d| d.join(XDELTA_FILE))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("xdelta3"))
}

/// The player-facing reason when xdelta3 could not start: say where it was
/// looked for and what fixes it, instead of only "program not found".
fn xdelta_missing_note(xdelta: &Path, beside: Option<&Path>, why: String) -> String {
    if xdelta != Path::new("xdelta3") || !why.starts_with("Could not start") {
        return why;
    }
    let place = beside.map(|d| format!(" beside the launcher ({})", d.display())).unwrap_or_default();
    format!(
        "{why}. xdelta3 builds Deluxe from your stock disc; it was not found{place} or on the search path. \
         Reinstall the launcher, or install xdelta3."
    )
}

// ---------------------------------------------------------------------------
// The update-chain import: a stock disc, the team's xdelta, a Deluxe version.
// ---------------------------------------------------------------------------
//
// The rules, all of them the point of this half:
//
// - The input is ALWAYS the player's stock disc, checked against the chain's
//   `original` hash. A patched image handed in is refused, whatever version it
//   is, and so is any image the chain does not know.
// - The stock disc is only ever opened for reading. It is never written,
//   moved or renamed; xdelta3 reads it as its source.
// - Each version is built from stock into its own file, named by version,
//   inside the launcher's data folder. Nothing is patched in place.
// - A version file is never overwritten. One that exists and matches the
//   chain is reused; one that exists and does not match is refused, and left
//   as it is.
// - The output is written under a temporary name and takes its real name only
//   after its hash matches, and then without replacing anything.

use crate::game_profile::GameProfile;
use crate::update_chain::{ChainError, ChainUpdate, UpdateChain};

/// The chain's name for the stock disc.
pub const STOCK_VERSION: &str = "original";

/// Why a chain import refused or failed. Each names what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainImportError {
    /// The source file could not be read.
    Unreadable { why: String },
    /// The disc boots another executable, or none.
    NotThisGame { expected: String, found: Option<String> },
    /// A version of the game the chain knows, but not the stock disc.
    NotStock { version: String },
    /// An image the chain does not know at all.
    UnknownImage { sha256: String },
    /// The chain cannot be walked to the version asked for.
    Chain(ChainError),
    /// A patch the chain names is neither in the patch folder nor downloadable.
    PatchMissing { file: String, why: String },
    /// A patch's size or hash is not what the chain says.
    PatchMismatch { file: String },
    /// xdelta3 could not be started or failed.
    Tool { why: String },
    /// The patched result is not the version the chain says it is.
    OutputMismatch { version: String },
    /// A version file already exists and is not the version its name says.
    VersionFileChanged { path: PathBuf },
    /// A file in the data folder could not be written.
    Io { why: String },
    /// An update was asked to start from a file that is not one of the
    /// launcher's own kept versions (`library/versions/<game>/`).
    NotKept { path: PathBuf },
    /// A step's output has the chain's size and sha256 but not the disc CRC
    /// the chain lists for that version.
    CrcMismatch { version: String, expected: String, found: String },
}

impl std::fmt::Display for ChainImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ChainImportError::*;
        match self {
            Unreadable { why } => write!(f, "Your disc image could not be read ({why})."),
            NotThisGame { expected, found } => match found {
                Some(found) => write!(f, "This disc boots {found}, not {expected}. Choose your own stock copy of the game."),
                None => write!(f, "This file is not a disc image of the game ({expected}). Choose your own stock copy of the game."),
            },
            NotStock { version } => write!(
                f,
                "This image is already patched (version {version}). Choose your stock, unmodified disc: every Deluxe version is built from it, and your copy is never changed."
            ),
            UnknownImage { sha256 } => write!(
                f,
                "This image is not the stock disc (SHA-256 {sha256}). Choose an unmodified copy of your own disc."
            ),
            Chain(e) => write!(f, "{e}"),
            PatchMissing { file, why } => write!(f, "The patch {file} could not be found or downloaded ({why})."),
            PatchMismatch { file } => write!(f, "The patch {file} is not the file the update list names. Download it again."),
            Tool { why } => write!(f, "The patch could not be applied: {why}"),
            OutputMismatch { version } => write!(
                f,
                "The patched game did not match version {version}. Your stock disc has not been changed."
            ),
            VersionFileChanged { path } => write!(
                f,
                "{} already exists and is not the version its name says. It has been left untouched; move it aside to build this version again.",
                path.display()
            ),
            Io { why } => write!(f, "The game could not be saved: {why}"),
            NotKept { path } => write!(
                f,
                "{} is not one of the launcher's kept Deluxe versions. An update starts from a version the launcher built, or from your stock disc.",
                path.display()
            ),
            CrcMismatch { version, expected, found } => write!(
                f,
                "The patched game for version {version} boots an executable with CRC {found}, and the update list says {expected}. Nothing you already have was changed."
            ),
        }
    }
}

impl std::error::Error for ChainImportError {}

impl From<ChainError> for ChainImportError {
    fn from(e: ChainError) -> Self {
        ChainImportError::Chain(e)
    }
}

fn io_err(e: impl std::fmt::Display) -> ChainImportError {
    ChainImportError::Io { why: e.to_string() }
}

/// Where the patches come from and how they are applied.
#[derive(Debug, Clone)]
pub struct PatchSupply {
    /// A folder that may already hold the patches, by the chain's file names.
    pub dir: Option<PathBuf>,
    /// Download a patch the folder does not hold, from the chain's address.
    pub download: bool,
    /// The xdelta3 program. `None` finds `xdelta3` on the search path.
    pub xdelta: Option<PathBuf>,
}

/// What a chain import produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainImport {
    /// The version file, inside the data folder.
    pub path: PathBuf,
    pub version: String,
    /// Lower case.
    pub sha256: String,
    /// True when the version file already existed, matched, and was reused.
    pub reused: bool,
    /// The patches applied, in order. Empty when reused.
    pub applied: Vec<String>,
}

/// The folder a profile's built versions live in.
pub fn versions_dir(data: &Path, profile: &GameProfile) -> PathBuf {
    data.join("library").join("versions").join(profile.id)
}

/// The file one version is kept in: `<prefix> v<version>.iso`.
pub fn version_file(data: &Path, profile: &GameProfile, version: &str) -> PathBuf {
    let safe: String = version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    versions_dir(data, profile).join(format!("{} v{safe}.iso", profile.version_file_prefix))
}

fn matches_version(path: &Path, expected: &crate::update_chain::ChainVersion) -> Result<bool, ChainImportError> {
    let len = std::fs::metadata(path).map_err(io_err)?.len();
    Ok(len == expected.file_size && hash(path).map_err(io_err)?.eq_ignore_ascii_case(&expected.sha256))
}

fn obtain_patch(update: &ChainUpdate, supply: &PatchSupply, cache: &Path) -> Result<PathBuf, ChainImportError> {
    let name = &update.patch_file_name;
    if Path::new(name).components().count() != 1 || name.contains(['/', '\\']) {
        return Err(ChainImportError::PatchMissing { file: name.clone(), why: "the name is not a plain file name".into() });
    }
    let check = |p: &Path| -> Result<bool, ChainImportError> {
        let len = std::fs::metadata(p).map_err(io_err)?.len();
        Ok(len == update.patch_size && hash(p).map_err(io_err)?.eq_ignore_ascii_case(&update.patch_sha256))
    };
    // A copy in the patch folder that is not the published file is not used,
    // and does not stop a good cached copy or a download from being used.
    let mut mismatched = false;
    if let Some(dir) = &supply.dir {
        let local = dir.join(name);
        if local.is_file() {
            if check(&local)? {
                return Ok(local);
            }
            mismatched = true;
        }
    }
    let cached = cache.join(name);
    if cached.is_file() && check(&cached)? {
        return Ok(cached);
    }
    if !supply.download {
        return Err(if mismatched {
            ChainImportError::PatchMismatch { file: name.clone() }
        } else {
            ChainImportError::PatchMissing { file: name.clone(), why: "it is not in the patch folder and downloading is off".into() }
        });
    }
    std::fs::create_dir_all(cache).map_err(io_err)?;
    let part = cache.join(format!("{name}.part"));
    // A download left over from an earlier attempt is removed only when it is
    // a plain file. Anything else at that name (a link, a folder) is not this
    // launcher's and is left alone, and the new file is created only if
    // nothing is there, so a link planted at the name is never written
    // through.
    match std::fs::symlink_metadata(&part) {
        Ok(m) if m.file_type().is_file() => std::fs::remove_file(&part).map_err(io_err)?,
        Ok(_) => {
            return Err(ChainImportError::Io {
                why: format!("{} is not a download this launcher left; it has been left untouched. Move it aside and try again.", part.display()),
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(e)),
    }
    let response = crate::net::file_agent()
        .get(&update.download_url)
        .call()
        .map_err(|e| ChainImportError::PatchMissing { file: name.clone(), why: e.to_string() })?;
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(io_err)?;
    // Never more than the chain says the patch is (one byte over is read, to
    // tell a longer answer from the right one), so a wrong address cannot
    // fill the disk before the size is checked.
    let mut body = response.into_reader().take(update.patch_size.saturating_add(1));
    let received = std::io::copy(&mut body, &mut out).map_err(io_err)?;
    drop(body);
    out.flush().map_err(io_err)?;
    drop(out);
    if received != update.patch_size || !check(&part)? {
        let _ = std::fs::remove_file(&part);
        return Err(ChainImportError::PatchMismatch { file: name.clone() });
    }
    std::fs::rename(&part, &cached).map_err(io_err)?;
    Ok(cached)
}

/// The file in an import's work folder that names the process running it.
const IMPORT_OWNER: &str = "import.pid";

/// `<prefix><digits><suffix>`, as the number.
fn leftover_nonce(name: &str, prefix: &str, suffix: &str) -> Option<u128> {
    let digits = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Whether the import that started at `nonce` may still be running: its work
/// folder names a process that is still alive. On Linux and Windows that is
/// asked of the system; elsewhere an owner file younger than a day counts as
/// alive.
fn import_may_be_running(cache: &Path, nonce: u128) -> bool {
    let owner = cache.join(format!("chain-import-{nonce}")).join(IMPORT_OWNER);
    let Ok(text) = std::fs::read_to_string(&owner) else { return false };
    let Ok(pid) = text.trim().parse::<u32>() else { return false };
    #[cfg(any(target_os = "linux", windows))]
    {
        crate::platform::process_alive(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        std::fs::metadata(&owner)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|age| age < std::time::Duration::from_secs(24 * 60 * 60))
            .unwrap_or(true)
    }
}

/// Remove what an earlier import of this launcher left when it was stopped
/// part way (a crash, a kill, a power cut): a `.building-<n>.iso` in the
/// versions folder, and a `cache/chain-import-<n>` work folder with the
/// partial step files in it. Only those exact names, only plain files and
/// real folders (never a link), only those started before this import, and
/// never one whose import may still be running. Best effort: what cannot be
/// removed stays for the next import.
fn sweep_leftovers(data: &Path, profile: &GameProfile, now: u128) {
    let cache = data.join("cache");
    let stale = |nonce: u128| nonce < now && !import_may_be_running(&cache, nonce);
    if let Ok(entries) = std::fs::read_dir(versions_dir(data, profile)) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(nonce) = name.to_str().and_then(|n| leftover_nonce(n, ".building-", ".iso")) else { continue };
            let is_file = std::fs::symlink_metadata(entry.path()).map(|m| m.file_type().is_file()).unwrap_or(false);
            if is_file && stale(nonce) {
                if let Err(e) = std::fs::remove_file(entry.path()) {
                    tracing::warn!("an unfinished import's file could not be removed: {e}");
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(&cache) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(nonce) = name.to_str().and_then(|n| leftover_nonce(n, "chain-import-", "")) else { continue };
            let is_dir = std::fs::symlink_metadata(entry.path()).map(|m| m.file_type().is_dir()).unwrap_or(false);
            if is_dir && stale(nonce) {
                if let Err(e) = std::fs::remove_dir_all(entry.path()) {
                    tracing::warn!("an unfinished import's work folder could not be removed: {e}");
                }
            }
        }
    }
}

/// Build `target` (the chain's newest version when `None`) from the player's
/// stock disc. See the rules at the top of this half.
pub fn import_from_stock(
    profile: &GameProfile,
    chain: &UpdateChain,
    stock: &Path,
    target: Option<&str>,
    supply: &PatchSupply,
    data: &Path,
    progress: impl Fn(&str),
) -> Result<ChainImport, ChainImportError> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    sweep_leftovers(data, profile, nonce);
    let target = target.unwrap_or(&chain.latest_version).to_string();
    let target_version = chain
        .version(&target)
        .ok_or_else(|| ChainError::UnknownVersion(target.clone()))?
        .clone();
    let stock_version = chain
        .version(STOCK_VERSION)
        .ok_or_else(|| ChainError::UnknownVersion(STOCK_VERSION.into()))?
        .clone();

    // A few kilobytes first: the wrong game is refused before any hashing.
    if let Some(expected) = profile.boot_elf {
        progress("Reading your disc…");
        match crate::iso9660::boot_elf(stock) {
            Ok(found) if found.eq_ignore_ascii_case(expected) => {}
            Ok(found) => return Err(ChainImportError::NotThisGame { expected: expected.into(), found: Some(found) }),
            Err(crate::iso9660::IsoError::Io(why)) => return Err(ChainImportError::Unreadable { why }),
            Err(_) => return Err(ChainImportError::NotThisGame { expected: expected.into(), found: None }),
        }
    }

    // The whole image, opened for reading only.
    progress("Checking your disc…");
    let sha = hash(stock).map_err(|why| ChainImportError::Unreadable { why })?.to_ascii_lowercase();
    if !sha.eq_ignore_ascii_case(&stock_version.sha256) {
        return Err(match chain.version_by_sha256(&sha) {
            Some(v) => ChainImportError::NotStock { version: v.version.clone() },
            None => ChainImportError::UnknownImage { sha256: sha },
        });
    }

    let destination = version_file(data, profile, &target);
    let done = |reused: bool, applied: Vec<String>| ChainImport {
        path: destination.clone(),
        version: target.clone(),
        sha256: target_version.sha256.to_ascii_lowercase(),
        reused,
        applied,
    };
    // Never overwritten: a matching file is reused, any other is refused.
    if destination.exists() {
        progress("Checking the version you already have…");
        return if matches_version(&destination, &target_version)? {
            Ok(done(true, Vec::new()))
        } else {
            Err(ChainImportError::VersionFileChanged { path: destination })
        };
    }
    // Something that does not lead to a file (a dangling link) still has the
    // name, and is left as it is too.
    if std::fs::symlink_metadata(&destination).is_ok() {
        return Err(ChainImportError::VersionFileChanged { path: destination });
    }

    let steps = chain.route(STOCK_VERSION, &target)?;
    if steps.is_empty() {
        // The stock version itself was asked for. It is never copied: the
        // player's disc is already the file.
        return Err(ChainImportError::NotStock { version: STOCK_VERSION.into() });
    }

    let applied = walk_into_new_file(profile, chain, stock, &steps, &target, &target_version, supply, data, nonce, &destination, &progress)?;
    Ok(done(false, applied))
}

/// Apply `steps` to `source` (the image of `steps[0]`'s from-version, only
/// read), one step after another in a work folder, checking every step's
/// output against the chain (size, sha256, and the disc CRC the launcher
/// computes when the chain lists one for that version), then put the last
/// output at `destination` without replacing anything. A failure names the
/// step (its patch file or the version it should have made) and leaves every
/// existing file as it was. Returns the patch files applied.
#[allow(clippy::too_many_arguments)]
fn walk_into_new_file(
    profile: &GameProfile,
    chain: &UpdateChain,
    source: &Path,
    steps: &[&ChainUpdate],
    target: &str,
    target_version: &crate::update_chain::ChainVersion,
    supply: &PatchSupply,
    data: &Path,
    nonce: u128,
    destination: &Path,
    progress: &impl Fn(&str),
) -> Result<Vec<String>, ChainImportError> {
    let work = data.join("cache").join(format!("chain-import-{nonce}"));
    std::fs::create_dir_all(&work).map_err(io_err)?;
    // Which process owns this work folder, so a later import can tell it is
    // still running and leave it alone.
    std::fs::write(work.join(IMPORT_OWNER), std::process::id().to_string()).map_err(io_err)?;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _scratch = Scratch(work.clone());
    let patch_cache = data.join("cache").join("patches").join(profile.id);

    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let xdelta = supply.xdelta.clone().unwrap_or_else(|| xdelta_program(beside.as_deref()));
    let mut source = source.to_path_buf();
    let mut applied = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        progress(&format!("Getting patch {} of {}…", i + 1, steps.len()));
        let patch = obtain_patch(step, supply, &patch_cache)?;
        let output = work.join(format!("step-{i}.iso"));
        progress(&format!("Applying patch {} of {}…", i + 1, steps.len()));
        run(
            &xdelta,
            &["-d".as_ref(), "-s".as_ref(), source.as_os_str(), patch.as_os_str(), output.as_os_str()],
            &work.join(format!("xdelta-{i}.log")),
            || {},
        )
        .map_err(|why| ChainImportError::Tool { why: xdelta_missing_note(&xdelta, beside.as_deref(), why) })?;
        let expected = chain
            .version(&step.to_version)
            .ok_or_else(|| ChainError::UnknownVersion(step.to_version.clone()))?;
        progress("Verifying…");
        if !matches_version(&output, expected)? {
            return Err(ChainImportError::OutputMismatch { version: step.to_version.clone() });
        }
        step_crc(&output, expected)?;
        applied.push(step.patch_file_name.clone());
        source = output;
    }

    // Into the versions folder under a temporary name, then the real name by
    // a hard link, which fails rather than replace a file that appeared in
    // the meantime.
    let folder = versions_dir(data, profile);
    std::fs::create_dir_all(&folder).map_err(io_err)?;
    let temporary = folder.join(format!(".building-{nonce}.iso"));
    if std::fs::rename(&source, &temporary).is_err() {
        std::fs::copy(&source, &temporary).map_err(io_err)?;
    }
    if !matches_version(&temporary, target_version)? {
        let _ = std::fs::remove_file(&temporary);
        return Err(ChainImportError::OutputMismatch { version: target.to_string() });
    }
    let linked = std::fs::hard_link(&temporary, destination);
    let _ = std::fs::remove_file(&temporary);
    if let Err(e) = linked {
        return Err(if std::fs::symlink_metadata(destination).is_ok() {
            ChainImportError::VersionFileChanged { path: destination.to_path_buf() }
        } else {
            io_err(e)
        });
    }
    progress("Saved.");
    Ok(applied)
}

/// The disc CRC of one step's output, checked against the chain's `crc` for
/// that version when the chain lists one (the team may not have added it yet; then there is nothing to compare and the step stands on its sha256). A listed value that is not a CRC refuses.
fn step_crc(output: &Path, expected: &crate::update_chain::ChainVersion) -> Result<(), ChainImportError> {
    let listed = match expected.crc_value() {
        Ok(None) => return Ok(()),
        Ok(Some(c)) => format!("{c:08X}"),
        Err(text) => {
            return Err(ChainImportError::CrcMismatch { version: expected.version.clone(), expected: text, found: "(not checked)".into() })
        }
    };
    let found = match crate::iso9660::disc_crc(output) {
        Ok(d) => d.hex(),
        Err(e) => format!("unreadable ({e})"),
    };
    if found != listed {
        return Err(ChainImportError::CrcMismatch { version: expected.version.clone(), expected: listed, found });
    }
    Ok(())
}

/// Whether `path` is a plain file directly inside this game's versions folder
/// (the launcher's own kept versions; never a link, never a file elsewhere).
fn is_kept_file(data: &Path, profile: &GameProfile, path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if !meta.file_type().is_file() {
        return false;
    }
    let (Ok(folder), Some(parent)) = (versions_dir(data, profile).canonicalize(), path.parent()) else { return false };
    parent.canonicalize().map(|p| p == folder).unwrap_or(false)
}

/// Walk the chain from a version the launcher already keeps to `target` (the
/// chain's newest when `None`), by the chain's patches, into a NEW file named
/// by version, so a kept version is never overwritten.
///
/// - `kept` must be a file in the launcher's versions folder; it is only
///   read, as xdelta3's source, and is never moved or changed;
/// - its sha256 says which version it is; an image the chain does not know
///   is refused, so nothing is patched from an unknown start;
/// - each step's output is checked against the chain (size, sha256, and its
///   CRC when the chain lists one) before the next step reads it;
/// - a target file that already exists is reused when it matches and
///   refused when it does not; nothing is replaced.
pub fn update_from_kept(
    profile: &GameProfile,
    chain: &UpdateChain,
    kept: &Path,
    target: Option<&str>,
    supply: &PatchSupply,
    data: &Path,
    progress: impl Fn(&str),
) -> Result<ChainImport, ChainImportError> {
    if !is_kept_file(data, profile, kept) {
        return Err(ChainImportError::NotKept { path: kept.to_path_buf() });
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    sweep_leftovers(data, profile, nonce);
    let target = target.unwrap_or(&chain.latest_version).to_string();
    let target_version = chain
        .version(&target)
        .ok_or_else(|| ChainError::UnknownVersion(target.clone()))?
        .clone();
    progress("Checking the version you have…");
    let sha = hash(kept).map_err(|why| ChainImportError::Unreadable { why })?.to_ascii_lowercase();
    let (start, steps) = chain.route_from_image(&sha, &target)?;
    let len = std::fs::metadata(kept).map_err(io_err)?.len();
    if len != start.file_size {
        return Err(ChainImportError::UnknownImage { sha256: sha });
    }
    let destination = version_file(data, profile, &target);
    let done = |path: PathBuf, reused: bool, applied: Vec<String>| ChainImport {
        path,
        version: target.clone(),
        sha256: target_version.sha256.to_ascii_lowercase(),
        reused,
        applied,
    };
    if steps.is_empty() {
        // Already this version: the kept file is the answer.
        return Ok(done(kept.to_path_buf(), true, Vec::new()));
    }
    if destination.exists() {
        progress("Checking the version you already have…");
        return if matches_version(&destination, &target_version)? {
            Ok(done(destination, true, Vec::new()))
        } else {
            Err(ChainImportError::VersionFileChanged { path: destination })
        };
    }
    if std::fs::symlink_metadata(&destination).is_ok() {
        return Err(ChainImportError::VersionFileChanged { path: destination });
    }
    let applied = walk_into_new_file(profile, chain, kept, &steps, &target, &target_version, supply, data, nonce, &destination, &progress)?;
    Ok(done(destination, false, applied))
}

/// The kept version files and the chain version each one is, by its hash
/// (the launcher's image-hash record when its size and time are unchanged).
/// Files the chain does not know are left out.
pub fn kept_versions(data: &Path, profile: &GameProfile, chain: &UpdateChain) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(versions_dir(data, profile)) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".iso") || !is_kept_file(data, profile, &path) {
            continue;
        }
        let Ok(sha) = crate::game_profile::image_sha256(data, profile, &path) else { continue };
        if let Some(v) = chain.version_by_sha256(&sha) {
            out.push((path, v.version.clone()));
        }
    }
    out.sort();
    out
}

/// Bring the player to `target` (the newest when `None`): from the kept
/// version with the fewest steps to it, else from the stock disc when the
/// launcher knows where it is. Never replaces a file.
pub fn update_to(
    profile: &GameProfile,
    chain: &UpdateChain,
    data: &Path,
    stock: Option<&Path>,
    target: Option<&str>,
    supply: &PatchSupply,
    progress: impl Fn(&str),
) -> Result<ChainImport, ChainImportError> {
    let want = target.unwrap_or(&chain.latest_version).to_string();
    let mut best: Option<(usize, u64, PathBuf)> = None;
    for (path, version) in kept_versions(data, profile, chain) {
        if let Ok(steps) = chain.route(&version, &want) {
            let cost = (steps.len(), steps.iter().map(|u| u.patch_size).sum::<u64>());
            if best.as_ref().map(|b| cost < (b.0, b.1)).unwrap_or(true) {
                best = Some((cost.0, cost.1, path));
            }
        }
    }
    match (best, stock) {
        (Some((_, _, kept)), _) => update_from_kept(profile, chain, &kept, Some(&want), supply, data, progress),
        (None, Some(stock)) => import_from_stock(profile, chain, stock, Some(&want), supply, data, progress),
        (None, None) => Err(ChainImportError::Chain(ChainError::NoRoute { from: "a kept version".into(), to: want })),
    }
}

/// The release's roster card, installed into an emulator data folder
/// (`<datapath>/PenguinScreen2`) right after a version is imported, so it is
/// there before that folder's first boot: PenguinScreen2 makes a blank card
/// for every empty slot at its first boot, and the launcher never replaces a
/// card. The same install as `mdlctl version-files install`, with the
/// files a fetch left in `release_dir` (checked again); a folder that has
/// booted already gets that install's refusal. The pnach set waits for the
/// version's CRC, known only once it has booted. `Ok(None)` when the release
/// has no roster card. `use_ejected_slot` is the player's Yes to
/// [`crate::version_files::EJECTED_SLOT_1_QUESTION`] (or slot 2's): without
/// it, an install whose only possible slot was ejected answers that question
/// and writes nothing; the window asks it and runs the install again.
pub fn install_release_card(
    runtime: &Path,
    emu_root: &Path,
    profile: &GameProfile,
    version: &str,
    release_dir: &Path,
    use_ejected_slot: bool,
) -> crate::Result<Option<crate::version_files::Report>> {
    let (_pnach, card) = crate::version_files::fetched(release_dir)?;
    let Some(card) = card else { return Ok(None) };
    let req = crate::version_files::Request {
        emu_root: emu_root.to_path_buf(),
        serial: profile.game_id.to_string(),
        crc: None,
        version: version.to_string(),
        pnach: Vec::new(),
        card: Some(card),
        use_ejected_slot,
    };
    crate::version_files::install(runtime, &req).map(Some)
}

/// The team's release for `version`, fetched into
/// `<data_root>/games/<game>/releases/<tag>` (each file checked against its
/// published SHA-256), for [`install_release_card`]. `Ok(None)` when the game
/// has no release feed or no release names this version. Used by the command
/// line's import and by the window.
pub fn fetch_release_dir(data_root: &Path, profile: &GameProfile, version: &str) -> crate::Result<Option<PathBuf>> {
    use crate::version_files as vf;
    let Some(api) = vf::release_api(profile) else { return Ok(None) };
    let Some(tag) = vf::fetch_release_tag(api, version)? else { return Ok(None) };
    let dir = data_root.join("games").join(profile.id).join("releases").join(&tag);
    let files = vf::fetch_release_files(api, &tag)?;
    vf::download(&files, &dir)?;
    Ok(Some(dir))
}

/// Where the import finds xdelta3, on every system (Windows included: the
/// installer ships it beside the launcher, and Windows has none of its own).
#[cfg(test)]
mod xdelta_lookup_tests {
    use super::*;

    #[test]
    fn xdelta3_beside_the_launcher_is_used_before_the_search_path() {
        let dir = std::env::temp_dir().join(format!("mdl-xdelta-lookup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(xdelta_program(Some(&dir)), PathBuf::from("xdelta3"), "nothing beside: the search path");
        assert_eq!(xdelta_program(None), PathBuf::from("xdelta3"));
        std::fs::create_dir_all(dir.join(XDELTA_FILE)).unwrap();
        assert_eq!(xdelta_program(Some(&dir)), PathBuf::from("xdelta3"), "a folder of that name is not the program");
        std::fs::remove_dir(dir.join(XDELTA_FILE)).unwrap();
        std::fs::write(dir.join(XDELTA_FILE), b"x").unwrap();
        assert_eq!(xdelta_program(Some(&dir)), dir.join(XDELTA_FILE));
        assert_eq!(XDELTA_FILE, if cfg!(windows) { "xdelta3.exe" } else { "xdelta3" });
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_xdelta3_says_where_it_was_looked_for_and_what_fixes_it() {
        let dir = Path::new("/opt/launcher");
        let why = "Could not start xdelta3: program not found".to_string();
        let note = xdelta_missing_note(Path::new("xdelta3"), Some(dir), why.clone());
        assert!(note.starts_with(&why), "{note}");
        assert!(note.contains("beside the launcher (/opt/launcher)") && note.contains("Reinstall the launcher"), "{note}");
        // A named program, or a failure after it started, keeps its own message.
        assert_eq!(xdelta_missing_note(&dir.join(XDELTA_FILE), Some(dir), why.clone()), why);
        let failed = "xdelta3 failed: bad patch".to_string();
        assert_eq!(xdelta_missing_note(Path::new("xdelta3"), Some(dir), failed.clone()), failed);
        // The import's own error wording around it is unchanged.
        let e = ChainImportError::Tool { why: note.clone() }.to_string();
        assert_eq!(e, format!("The patch could not be applied: {note}"));
    }
}

#[cfg(all(test, unix))]
mod chain_import_tests {
    use super::*;
    use crate::game_profile::MADDEN09;
    use crate::iso9660::tests::{synthetic_iso, MADDEN09_CNF};

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    /// A stand-in for xdelta3 that writes the "patch" file's bytes as the
    /// output, so a test can say exactly what each step produces. Arguments
    /// as xdelta3 takes them: `-d -s <source> <patch> <output>`.
    fn fake_xdelta(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("fake-xdelta3");
        std::fs::write(&path, "#!/bin/sh\n[ \"$1\" = -d ] && [ \"$2\" = -s ] && [ -r \"$3\" ] || exit 9\ncat \"$4\" > \"$5\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    struct World {
        _dir: tempfile::TempDir,
        root: PathBuf,
        stock: PathBuf,
        stock_bytes: Vec<u8>,
        chain: UpdateChain,
        supply: PatchSupply,
        data: PathBuf,
        versions: Vec<Vec<u8>>,
    }

    /// Stock plus versions 1..=3, a step patch between each and a direct
    /// stock-to-3 patch, all synthetic.
    fn world() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let stock_bytes = synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, b"stock");
        let versions: Vec<Vec<u8>> = (1..=3).map(|i| synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, format!("deluxe {i}").as_bytes())).collect();
        let stock = root.join("Madden NFL 09 (USA).iso");
        std::fs::write(&stock, &stock_bytes).unwrap();
        let patches = root.join("patches");
        std::fs::create_dir_all(&patches).unwrap();
        let names = ["original", "1", "2", "3"];
        let all: Vec<&Vec<u8>> = std::iter::once(&stock_bytes).chain(versions.iter()).collect();
        let mut updates = Vec::new();
        let mut patch = |from: usize, to: usize| {
            let file = format!("{}-{}.xdelta", names[from], names[to]);
            std::fs::write(patches.join(&file), all[to]).unwrap();
            updates.push(format!(
                r#"{{"fromVersion":"{}","toVersion":"{}","patchFileName":"{file}","patchSize":{},"patchSha256":"{}","downloadUrl":"https://example.invalid/{file}"}}"#,
                names[from], names[to], all[to].len(), sha(all[to]).to_uppercase()
            ));
        };
        patch(0, 1);
        patch(1, 2);
        patch(2, 3);
        patch(0, 3);
        let versions_json: Vec<String> = all
            .iter()
            .zip(names)
            .map(|(b, n)| format!(r#"{{"version":"{n}","displayName":"{n}","fileSize":{},"sha256":"{}"}}"#, b.len(), sha(b).to_uppercase()))
            .collect();
        let json = format!(
            r#"{{"schemaVersion":2,"latestVersion":"3","versions":[{}],"updates":[{}]}}"#,
            versions_json.join(","),
            updates.join(",")
        );
        let chain = UpdateChain::parse(json.as_bytes()).unwrap();
        let supply = PatchSupply { dir: Some(patches), download: false, xdelta: Some(fake_xdelta(&root)) };
        let data = root.join("data");
        World { _dir: dir, root, stock, stock_bytes, chain, supply, data, versions }
    }

    #[test]
    fn stock_becomes_the_newest_version_in_its_own_named_file() {
        let w = world();
        let done = import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap();
        assert_eq!(done.version, "3");
        assert!(!done.reused);
        assert_eq!(done.applied, ["original-3.xdelta"]);
        assert_eq!(done.path, w.data.join("library/versions/madden09/Madden 09 Deluxe v3.iso"));
        assert_eq!(std::fs::read(&done.path).unwrap(), w.versions[2]);
        // Only the version file is left in the versions folder.
        let left: Vec<_> = std::fs::read_dir(versions_dir(&w.data, &MADDEN09)).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1);
    }

    #[test]
    fn a_non_stock_input_is_refused_by_name() {
        let w = world();
        // A Deluxe version the chain knows: refused as not stock.
        let deluxe = w.root.join("deluxe.iso");
        std::fs::write(&deluxe, &w.versions[1]).unwrap();
        assert_eq!(
            import_from_stock(&MADDEN09, &w.chain, &deluxe, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::NotStock { version: "2".into() }
        );
        // The right game, bytes the chain does not know (a disc some other
        // tool built): refused as an unknown image, naming its hash.
        let other = synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, b"built elsewhere");
        let built = w.root.join("built.iso");
        std::fs::write(&built, &other).unwrap();
        assert_eq!(
            import_from_stock(&MADDEN09, &w.chain, &built, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::UnknownImage { sha256: sha(&other) }
        );
        // Another game: refused before hashing, naming what it boots.
        let wrong = w.root.join("wrong.iso");
        std::fs::write(&wrong, synthetic_iso("SYSTEM.CNF", "BOOT2 = cdrom0:\\SLUS_200.01;1\n", b"")).unwrap();
        assert_eq!(
            import_from_stock(&MADDEN09, &w.chain, &wrong, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::NotThisGame { expected: "SLUS_217.70".into(), found: Some("SLUS_200.01".into()) }
        );
        assert!(!versions_dir(&w.data, &MADDEN09).exists(), "a refused import wrote nothing");
    }

    #[test]
    fn the_stock_disc_is_unchanged_in_bytes_and_time() {
        use std::os::unix::fs::PermissionsExt;
        let w = world();
        // Read-only on disk: an import that opened it for writing would fail.
        std::fs::set_permissions(&w.stock, std::fs::Permissions::from_mode(0o444)).unwrap();
        let before = std::fs::metadata(&w.stock).unwrap().modified().unwrap();
        import_from_stock(&MADDEN09, &w.chain, &w.stock, Some("2"), &w.supply, &w.data, |_| {}).unwrap();
        import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap();
        assert_eq!(std::fs::read(&w.stock).unwrap(), w.stock_bytes);
        assert_eq!(std::fs::metadata(&w.stock).unwrap().modified().unwrap(), before);
        assert!(w.stock.is_file(), "the stock disc is still where the player put it");
    }

    #[test]
    fn an_existing_version_file_is_never_overwritten() {
        let w = world();
        let target = version_file(&w.data, &MADDEN09, "3");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"the player's own file").unwrap();
        assert_eq!(
            import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::VersionFileChanged { path: target.clone() }
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"the player's own file");
    }

    #[test]
    fn a_second_import_of_the_same_version_reuses_it() {
        let w = world();
        let first = import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap();
        let inode = std::fs::metadata(&first.path).unwrap().modified().unwrap();
        // The patch folder is gone: a reuse must not need it.
        std::fs::remove_dir_all(w.supply.dir.as_ref().unwrap()).unwrap();
        let second = import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap();
        assert!(second.reused);
        assert!(second.applied.is_empty());
        assert_eq!(second.path, first.path);
        assert_eq!(std::fs::metadata(&second.path).unwrap().modified().unwrap(), inode);
    }

    #[test]
    fn a_wrong_patch_or_a_wrong_result_is_refused_and_nothing_is_kept() {
        let w = world();
        let patch = w.supply.dir.as_ref().unwrap().join("original-3.xdelta");
        std::fs::write(&patch, b"not the published patch").unwrap();
        assert_eq!(
            import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::PatchMismatch { file: "original-3.xdelta".into() }
        );
        assert!(!version_file(&w.data, &MADDEN09, "3").exists());
    }

    /// A folder `version-files fetch` filled: the card and the list.
    fn release_dir(root: &Path, card: &[u8]) -> PathBuf {
        let dir = root.join("releases").join("v3-beta");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("M09Deluxe-September.ps2"), card).unwrap();
        let list = vec![crate::version_files::ReleaseFile {
            name: "M09Deluxe-September.ps2".into(),
            kind: crate::version_files::ReleaseKind::RosterCard,
            size: card.len() as u64,
            sha256: sha(card),
            url: String::new(),
        }];
        std::fs::write(dir.join(crate::version_files::RELEASE_LIST), serde_json::to_vec(&list).unwrap()).unwrap();
        dir
    }

    #[test]
    fn the_import_installs_the_roster_card_before_the_first_boot() {
        let w = world();
        let done = import_from_stock(&MADDEN09, &w.chain, &w.stock, None, &w.supply, &w.data, |_| {}).unwrap();
        let card = vec![7u8; 4096];
        let dir = release_dir(&w.root, &card);
        // A data folder that has never booted: no settings file, no cards.
        let emu = w.data.join("runtime").join("penguinscreen2").join("PenguinScreen2");
        let runtime = w.root.join("PenguinScreen2-not-running");
        let report = install_release_card(&runtime, &emu, &MADDEN09, &done.version, &dir, false).unwrap().unwrap();
        assert!(
            matches!(report.card, Some(crate::version_files::CardOutcome::Installed { slot: 1, .. })),
            "{:?}",
            report.card
        );
        assert_eq!(std::fs::read(emu.join("memcards").join("M09Deluxe-September.ps2")).unwrap(), card);
        let ini = std::fs::read_to_string(emu.join("inis").join("PenguinScreen2.ini")).unwrap();
        assert!(ini.contains("Slot1_Filename = M09Deluxe-September.ps2"), "{ini}");
        // A second import of the same version leaves the card the player's.
        std::fs::write(emu.join("memcards").join("M09Deluxe-September.ps2"), b"saves").unwrap();
        let again = install_release_card(&runtime, &emu, &MADDEN09, &done.version, &dir, false).unwrap().unwrap();
        assert!(matches!(again.card, Some(crate::version_files::CardOutcome::AlreadyInstalled { slot: Some(1), .. })));
        assert_eq!(std::fs::read(emu.join("memcards").join("M09Deluxe-September.ps2")).unwrap(), b"saves");
    }

    #[test]
    fn a_folder_that_has_booted_keeps_the_refusal() {
        let w = world();
        let card = vec![7u8; 4096];
        let dir = release_dir(&w.root, &card);
        let emu = w.data.join("runtime").join("penguinscreen2").join("PenguinScreen2");
        // What a first boot leaves: both default cards.
        for n in ["Mcd001.ps2", "Mcd002.ps2"] {
            std::fs::create_dir_all(emu.join("memcards")).unwrap();
            std::fs::write(emu.join("memcards").join(n), b"blank").unwrap();
        }
        let runtime = w.root.join("PenguinScreen2-not-running");
        let err = install_release_card(&runtime, &emu, &MADDEN09, "3", &dir, false).unwrap_err();
        assert_eq!(err.player_message(), crate::version_files::NO_FREE_CARD_SLOT);
        assert!(!emu.join("memcards").join("M09Deluxe-September.ps2").exists());
        assert_eq!(std::fs::read(emu.join("memcards").join("Mcd001.ps2")).unwrap(), b"blank");
    }

    /// The seam between the import and the window's question: a folder whose
    /// only possible slot was ejected gets the question and nothing written;
    /// the same install with the player's Yes puts the card in that slot.
    #[test]
    fn an_ejected_slot_at_import_is_asked_and_taken_only_on_yes() {
        let w = world();
        let card = vec![7u8; 4096];
        let dir = release_dir(&w.root, &card);
        let emu = w.data.join("runtime").join("penguinscreen2").join("PenguinScreen2");
        std::fs::create_dir_all(emu.join("memcards")).unwrap();
        std::fs::create_dir_all(emu.join("inis")).unwrap();
        std::fs::write(emu.join("memcards").join("Mcd001.ps2"), b"blank").unwrap();
        let ini = emu.join("inis").join("PenguinScreen2.ini");
        std::fs::write(&ini, "[MemoryCards]\nSlot2_Filename = \n").unwrap();
        let runtime = w.root.join("PenguinScreen2-not-running");
        let err = install_release_card(&runtime, &emu, &MADDEN09, "3", &dir, false).unwrap_err();
        assert_eq!(err.to_string(), crate::version_files::EJECTED_SLOT_2_QUESTION);
        assert_eq!(crate::version_files::ejected_slot_question(&err), Some(2));
        assert!(!emu.join("memcards").join("M09Deluxe-September.ps2").exists(), "nothing before the answer");
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "[MemoryCards]\nSlot2_Filename = \n");
        let report = install_release_card(&runtime, &emu, &MADDEN09, "3", &dir, true).unwrap().unwrap();
        assert!(
            matches!(report.card, Some(crate::version_files::CardOutcome::Installed { slot: 2, .. })),
            "{:?}",
            report.card
        );
        assert_eq!(std::fs::read(emu.join("memcards").join("M09Deluxe-September.ps2")).unwrap(), card);
        assert_eq!(std::fs::read(emu.join("memcards").join("Mcd001.ps2")).unwrap(), b"blank");
    }

    #[test]
    fn a_release_with_no_card_installs_nothing() {
        let w = world();
        let dir = w.root.join("releases").join("none");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(crate::version_files::RELEASE_LIST), b"[]").unwrap();
        let emu = w.data.join("PenguinScreen2");
        assert_eq!(install_release_card(&w.root.join("x"), &emu, &MADDEN09, "3", &dir, false).unwrap(), None);
        assert!(!emu.exists());
    }
    // ---- M6: walking from a kept version ----

    fn kept_v2(w: &World) -> PathBuf {
        // The launcher builds 2 from stock (original -> 1 -> 2): a kept version.
        let built = import_from_stock(&MADDEN09, &w.chain, &w.stock, Some("2"), &w.supply, &w.data, |_| {}).unwrap();
        assert_eq!(built.applied, ["original-1.xdelta", "1-2.xdelta"]);
        built.path
    }

    #[test]
    fn m6_a_kept_version_walks_to_the_next_by_its_step_patch_into_a_new_file() {
        let w = world();
        let v2 = kept_v2(&w);
        let before = (std::fs::read(&v2).unwrap(), std::fs::metadata(&v2).unwrap().modified().unwrap());
        // The stock disc is out of reach: the walk must not need it.
        std::fs::remove_file(&w.stock).unwrap();
        let done = update_from_kept(&MADDEN09, &w.chain, &v2, None, &w.supply, &w.data, |_| {}).unwrap();
        assert_eq!(done.version, "3");
        assert!(!done.reused);
        assert_eq!(done.applied, ["2-3.xdelta"], "the step patch, not the direct stock patch");
        assert_eq!(done.path, version_file(&w.data, &MADDEN09, "3"));
        assert_eq!(std::fs::read(&done.path).unwrap(), w.versions[2]);
        assert_eq!(done.sha256, sha(&w.versions[2]));
        // The kept version is untouched, and both files are there.
        assert_eq!((std::fs::read(&v2).unwrap(), std::fs::metadata(&v2).unwrap().modified().unwrap()), before);
        let mut left: Vec<_> = std::fs::read_dir(versions_dir(&w.data, &MADDEN09)).unwrap().flatten().map(|e| e.file_name()).collect();
        left.sort();
        assert_eq!(left, ["Madden 09 Deluxe v2.iso", "Madden 09 Deluxe v3.iso"]);
        // Asked again: the new file is reused, nothing is applied.
        let again = update_from_kept(&MADDEN09, &w.chain, &v2, None, &w.supply, &w.data, |_| {}).unwrap();
        assert!(again.reused);
        assert!(again.applied.is_empty());
    }

    #[test]
    fn m6_a_step_that_makes_the_wrong_image_fails_by_name_and_keeps_the_kept_version() {
        let w = world();
        let v2 = kept_v2(&w);
        let kept_bytes = std::fs::read(&v2).unwrap();
        // The chain's 2 -> 3 patch is a published file (its own size and
        // sha256 match), but it makes an image that is not version 3.
        let bogus = synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, b"not three");
        let patches = w.supply.dir.clone().unwrap();
        std::fs::write(patches.join("2-3.xdelta"), &bogus).unwrap();
        let mut json = serde_json::to_value(chain_json_of(&w.chain)).unwrap();
        for u in json["updates"].as_array_mut().unwrap() {
            if u["patchFileName"] == "2-3.xdelta" {
                u["patchSize"] = bogus.len().into();
                u["patchSha256"] = sha(&bogus).into();
            }
        }
        let chain = UpdateChain::parse(json.to_string().as_bytes()).unwrap();
        let e = update_from_kept(&MADDEN09, &chain, &v2, None, &w.supply, &w.data, |_| {}).unwrap_err();
        assert_eq!(e, ChainImportError::OutputMismatch { version: "3".into() });
        assert_eq!(std::fs::read(&v2).unwrap(), kept_bytes, "the kept version is untouched");
        assert!(!version_file(&w.data, &MADDEN09, "3").exists(), "no target file");
        let left: Vec<_> = std::fs::read_dir(versions_dir(&w.data, &MADDEN09)).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "no half-built file is left beside the kept one: {left:?}");
        assert!(!w.data.join("cache").read_dir().unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("chain-import-")));
    }

    #[test]
    fn m6_only_a_kept_version_file_is_walked() {
        let w = world();
        let v2 = kept_v2(&w);
        let outside = w.root.join("my copy of v2.iso");
        std::fs::copy(&v2, &outside).unwrap();
        assert_eq!(
            update_from_kept(&MADDEN09, &w.chain, &outside, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::NotKept { path: outside.clone() }
        );
        // A link inside the folder to a file elsewhere is not a kept file either.
        let link = versions_dir(&w.data, &MADDEN09).join("Madden 09 Deluxe v9.iso");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert_eq!(
            update_from_kept(&MADDEN09, &w.chain, &link, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::NotKept { path: link.clone() }
        );
        // A kept file the chain does not know is refused by its hash.
        let stranger = versions_dir(&w.data, &MADDEN09).join("Madden 09 Deluxe v7.iso");
        std::fs::write(&stranger, b"unknown").unwrap();
        assert!(matches!(
            update_from_kept(&MADDEN09, &w.chain, &stranger, None, &w.supply, &w.data, |_| {}).unwrap_err(),
            ChainImportError::Chain(ChainError::UnknownImage { .. })
        ));
    }

    #[test]
    fn m6_update_to_starts_from_the_kept_version_and_falls_back_to_stock() {
        let w = world();
        // Nothing kept: from stock, by the direct patch.
        let first = update_to(&MADDEN09, &w.chain, &w.data, Some(&w.stock), Some("2"), &w.supply, |_| {}).unwrap();
        assert_eq!(first.applied, ["original-1.xdelta", "1-2.xdelta"]);
        // 2 kept: 3 comes from it by one step, not from stock.
        let second = update_to(&MADDEN09, &w.chain, &w.data, Some(&w.stock), None, &w.supply, |_| {}).unwrap();
        assert_eq!(second.applied, ["2-3.xdelta"]);
        // No kept version and no stock disc: a refusal, not a panic.
        let empty = tempfile::tempdir().unwrap();
        assert!(update_to(&MADDEN09, &w.chain, empty.path(), None, None, &w.supply, |_| {}).is_err());
    }

    /// A chain listing a per-version `crc`: the walk checks every step's
    /// output against it (the launcher computes it from the image), and a
    /// wrong CRC fails that step though size and sha256 match.
    #[test]
    fn m6_each_step_is_checked_against_the_chains_crc_when_listed() {
        use crate::iso9660::tests::synthetic_iso_files;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let elf = |tag: &[u8]| -> Vec<u8> { let mut e = b"\x7fELF".to_vec(); e.extend_from_slice(tag); e.resize(64, 0); e };
        let imgs: Vec<Vec<u8>> = [b"stock".as_slice(), b"one!", b"two!"]
            .iter()
            .map(|t| synthetic_iso_files(&[("SYSTEM.CNF", MADDEN09_CNF.as_bytes()), ("SLUS_217.70", &elf(t))]))
            .collect();
        let crc = |i: usize| crate::iso9660::elf_crc(&elf([b"stock".as_slice(), b"one!", b"two!"][i]));
        let stock = root.join("stock.iso");
        std::fs::write(&stock, &imgs[0]).unwrap();
        let patches = root.join("patches");
        std::fs::create_dir_all(&patches).unwrap();
        std::fs::write(patches.join("o-1.xdelta"), &imgs[1]).unwrap();
        std::fs::write(patches.join("1-2.xdelta"), &imgs[2]).unwrap();
        let chain_with = |crc2: u32| {
            let v = |n: &str, b: &Vec<u8>, c: Option<u32>| {
                let c = c.map(|c| format!(r#","crc":"{c:08X}""#)).unwrap_or_default();
                format!(r#"{{"version":"{n}","fileSize":{},"sha256":"{}"{c}}}"#, b.len(), sha(b))
            };
            let u = |f: &str, t: &str, file: &str, b: &Vec<u8>| {
                format!(r#"{{"fromVersion":"{f}","toVersion":"{t}","patchFileName":"{file}","patchSize":{},"patchSha256":"{}","downloadUrl":"https://example.invalid/{file}"}}"#, b.len(), sha(b))
            };
            let json = format!(
                r#"{{"schemaVersion":2,"latestVersion":"2","versions":[{},{},{}],"updates":[{},{}]}}"#,
                v("original", &imgs[0], None), v("1", &imgs[1], Some(crc(1))), v("2", &imgs[2], Some(crc2)),
                u("original", "1", "o-1.xdelta", &imgs[1]), u("1", "2", "1-2.xdelta", &imgs[2])
            );
            UpdateChain::parse(json.as_bytes()).unwrap()
        };
        let supply = PatchSupply { dir: Some(patches), download: false, xdelta: Some(fake_xdelta(root)) };
        let data = root.join("data");
        let good = chain_with(crc(2));
        let v1 = import_from_stock(&MADDEN09, &good, &stock, Some("1"), &supply, &data, |_| {}).unwrap().path;
        // A wrong CRC for 2: refused at that step, naming both values.
        let bad = chain_with(crc(2) ^ 1);
        assert_eq!(
            update_from_kept(&MADDEN09, &bad, &v1, None, &supply, &data, |_| {}).unwrap_err(),
            ChainImportError::CrcMismatch { version: "2".into(), expected: format!("{:08X}", crc(2) ^ 1), found: format!("{:08X}", crc(2)) }
        );
        assert!(!version_file(&data, &MADDEN09, "2").exists());
        // The right CRC: built.
        let done = update_from_kept(&MADDEN09, &good, &v1, None, &supply, &data, |_| {}).unwrap();
        assert_eq!(done.applied, ["1-2.xdelta"]);
    }

    /// The chain as JSON again, for a test that changes one field.
    fn chain_json_of(chain: &UpdateChain) -> serde_json::Value {
        serde_json::json!({
            "schemaVersion": chain.schema_version,
            "latestVersion": chain.latest_version,
            "versions": chain.versions.iter().map(|v| serde_json::json!({"version": v.version, "fileSize": v.file_size, "sha256": v.sha256, "crc": v.crc})).collect::<Vec<_>>(),
            "updates": chain.updates.iter().map(|u| serde_json::json!({"fromVersion": u.from_version, "toVersion": u.to_version, "patchFileName": u.patch_file_name, "patchSize": u.patch_size, "patchSha256": u.patch_sha256, "downloadUrl": u.download_url})).collect::<Vec<_>>(),
        })
    }

}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod owner_tests {
    /// W3: an import whose owner process has ended is not running, on
    /// Windows too (there a fresh owner file counted as running for a day);
    /// one whose owner runs is.
    #[test]
    fn an_import_whose_owner_ended_is_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let work = cache.join("chain-import-7");
        std::fs::create_dir_all(&work).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let ended = child.id();
        child.wait().unwrap();
        std::fs::write(work.join(super::IMPORT_OWNER), ended.to_string()).unwrap();
        assert!(!super::import_may_be_running(&cache, 7), "an ended owner is not running");
        std::fs::write(work.join(super::IMPORT_OWNER), std::process::id().to_string()).unwrap();
        assert!(super::import_may_be_running(&cache, 7), "a running owner is running");
    }

}
