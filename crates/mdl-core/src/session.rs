//! Starting the game, and staying with it until it stops.
//!
//! # Why this is in the core and not in a front end
//!
//! The launch sequence used to live only in the command line tool. That meant
//! the window could show a Play button and had no way to press it: the
//! interface had five commands and every one of them was read-only. A sequence
//! that only one caller can perform is a sequence the other caller will
//! eventually reimplement slightly differently, and then the two will disagree
//! about which controller file was written.
//!
//! So the order lives here, once, and both the window and the command line ask
//! for it.
//!
//! # The order, and why it is this order
//!
//! 1. **Take the single-instance lock first.** Two copies of the game booting
//!    the same data folder write the same memory card, and the
//!    loser's franchise is whatever happens to be flushed last.
//! 2. **Recover anything left unfinished.** If the launcher died with the game
//!    last time, that record is the only evidence it happened.
//! 3. **Regenerate the emulator configuration.** Every launch, from scratch, so
//!    a change made inside PenguinScreen2 never persists and the launcher's settings
//!    stay the single source of truth.
//! 4. **Ask the runtime what controllers exist, then write the pad file.**
//!    Asked at launch rather than remembered: a pad can be swapped between
//!    sessions, and a remembered device string that no longer matches binds
//!    nothing without saying so.
//! 5. **Start the game and wait**, then classify and record how it ended.

use std::path::{Path, PathBuf};

use crate::ini::IniDocument;
use crate::platform::{DataDir, Error, Platform, Result};
use crate::runtime::{GameBuild, SessionOutcome};
use crate::supervisor::{SessionEnd, Startup, Supervisor};

/// What the caller asks for.
#[derive(Debug, Clone)]
pub struct LaunchRequest {
    pub runtime_exe: PathBuf,
    pub game_path: PathBuf,
    pub fullscreen: bool,
    pub build: GameBuild,
    /// Boot without any mod applied, this once. The selection in
    /// activation.json is left as it is. The recovery page's answer to a
    /// crash that a mod might have caused.
    pub mods_disabled: bool,
    /// The PenguinScreen2 data folder to boot against. `None` means the
    /// launcher's own managed folder.
    pub user_dir: Option<PathBuf>,
    /// The game being launched, which decides the emulator and every file
    /// written for it.
    pub profile: &'static crate::game_profile::GameProfile,
    /// The folder holding the player's own PlayStation 2 BIOS. Written as the
    /// emulator's one absolute folder; `None` keeps what the settings file
    /// already says.
    pub bios_dir: Option<PathBuf>,
}

/// Why a launch could not even be attempted.
///
/// Separate from an error, because none of these are faults: they are states a
/// player can be in, and each one has a different thing to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The runtime is not where the caller said it was.
    NoRuntime { path: PathBuf },
    /// The game image is not where the caller said it was.
    NoGame { path: PathBuf },
    /// Another launcher holds the lock.
    AlreadyRunning,
}

impl Refusal {
    /// A sentence a player can act on.
    pub fn message(&self) -> String {
        match self {
            Refusal::NoRuntime { path } => format!(
                "No PenguinScreen2 at {}. In Settings, under PenguinScreen2, download it again or press Use on a kept version.",
                path.display()
            ),
            Refusal::NoGame { path } => format!(
                "No game image at {}. Set the game in Settings.",
                path.display()
            ),
            Refusal::AlreadyRunning => {
                "Another launcher is already running. Close it first.".to_string()
            }
        }
    }
}

/// What happened.
// Not Clone: nothing in the workspace clones a Launched value. A caller that
// needs to keep what happened should hold the explained string, not the value.
#[derive(Debug)]
pub enum Launched {
    /// The game ran and stopped.
    Finished {
        end: SessionEnd,
        outcome: SessionOutcome,
        minutes: f64,
        /// Which pad went to which port, so the caller can report it.
        pads: Vec<(u8, String)>,
        /// True when the pad list came from the runtime rather than the built in
        /// scan, which is the only authoritative source.
        pads_authoritative: bool,
        /// Which user directory the session booted against.
        user_dir: UserDir,
        /// Whether the game was pointed at the active mods, and what that
        /// took. Never stops a launch; see [`ModsAtLaunch`].
        mods: ModsAtLaunch,
        /// The session record's id, which is what a capture is filed under.
        session_id: String,
        /// What the emulator's log said it booted, and what was recorded for
        /// that version. `None` for an emulator that writes no such log.
        booted: Option<BootRecord>,
    },
    /// Nothing was started, and this is why.
    Refused(Refusal),
}

/// What happened to the mods on the way to a launch.
///
/// Its own type rather than a `Result`, because a failure here is REPORTED
/// and the launch goes ahead. The worst case is stale button art or a stale
/// football over a game that runs, and refusing to start the game over that
/// would be the worse outcome. What must not happen is the failure being
/// swallowed, which is why this is carried in the launch result rather than
/// logged and dropped.
#[derive(Debug, Clone)]
pub enum ModsAtLaunch {
    Failed(String),
}

impl ModsAtLaunch {
    /// One line for a player, naming what the game is loading.
    pub fn explain(&self) -> String {
        match self {
            ModsAtLaunch::Failed(why) => format!("Mods were not applied: {why}"),
        }
    }
}

/// Everything written for a launch, reported so a caller can show it.
#[derive(Debug, Clone)]
pub struct WrittenConfig {
    pub files: Vec<PathBuf>,
    /// Files already holding the wanted values, so nothing was written.
    pub unchanged: Vec<PathBuf>,
    /// How many individual keys were set. Reported because "3 files written"
    /// used to mean "3 files replaced", which was the bug.
    pub keys_set: usize,
    pub pads: Vec<(u8, String)>,
    pub pads_authoritative: bool,
    /// Present when no controller could be found, so the caller can say so
    /// rather than launching silently into nothing.
    pub no_controller: bool,
    /// Which user directory this launch will boot against, and why.
    pub user_dir: UserDir,
    /// The emulator settings file and its full text after the merge, for a
    /// dry run to show. Set for PenguinScreen2.
    pub emulator_settings: Option<(PathBuf, String)>,
    /// The exact arguments the emulator will be started with. Set for
    /// PenguinScreen2.
    pub args: Vec<std::ffi::OsString>,
    /// Where the emulator will write this session's log. Set for PenguinScreen2.
    pub log_file: Option<PathBuf>,
    /// What the launcher did about controllers, in sentences for the player.
    /// Set for PenguinScreen2.
    pub pad_notes: Vec<String>,
}

/// What a PenguinScreen2 session's log said it booted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootRecord {
    pub log_file: PathBuf,
    pub facts: crate::game_profile::BootFacts,
    /// The version entry after the boot facts were merged into it. `None`
    /// when the log named no CRC, so there was nothing to record.
    pub recorded: Option<crate::game_profile::KnownVersion>,
}

impl Default for WrittenConfig {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            unchanged: Vec::new(),
            keys_set: 0,
            pads: Vec::new(),
            pads_authoritative: false,
            no_controller: false,
            // A path is required, and an empty one is obviously not a real
            // directory, so a caller that forgets to set it cannot mistake it
            // for a resolved one.
            user_dir: UserDir::Fresh(PathBuf::new()),
            emulator_settings: None,
            args: Vec::new(),
            log_file: None,
            pad_notes: Vec::new(),
        }
    }
}

/// Which PenguinScreen2 data folder a launch uses, and why.
///
/// A folder the player chose is never overridden. Otherwise the launcher's own
/// managed folder, which is reported as fresh until it holds the player's
/// settings and memory cards, because a first launch against an empty folder
/// looks the same as one that lost them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserDir {
    /// The caller named it.
    Chosen(PathBuf),
    /// Found beside an existing install.
    Existing(PathBuf),
    /// Nothing was found, so the launcher will use its own empty directory.
    Fresh(PathBuf),
}

impl UserDir {
    pub fn path(&self) -> &Path {
        match self {
            UserDir::Chosen(p) | UserDir::Existing(p) | UserDir::Fresh(p) => p,
        }
    }

    /// Whether this directory already holds the player's own content.
    pub fn is_populated(&self) -> bool {
        !matches!(self, UserDir::Fresh(_))
    }

    /// A sentence naming which directory is in use and why, so a launch that
    /// boots to defaults says so instead of looking broken.
    pub fn explain(&self) -> String {
        match self {
            UserDir::Chosen(p) => format!("Using the chosen user folder at {}.", p.display()),
            UserDir::Existing(p) => {
                format!("Using the existing user folder at {}.", p.display())
            }
            UserDir::Fresh(p) => format!(
                "No existing user folder was found, so a new empty one at {} \
                 will be used. Settings, memory cards and texture packs will \
                 not be present until one is set in Settings.",
                p.display()
            ),
        }
    }
}

/// The launch sequence.
#[derive(Debug)]
pub struct Session;

impl Session {
    /// Write every configuration file a launch needs, and report what was
    /// written. Split out from [`Session::run`] so a caller can offer a dry run
    /// without duplicating the order.
    pub fn prepare(platform: &Platform, req: &LaunchRequest) -> Result<WrittenConfig> {
        prepare_penguinscreen2(platform, req)
    }

    /// Start the game and block until it stops.
    ///
    /// Blocking is deliberate: something has to hold the lock and the session
    /// record for as long as the game runs, and that something is whoever
    /// called this. A window calls it off the interface thread.
    pub fn run(platform: &Platform, req: &LaunchRequest) -> Result<Launched> {
        if !req.runtime_exe.exists() {
            return Ok(Launched::Refused(Refusal::NoRuntime {
                path: req.runtime_exe.clone(),
            }));
        }
        if !req.game_path.exists() {
            return Ok(Launched::Refused(Refusal::NoGame {
                path: req.game_path.clone(),
            }));
        }

        // The lock, before anything is written or started, and waited for
        // rather than refused outright. The launcher takes this same lock for
        // its own background work; telling a player to close a launcher that
        // does not exist, and not starting their game, is the worse answer.
        // See [`Supervisor::acquire_waiting`].
        let Startup::Owner(supervisor) = Supervisor::acquire_waiting(platform)? else {
            return Ok(Launched::Refused(Refusal::AlreadyRunning));
        };
        let _ = supervisor.recover_unfinished()?;

        run_penguinscreen2(platform, req, supervisor)
    }
}

/// Said when no BIOS folder was ever given for a PlayStation 2 game.
pub const NO_BIOS_FOLDER: &str =
    "Choose the folder that holds your own PlayStation 2 BIOS, then try again.";

/// The folder the launcher runs PenguinScreen2 against: `-datapath` points
/// here, and PenguinScreen2 keeps its profile in `<this>/PenguinScreen2`.
/// The player's own PenguinScreen2 profile is never used.
pub fn managed_penguinscreen2_dir(platform: &Platform) -> Result<PathBuf> {
    Ok(platform
        .paths
        .data_root()?
        .join(DataDir::Runtime.relative())
        .join("penguinscreen2"))
}

/// Said when the BIOS chosen for a PlayStation 2 game is not a folder.
pub const BIOS_IS_NOT_A_FOLDER: &str =
    "The BIOS you chose is not a folder. Choose the folder that holds your own PlayStation 2 BIOS, not a file in it.";

/// Said when the BIOS folder's name holds a line break or another control
/// character, which the emulator settings file cannot hold.
pub const BIOS_NAME_HAS_A_CONTROL_CHARACTER: &str =
    "The BIOS folder's name contains a line break or another control character, which the emulator settings cannot hold. Rename the folder and choose it again.";

/// Said when the emulator settings already name the BIOS folder by a
/// relative path and no folder was chosen for this launch.
pub const BIOS_FOLDER_IS_RELATIVE: &str =
    "The emulator settings name the BIOS folder without its full location, so the launcher cannot tell which folder that is. Choose the folder that holds your own PlayStation 2 BIOS again.";

/// Said when the folder chosen for a PlayStation 2 launch, or the settings
/// file inside it, leads into the player's own emulator profile.
pub const USER_DIR_IS_YOUR_OWN_PROFILE: &str = "That folder holds your own PenguinScreen2 or PCSX2 settings. The launcher keeps its own copy of the emulator settings and never changes yours, so choose another folder or leave the choice empty.";

/// The player's own PenguinScreen2 and PCSX2 profiles, which a launch never
/// writes: the emulator's default profile folders under the configuration
/// folder (and the PCSX2 Flatpak's), and under Documents on Windows.
fn live_profile_roots() -> Vec<PathBuf> {
    #[cfg(test)]
    if let Some(roots) = LIVE_PROFILES_FOR_TEST.with(|r| r.borrow().clone()) {
        return roots;
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut config = Vec::new();
    if let Some(x) = var("XDG_CONFIG_HOME") {
        config.push(x);
    }
    if let Some(home) = var("HOME") {
        config.push(home.join(".config"));
        config.push(home.join(".var").join("app").join("net.pcsx2.PCSX2").join("config"));
    }
    if let Some(profile) = var("USERPROFILE") {
        config.push(profile.join("Documents"));
    }
    let mut roots = Vec::new();
    for c in config {
        for name in ["PenguinScreen2", "PCSX2"] {
            roots.push(c.join(name));
        }
    }
    roots
}

#[cfg(test)]
thread_local! {
    static LIVE_PROFILES_FOR_TEST: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// Stands in for the player's own profile folders on this test's thread, so
/// a test never comes near the real ones. `None` restores the real list.
#[cfg(test)]
pub(crate) fn set_live_profiles_for_test(roots: Option<Vec<PathBuf>>) {
    LIVE_PROFILES_FOR_TEST.with(|r| *r.borrow_mut() = roots);
}

/// Where a path really leads: every link in it followed, the last part
/// included even when what it names does not exist yet.
fn resolve_through_links(path: &Path, depth: u32) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    if depth < 40 {
        if let Ok(target) = std::fs::read_link(path) {
            let next = match path.parent() {
                Some(parent) => parent.join(target),
                None => target,
            };
            return resolve_through_links(&next, depth + 1);
        }
        if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            return resolve_through_links(parent, depth + 1).join(name);
        }
    }
    path.to_path_buf()
}

/// Refuse when any of `paths`, followed through every link, is or lies
/// inside one of the player's own profile folders.
fn refuse_live_profile(paths: &[PathBuf], roots: &[PathBuf]) -> Result<()> {
    let mut forms = Vec::new();
    for root in roots {
        if let Ok(abs) = std::path::absolute(root) {
            forms.push(resolve_through_links(&abs, 0));
            forms.push(abs);
        }
    }
    for p in paths {
        let Ok(abs) = std::path::absolute(p) else { continue };
        let real = resolve_through_links(&abs, 0);
        if forms.iter().any(|root| real.starts_with(root) || abs.starts_with(root)) {
            return Err(Error::player(USER_DIR_IS_YOUR_OWN_PROFILE));
        }
    }
    Ok(())
}

/// Refuse when any of `paths`, followed through every link, is or lies
/// inside the player's own PenguinScreen2 or PCSX2 profile: the check a
/// launch makes, for every other writer of the emulator's folders.
pub fn refuse_own_profile(paths: &[PathBuf]) -> Result<()> {
    refuse_live_profile(paths, &live_profile_roots())
}

/// The request with every path it names made absolute against the
/// launcher's own working folder.
///
/// PenguinScreen2 is started in its own folder, so a relative image, data
/// folder or log path handed to it would be read from there, not from where
/// the player named it: the image is not found, and the settings written for
/// the launch are not the ones the emulator reads.
fn with_absolute_paths(req: &LaunchRequest) -> Result<LaunchRequest> {
    let absolute = |p: &Path| std::path::absolute(p).map_err(|source| Error::Io { path: p.to_path_buf(), source });
    let mut out = req.clone();
    out.runtime_exe = absolute(&req.runtime_exe)?;
    out.game_path = absolute(&req.game_path)?;
    out.user_dir = req.user_dir.as_deref().map(absolute).transpose()?;
    out.bios_dir = req.bios_dir.as_deref().map(absolute).transpose()?;
    Ok(out)
}

/// The PenguinScreen2 half of [`Session::prepare`]: resolve the managed
/// folder, merge the keys a launch needs into its one settings file, and
/// work out the command line. Starts nothing.
fn prepare_penguinscreen2(platform: &Platform, req: &LaunchRequest) -> Result<WrittenConfig> {
    let req = &with_absolute_paths(req)?;
    crate::runtime::ensure_emulator_idle(&req.runtime_exe, req.profile.emulator)?;
    let user = match &req.user_dir {
        Some(chosen) => UserDir::Chosen(chosen.clone()),
        None => {
            let dir = managed_penguinscreen2_dir(platform)?;
            if dir.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini").is_file() {
                UserDir::Existing(dir)
            } else {
                UserDir::Fresh(dir)
            }
        }
    };
    let dir = user.path().to_path_buf();
    let inis = dir.join("PenguinScreen2").join("inis");
    let path = inis.join("PenguinScreen2.ini");
    // Before anything is created: neither the folder nor the settings file,
    // followed through every link, may lead into the player's own profile.
    refuse_live_profile(&[dir.join("PenguinScreen2"), path.clone()], &live_profile_roots())?;
    std::fs::create_dir_all(&inis).map_err(|source| Error::Io { path: inis.clone(), source })?;
    let existing = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(Error::Io { path: path.clone(), source }),
    };
    let bios = match &req.bios_dir {
        // Plain on Windows (`C:\...`, not `\\?\C:\...`), as first run wrote
        // it, so `[Folders] Bios` holds the path the emulator expects.
        Some(b) => Some(crate::first_run_ps2::canonical_plain(b).map_err(|source| Error::Io { path: b.clone(), source })?),
        None => None,
    };
    if let Some(b) = &bios {
        if !b.is_dir() {
            return Err(Error::player(BIOS_IS_NOT_A_FOLDER));
        }
    }
    let mut doc = IniDocument::parse(&existing);
    let mut overlay = crate::user_template::penguinscreen2_settings(bios.as_deref());
    // The texture pack lives in the player's own PenguinScreen2 folder, so the
    // emulator opened on its own finds it too: a pack still in the launcher's
    // folder moves there first (the emulator is idle, checked above), then the
    // launcher's copy of the emulator is pointed at the folder in use.
    let emulator_data = dir.join("PenguinScreen2");
    if let Some(note) = crate::mods::penguinscreen2::move_to_own_folder(&emulator_data, req.profile.game_id) {
        // A move that did not happen is a warning, so the launcher's log file
        // (warnings and up) keeps it beside what the window shows.
        if crate::player_ps2::read_chosen(&emulator_data).move_problem.is_some() {
            tracing::warn!("textures: {note}");
        } else {
            tracing::info!("textures: {note}");
        }
    }
    let textures = crate::mods::penguinscreen2::textures_root_in_use(&emulator_data, req.profile.game_id);
    if let Some(value) = crate::user_template::penguinscreen2_textures_folder(&emulator_data, &textures, doc.get("Folders", "Textures")) {
        // Key by key: the section may already hold the BIOS folder.
        for (section, keys) in crate::user_template::penguinscreen2_textures_folder_setting(value) {
            overlay.entry(section).or_default().extend(keys);
        }
    }
    if texture_mods_request(platform, &dir, req.profile, &req.game_path)?.is_some() {
        overlay.extend(crate::user_template::penguinscreen2_texture_settings());
    }
    // The graphics set chosen in Settings (Steam Deck when none was), key by
    // key after the texture keys, which replace their whole section: a key
    // the player set in PenguinScreen2 stays theirs, by the record beside the
    // file of the values the launcher last wrote.
    let graphics_record_path = inis.join(crate::graphics::RECORD_FILE);
    let saved_graphics = crate::settings::Settings::load(&crate::settings::settings_path(platform)?)
        .ok()
        .and_then(|s| s.graphics);
    let (preset, _) = crate::graphics::chosen(saved_graphics.as_deref());
    let graphics = crate::graphics::plan(&doc, &crate::graphics::Record::load(&graphics_record_path), preset);
    for (section, keys) in &graphics.overlay {
        overlay.entry(section.clone()).or_default().extend(keys.clone());
    }
    if !graphics.players.is_empty() {
        tracing::info!("graphics: {}; kept as set in PenguinScreen2: {}", preset.label(), graphics.players.join(", "));
    }
    let report = doc.merge(&overlay);
    let bios_key = doc.get("Folders", "Bios").map(str::trim).unwrap_or("").to_string();
    if bios_key.is_empty() {
        return Err(Error::player(NO_BIOS_FOLDER));
    }
    // A line break in a written path would start a new line, or a new
    // section, in the settings file.
    if bios_key.chars().any(char::is_control) {
        return Err(Error::player(BIOS_NAME_HAS_A_CONTROL_CHARACTER));
    }
    // Refused rather than rewritten: a relative folder is read by the
    // emulator against its own data folder, and the launcher does not guess
    // which folder of the player's that was.
    if !Path::new(&bios_key).is_absolute() {
        return Err(Error::player(BIOS_FOLDER_IS_RELATIVE));
    }
    // The pads: PenguinScreen2 binds none by itself, so the launcher writes
    // [Pad1] and [Pad2] from its own view of what SDL will see, with the SDL
    // hints the settings file gives PenguinScreen2. The record beside the
    // file says which ports the launcher wrote, so a port the player changed
    // since (even to the launcher's own table for another pad) stays theirs.
    let record_path = inis.join(crate::controller::ps2::RECORD_FILE);
    let record = crate::controller::ps2::Record::load(&record_path);
    // The tables the player saved with press-to-bind, by device.
    let saved = crate::controller::bind::Saved::load(&inis.join(crate::controller::bind::SAVED_FILE));
    // The pads as SDL itself sees them, started as PenguinScreen2 will start
    // it: its SDL release, its hints, its controller database.
    let sdl_setup = crate::sdl_input::Setup::new(Some(req.runtime_exe.clone()), Some(inis.clone()), Some(&doc));
    let (sdl_view, sdl_note) = crate::sdl_input::launch_view(&sdl_setup);
    let mut pad_plan = crate::controller::ps2::plan_with_saved(&sdl_view, &doc, &record, &saved);
    if let Some(note) = sdl_note {
        pad_plan.notes.insert(0, note);
    }
    let pad_keys = crate::controller::ps2::apply(&mut doc, &pad_plan);
    let mut written = WrittenConfig {
        user_dir: user.clone(),
        pads_authoritative: false,
        no_controller: pad_plan.no_controller(),
        pads: pad_plan.pads.clone(),
        pad_notes: pad_plan.notes.clone(),
        ..Default::default()
    };
    written.keys_set += pad_keys;
    let text = doc.render();
    if report.is_noop() && pad_keys == 0 && !existing.is_empty() {
        written.unchanged.push(path.clone());
    } else {
        if !existing.is_empty() {
            let original = path.with_extension("ini.launcher-original");
            if !original.exists() {
                std::fs::write(&original, &existing).map_err(|source| Error::Io { path: original.clone(), source })?;
            }
        }
        std::fs::write(&path, &text).map_err(|source| Error::Io { path: path.clone(), source })?;
        written.keys_set += report.updated.len() + report.added.len();
        written.files.push(path.clone());
    }
    // After the settings file, so the record never names a write that did
    // not happen.
    match pad_plan.record.save(&record_path) {
        Ok(true) => written.files.push(record_path),
        Ok(false) => {}
        Err(e) => {
            tracing::warn!("controller: could not write {}: {e}", record_path.display());
            pad_plan.notes.push(format!(
                "The launcher could not keep its note of the ports it bound ({e}), so next time it will treat them as \
                 set in PenguinScreen2 and leave them."
            ));
            written.pad_notes = pad_plan.notes.clone();
        }
    }
    // After the settings file too, for the same reason.
    match graphics.record.save(&graphics_record_path) {
        Ok(true) => written.files.push(graphics_record_path),
        Ok(false) => {}
        Err(e) => tracing::warn!("graphics: could not write {}: {e}", graphics_record_path.display()),
    }
    let log_file = dir.join("launcher-session.log");
    written.args = crate::runtime::penguinscreen2_args(&crate::runtime::PenguinScreen2Launch {
        data_dir: dir.clone(),
        log_file: log_file.clone(),
        fullscreen: req.fullscreen,
        image: req.game_path.clone(),
        pack_args: Vec::new(),
    });
    written.emulator_settings = Some((path, text));
    written.log_file = Some(log_file);
    Ok(written)
}

/// The SHA-256 of the image a session booted: its own bytes, kept by size
/// and time so an unchanged image is not hashed again. Never the hash of
/// another image recorded under the same version name.
fn booted_image_sha256(data_root: &Path, profile: &crate::game_profile::GameProfile, image: &Path) -> Option<String> {
    crate::game_profile::image_sha256(data_root, profile, image).ok()
}

/// The Deluxe version a session's image is: the version file the launcher
/// built it as, or `None` for an image the launcher did not build.
fn image_version(platform: &Platform, profile: &crate::game_profile::GameProfile, image: &Path) -> Option<String> {
    let data_root = platform.paths.data_root().ok()?;
    if crate::game_import::versions_dir(&data_root, profile) != image.parent()? {
        return None;
    }
    crate::kept_versions::version_of(&data_root, profile, image)
}

/// The texture mods a PenguinScreen2 session applies, from the launcher's
/// settings: `None` when the image is not a version the launcher built, or
/// that version's pack folder is not installed.
fn texture_mods_request(
    platform: &Platform,
    dir: &Path,
    profile: &crate::game_profile::GameProfile,
    image: &Path,
) -> Result<Option<crate::mods::penguinscreen2::ModsRequest>> {
    let Some(version) = image_version(platform, profile, image) else { return Ok(None) };
    let settings = crate::settings::Settings::load(&crate::settings::settings_path(platform)?)?;
    crate::mods::penguinscreen2::session_request(&settings, &dir.join("PenguinScreen2"), profile.game_id, &version)
}

/// What a launch knows about the image before it starts: its version, its
/// SHA-256 and its checked disc CRC.
type ImageCrc = (String, String, crate::game_profile::CrcCheck);

/// Before every boot of a version the launcher built: compute its disc CRC
/// from the image and check it against the update chain's CRC for that
/// exact image (kept by the import) and the CRC recorded for that exact
/// image ([`crate::game_profile::check_launch_crc`]); a mismatch refuses the
/// start. `None` for an image the launcher did not build.
fn check_image_crc(platform: &Platform, profile: &crate::game_profile::GameProfile, image: &Path) -> Result<Option<ImageCrc>> {
    if profile.boot_elf.is_none() {
        return Ok(None);
    }
    let Some(version) = image_version(platform, profile, image) else { return Ok(None) };
    let data_root = platform.paths.data_root()?;
    match crate::game_profile::check_launch_crc(&data_root, profile, image, &version)? {
        Ok((sha, check)) => Ok(Some((version, sha, check))),
        Err(e) => Err(Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))),
    }
}

/// The running PenguinScreen2's own vr-mods, where the launcher can read
/// them: the `resources/vr-mods` folder beside a program in a folder, or the
/// AppImage itself (its bundled `vr-mods` are read from inside it).
pub(crate) fn shipped_vrmods(runtime_exe: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if crate::appimage::is_appimage(runtime_exe) {
        out.push(runtime_exe.to_path_buf());
    }
    if let Some(bin) = runtime_exe.parent() {
        let dir = bin.join("resources").join("vr-mods");
        if dir.is_dir() {
            out.push(dir);
        }
    }
    out
}

/// The texture side of a PenguinScreen2 session, before the emulator starts:
/// the folder an earlier build composed retired, the version's JSGME mods
/// applied inside its pack folder, and its conversion file provided.
/// The launch arguments it returns are the texture pack option, empty unless
/// the build is PenguinScreen2 1.0 or later.
fn prepare_textures(platform: &Platform, supervisor: &Supervisor, req: &LaunchRequest, data_dir: &Path, crc: Option<&ImageCrc>) -> Result<Vec<std::ffi::OsString>> {
    use crate::mods::penguinscreen2 as pack;
    let emulator_data = data_dir.join("PenguinScreen2");
    for note in pack::retire_composed_folders(&pack::replacements_dir(&emulator_data, req.profile.game_id)) {
        tracing::info!("textures: {note}");
    }
    let settings = crate::settings::Settings::load(&crate::settings::settings_path(platform)?)?;
    match texture_mods_request(platform, data_dir, req.profile, &req.game_path)? {
        Some(mods) => {
            // Never stops the launch: a mod that cannot be applied is said,
            // and the game starts with the pack folder as it is.
            let (report, notes) = pack::apply_for_launch(supervisor, &mods);
            if let Some(report) = report {
                tracing::info!("{}", report.explain());
            }
            for note in notes {
                tracing::warn!("textures: {note}");
            }
        }
        None if !settings.texture_mods.is_empty() => {
            tracing::warn!("textures: this version's texture pack is not installed, so the JSGME mods turned on were not applied");
        }
        None => {}
    }
    // The exact version's pack, by the image's own hash (a CRC is shared by
    // several versions), passed as `-texturepack` to a PenguinScreen2 1.0 or
    // later; the conversion file only for such a build too.
    let data_root = platform.paths.data_root()?;
    let known = crate::game_profile::known_versions(&data_root, req.profile)?;
    let runtime_version = crate::ps2_version::runtime_version(&req.runtime_exe);
    if let Some(note) = crate::ps2_version::texture_note(&runtime_version) {
        tracing::warn!("textures: {note}");
    }
    let mut pack_args = Vec::new();
    if let Some((_, sha, _)) = crc {
        let pick = pack::launch_pack_for_image(&known, &settings, &emulator_data, req.profile.game_id, sha)?;
        let args = pack::launch_pack_args_for(pick.as_deref(), runtime_version.is_1_0_or_later());
        tracing::info!("textures: the pack for this version is {pick:?}; launch arguments {:?}", args);
        pack_args = args.into_iter().map(std::ffi::OsString::from).collect();
    }
    if let Some((version, _, check)) = crc {
        if let Ok(value) = u32::from_str_radix(&check.crc, 16) {
            let base = pack::conversion_pack_value(&pack::pack_base_for(&settings, version));
            let gate = gate_conversion(&emulator_data, &req.runtime_exe, &runtime_version, req.profile.game_id, version, value, &base);
            tracing::info!("{}", conversion_gate_line(&runtime_version, &check.crc, &gate));
            match gate {
                Ok(ConversionGate::Provided(outcome)) => tracing::info!("textures: conversion for CRC {}: {outcome:?}", check.crc),
                Ok(ConversionGate::Withheld(_)) => {}
                Err(e) => tracing::warn!("textures: {e}"),
            }
        }
    }
    Ok(pack_args)
}

/// What the launcher did with its conversion file for the PenguinScreen2
/// build's version ([`gate_conversion`]).
#[derive(Debug)]
pub(crate) enum ConversionGate {
    /// The build is 1.0 or later: what [`crate::mods::ps2_conversion::ensure_conversion`] found or did.
    Provided(crate::mods::ps2_conversion::ConversionOutcome),
    /// The build is older, or its version is unknown: no file was written,
    /// and these, the launcher's own files for the CRC, were removed. Such a
    /// build rejects the file ("invalid VR profile").
    Withheld(Vec<PathBuf>),
}

/// The conversion file for a PenguinScreen2 build of `runtime_version`: on
/// 1.0 or later, made sure of as before; otherwise none is written and the
/// launcher's own files that list `crc` are removed (never a file it did not
/// write).
pub(crate) fn gate_conversion(
    emulator_data: &Path,
    runtime_exe: &Path,
    runtime_version: &crate::ps2_version::RuntimeVersion,
    serial: &str,
    version: &str,
    crc: u32,
    pack_base: &str,
) -> Result<ConversionGate> {
    use crate::mods::ps2_conversion as conversion;
    if runtime_version.is_1_0_or_later() {
        let outcome = conversion::ensure_conversion(emulator_data, &shipped_vrmods(runtime_exe), serial, version, crc, pack_base)
            .map(ConversionGate::Provided);
        own_folder_conversion(emulator_data, runtime_exe, serial, version, crc, pack_base);
        outcome
    } else {
        conversion::remove_own_for_crc(emulator_data, serial, crc).map(ConversionGate::Withheld)
    }
}

/// Remove the launcher's own conversion files for a version that is no
/// longer kept: in the launcher's emulator folder and in the player's own
/// PenguinScreen2 folder (default `vrmods` only). A file the launcher did not
/// write, or wrote for another version, stays. Returns one sentence per
/// folder a file went from, or a problem.
pub fn remove_version_conversions(emulator_data: &Path, serial: &str, version: &str) -> Vec<String> {
    let mut roots = vec![emulator_data.to_path_buf()];
    if let (Some(own), Some(vrmods)) = (crate::player_ps2::own_data_root(emulator_data), crate::player_ps2::own_vrmods_root(emulator_data)) {
        if own != emulator_data && vrmods == own.join("vrmods") {
            roots.push(own);
        }
    }
    let mut out = Vec::new();
    for root in roots {
        match crate::mods::ps2_conversion::remove_conversion(&root, serial, version) {
            Ok(true) => out.push(format!(
                "removed the PenguinScreen2 conversion file for Deluxe {version} from {}",
                crate::mods::ps2_conversion::user_tier_dir(&root, serial).display()
            )),
            Ok(false) => {}
            Err(e) => out.push(format!("the PenguinScreen2 conversion file for Deluxe {version} stays: {e}")),
        }
    }
    out
}

/// The same conversion file in the player's own PenguinScreen2 folder
/// ([`crate::player_ps2`]), by the same rules (written only when no file the
/// emulator loads covers the version; never over a file the launcher did not
/// write; removed once the emulator ships one), so PenguinScreen2 opened from
/// its own shortcut knows the Deluxe version and names its pack. Which
/// PenguinScreen2 the player opens there is not known: the launcher judges
/// what it ships by its own PenguinScreen2. Only into the default `vrmods`
/// folder name; a player who moved it (`[Folders] VRMods`) is told, not
/// followed. Never stops a launch: a failure is logged.
fn own_folder_conversion(emulator_data: &Path, runtime_exe: &Path, serial: &str, version: &str, crc: u32, pack_base: &str) {
    let (Some(own), Some(vrmods)) = (crate::player_ps2::own_data_root(emulator_data), crate::player_ps2::own_vrmods_root(emulator_data)) else {
        return;
    };
    if own == emulator_data || crate::mods::penguinscreen2::seeded("no-own-conversion") {
        return;
    }
    if vrmods != own.join("vrmods") {
        tracing::info!(
            "textures: no conversion file in your own PenguinScreen2 folder: its vr-mods folder is {}, which the launcher \
             does not write",
            vrmods.display()
        );
        return;
    }
    match crate::mods::ps2_conversion::ensure_conversion(&own, &shipped_vrmods(runtime_exe), serial, version, crc, pack_base) {
        Ok(outcome) => tracing::info!("textures: conversion for CRC {crc:08X} in your own PenguinScreen2 folder: {outcome:?}"),
        Err(e) => tracing::warn!("textures: your own PenguinScreen2 folder: {e}"),
    }
}

/// The one log line that says which way [`gate_conversion`] went and why.
pub(crate) fn conversion_gate_line(
    runtime_version: &crate::ps2_version::RuntimeVersion,
    crc: &str,
    gate: &Result<ConversionGate>,
) -> String {
    use crate::ps2_version::RuntimeVersion;
    let why = match runtime_version {
        RuntimeVersion::Release(v) => format!("its release version is {v}"),
        dev @ RuntimeVersion::Dev { .. } => format!("its version is {}", dev.describe()),
        RuntimeVersion::Unknown(reason) => format!("its release version is unknown: {reason}"),
    };
    match gate {
        Ok(ConversionGate::Withheld(removed)) => format!(
            "textures: version gate for CRC {crc}: no conversion file and no -texturepack, because this PenguinScreen2 is \
             not 1.0 or later ({why}); the launcher's own conversion files removed: {}",
            removed.len()
        ),
        _ if runtime_version.is_1_0_or_later() => format!(
            "textures: version gate for CRC {crc}: the conversion file is provided and -texturepack is passed when the \
             pack folder is found, because this PenguinScreen2 is 1.0 or later ({why})"
        ),
        _ => format!(
            "textures: version gate for CRC {crc}: no conversion file and no -texturepack, because this PenguinScreen2 is \
             not 1.0 or later ({why}); the launcher's own conversion files could not all be removed"
        ),
    }
}

/// The PenguinScreen2 half of [`Session::run`], holding the lock it was given.
fn run_penguinscreen2(platform: &Platform, req: &LaunchRequest, supervisor: Box<Supervisor>) -> Result<Launched> {
    let req = &with_absolute_paths(req)?;
    // The disc's CRC first: a mismatch refuses before anything is written.
    let crc = check_image_crc(platform, req.profile, &req.game_path)?;
    let written = prepare_penguinscreen2(platform, req)?;
    for note in &written.pad_notes {
        tracing::warn!("controllers: {note}");
    }
    let pack_args = prepare_textures(platform, &supervisor, req, written.user_dir.path(), crc.as_ref())?;
    let log_file = written.log_file.clone().expect("prepare sets the log file");
    // This session's log only: the serial and CRC are read from it after.
    let _ = std::fs::remove_file(&log_file);
    let record = supervisor.begin(req.build)?;
    let handle = crate::runtime::launch_penguinscreen2(
        platform,
        &req.runtime_exe,
        &crate::runtime::PenguinScreen2Launch {
            data_dir: written.user_dir.path().to_path_buf(),
            log_file: log_file.clone(),
            fullscreen: req.fullscreen,
            image: req.game_path.clone(),
            pack_args,
        },
    )?;
    let exit = platform.processes.wait(handle)?;
    let finished = supervisor.finish(record, &exit)?;

    let facts = crate::game_profile::boot_facts_from_log(&std::fs::read_to_string(&log_file).unwrap_or_default());
    let mut recorded = None;
    if facts.crc.is_some() {
        let data_root = platform.paths.data_root()?;
        if let Some(sha) = booted_image_sha256(&data_root, req.profile, &req.game_path) {
            match crate::game_profile::record_version(
                &data_root,
                req.profile,
                crate::game_profile::KnownVersion { sha256: sha, version: None, serial: facts.serial.clone(), crc: facts.crc.clone() },
            ) {
                Ok(v) => recorded = Some(v),
                Err(e) => tracing::warn!("the booted version's CRC could not be recorded: {e}"),
            }
        }
    }
    drop(supervisor);

    let end = finished.end.clone().unwrap_or(SessionEnd::Exited { code: None });
    Ok(Launched::Finished {
        outcome: end.outcome(),
        end,
        minutes: finished.duration_ms().unwrap_or(0) as f64 / 60_000.0,
        pads: written.pads.clone(),
        pads_authoritative: false,
        user_dir: written.user_dir,
        mods: ModsAtLaunch::Failed(PS2_MODS_LATER.to_string()),
        session_id: finished.id.clone(),
        booted: Some(BootRecord { log_file, facts, recorded }),
    })
}

const PS2_MODS_LATER: &str = "this game's mods are not managed by the launcher yet";


// ---------------------------------------------------------------------------
// Paths a person typed
// ---------------------------------------------------------------------------

/// A path typed or pasted by a person, cleaned up.
///
/// Windows Explorer's "Copy as path" wraps the path in double quotes, and
/// the quotes come along when it is pasted into a box. The result is a path
/// that looks completely correct in every message and matches nothing on
/// disk, so the launcher refuses while printing the right path back:
///
///   No PenguinScreen2 at "C:\\...\\pscreen2-qt.exe". In Settings, under ...
///
/// That is a real refusal from a real session, and the emulator was there.
/// The only clue was the quotes in the message, which read as punctuation.
///
/// Strips ONE matching pair, because a second pair would be part of the name,
/// and trims whitespace, because a pasted path often carries a trailing space
/// or newline. An unbalanced quote is left alone: which half to drop would be
/// a guess, and guessing turns a typo into a different path.
pub fn user_path(text: &str) -> PathBuf {
    let trimmed = text.trim();
    let stripped = strip_pair(trimmed, '"');
    // Single quotes too: pasting out of a shell transcript brings those.
    PathBuf::from(strip_pair(stripped, '\'').trim())
}

/// One matching pair of `quote` from both ends, or the text unchanged.
fn strip_pair(text: &str, quote: char) -> &str {
    let mut chars = text.chars();
    match (chars.next(), chars.next_back()) {
        (Some(first), Some(last)) if first == quote && last == quote => {
            &text[first.len_utf8()..text.len() - last.len_utf8()]
        }
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(runtime: PathBuf, game: PathBuf) -> LaunchRequest {
        LaunchRequest {
            runtime_exe: runtime,
            game_path: game,
            fullscreen: true,
            build: GameBuild::Offline,
            mods_disabled: false,
            // Tests must never pick up whatever real install happens
            // to be on the machine running them.
            user_dir: Some(PathBuf::from("test-user-dir")),
            profile: &crate::game_profile::MADDEN09,
            bios_dir: None,
        }
    }

    /// A missing runtime is a state, not a crash, and the message has to say
    /// what to do about it.
    #[test]
    fn a_missing_runtime_is_refused_with_a_usable_message() {
        let p = Platform::detect();
        let r = req(
            PathBuf::from("does-not-exist.exe"),
            PathBuf::from("does-not-exist.iso"),
        );
        match Session::run(&p, &r).expect("refusal is not an error") {
            Launched::Refused(Refusal::NoRuntime { .. }) => {}
            other => panic!("expected a runtime refusal, got {other:?}"),
        }
        let msg = Refusal::NoRuntime {
            path: PathBuf::from("x"),
        }
        .message();
        assert!(msg.contains("Settings"), "no way forward given: {msg}");
    }

    /// The runtime is checked before the game, because a missing runtime makes
    /// the game path unverifiable anyway.
    #[test]
    fn a_present_runtime_with_no_game_is_refused_for_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pscreen2-qt.exe");
        std::fs::write(&exe, b"not really an exe").unwrap();
        let p = Platform::detect();
        let r = req(exe, dir.path().join("absent.iso"));
        match Session::run(&p, &r).expect("refusal is not an error") {
            Launched::Refused(Refusal::NoGame { .. }) => {}
            other => panic!("expected a game refusal, got {other:?}"),
        }
    }

    #[test]
    fn every_refusal_says_something_actionable() {
        for r in [
            Refusal::NoRuntime {
                path: PathBuf::from("a"),
            },
            Refusal::NoGame {
                path: PathBuf::from("b"),
            },
            Refusal::AlreadyRunning,
        ] {
            let m = r.message();
            assert!(m.len() > 20, "too terse to act on: {m}");
            assert!(m.ends_with('.'), "not a sentence: {m}");
        }
    }

    /// Falling back to an empty directory is a legitimate state and an
    /// indistinguishable one from the bug, so it has to announce itself.
    #[test]
    fn a_fresh_directory_says_what_will_be_missing() {
        let note = UserDir::Fresh(PathBuf::from("x")).explain();
        assert!(note.contains("memory cards"), "{note}");
        assert!(note.contains("Settings"), "{note}");
        assert!(!UserDir::Fresh(PathBuf::from("x")).is_populated());
        assert!(UserDir::Existing(PathBuf::from("x")).is_populated());
    }
    #[test]
    fn a_path_pasted_with_windows_copy_as_path_still_resolves() {
        // The real failure. Explorer's Copy as path wraps the path in quotes,
        // the quotes are pasted with it, and the result matches nothing while
        // looking perfect in every message the launcher prints.
        let clean = PathBuf::from("C:\\Games\\pscreen2-qt.exe");
        assert_eq!(user_path("C:\\Games\\pscreen2-qt.exe"), clean, "an unquoted path is untouched");
        assert_eq!(
            user_path("\"C:\\Games\\pscreen2-qt.exe\""),
            clean,
            "the quotes Copy as path adds must come off"
        );
        assert_eq!(
            user_path("   \"C:\\Games\\pscreen2-qt.exe\"  \n"),
            clean,
            "with the whitespace a paste carries"
        );
        assert_eq!(
            user_path("'C:\\Games\\pscreen2-qt.exe'"),
            clean,
            "and out of a shell transcript"
        );
    }

    #[test]
    fn an_unbalanced_quote_is_left_alone() {
        // Half stripping would turn a typo into a different path, and which
        // half to drop is a guess. Left as it is, so the refusal names what
        // was actually given.
        let given = "\"C:\\Games\\pscreen2-qt.exe";
        assert_eq!(user_path(given), PathBuf::from(given));
    }

    #[test]
    fn only_one_pair_comes_off() {
        // A second pair is part of the name. A launcher that kept stripping
        // would refuse a legal path.
        assert_eq!(
            user_path("\"\"C:\\Games\\pscreen2-qt.exe\"\""),
            PathBuf::from("\"C:\\Games\\pscreen2-qt.exe\"")
        );
    }
}
