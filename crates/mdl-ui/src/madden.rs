//! The Madden 09 Deluxe window: first run (PenguinScreen2 flow), Play,
//! Settings (the texture folder, the texture downloader button) and Mods (the
//! texture mod switches, the folders version prunes set aside).
//!
//! Every command here works on the Madden 09 Deluxe profile, so every launch
//! is a PenguinScreen2 launch (`-datapath`, `-batch`, `-logfile`, `--`,
//! image) and nothing else.

use std::path::{Path, PathBuf};

use mdl_core::first_run_ps2;
use mdl_core::game_profile::{GameProfile, MADDEN09};
use mdl_core::onboarding::{Advance, Environment, Next, Onboarding, PrepTask, Satisfaction, Stage};
use mdl_core::session::{Launched, Session};
use mdl_core::supervisor::SessionEnd;
use mdl_core::Platform;
use serde::Serialize;

/// The game this window runs.
pub const PROFILE: &GameProfile = &MADDEN09;

/// The one origin "Madden Deluxe" links open in the browser.
pub const DELUXE_SITE: &str = "https://github.com/maddendeluxe/";

fn s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn open_flow(p: &Platform) -> Result<Onboarding, String> {
    Onboarding::open(p, Environment::for_emulator(PROFILE.emulator)).map_err(s)
}

fn advance(a: mdl_core::Result<Advance>) -> Result<(), String> {
    match a.map_err(s)? {
        Advance::Recorded | Advance::AlreadyRecorded => Ok(()),
        Advance::Refused(r) => Err(r.message()),
    }
}

#[derive(Debug, Serialize)]
pub struct PadView {
    device: String,
    name: String,
}

#[derive(Debug, Serialize)]
pub struct ModView {
    name: String,
    on: bool,
}

/// One folder a version prune set aside (`kept_versions`: a removed pack's
/// `MODS/` and the player's own files in it), for the Mods tab's read-only
/// list.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KeptModsView {
    /// `launcher-kept_<pack folder>[_<n>]`.
    name: String,
    path: String,
    files: u64,
    bytes: u64,
}

/// One kept Deluxe version, for the Settings page's list.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DeluxeKeptView {
    version: String,
    disc: String,
    /// The version Play starts.
    plays: bool,
}

#[derive(Debug, Serialize)]
pub struct StateView {
    /// The stage to show, or "ready" once first run is complete.
    stage: String,
    position: usize,
    total: usize,
    stages: Vec<String>,
    data_root: String,
    emulator: Option<String>,
    deluxe_version: Option<String>,
    deluxe_image: Option<String>,
    stock_disc: Option<String>,
    bios_folder: Option<String>,
    memory_cards: Option<Vec<String>>,
    /// Cards copied but in no slot, and cards not copied, in one sentence.
    cards_note: Option<String>,
    controller: Option<String>,
    suggested_bios: Option<String>,
    suggested_cards: Vec<String>,
    pads: Vec<PadView>,
    pad_note: Option<String>,
    texture_folder: Option<String>,
    /// The player's own PenguinScreen2 folder the launcher uses (chosen in
    /// Settings, else the usual one), and whether it was chosen.
    own_ps2_folder: Option<String>,
    own_ps2_chosen: bool,
    /// Set while the texture pack is not yet in the player's own PenguinScreen2
    /// folder: why it has not moved (the last attempt's sentence), or that it
    /// moves at the next Play.
    pack_waiting_note: Option<String>,
    /// The next Play moves the pack first (it may take a minute across drives).
    pack_move_pending: bool,
    mods: Vec<ModView>,
    mods_note: Option<String>,
    /// The folders version prunes set aside, read only.
    kept_mods: Vec<KeptModsView>,
    /// Every kept Deluxe version, the one that plays marked.
    deluxe_kept: Vec<DeluxeKeptView>,
    downloader: Option<String>,
    cards_folder: String,
}

/// The Deluxe version that plays, and its disc: the disc in Settings when one
/// is set (the player's choice, or the newest an update built), else the one
/// first run built. Play starts that disc, so the version shown, the texture
/// mods, the roster card and the texture downloader follow it too.
fn playing(p: &Platform, sum: &mdl_core::onboarding::Summary, settings: &mdl_core::settings::Settings) -> Result<(Option<String>, Option<PathBuf>), String> {
    Ok(playing_in(&p.paths.data_root().map_err(s)?, sum, settings))
}

fn playing_in(data: &Path, sum: &mdl_core::onboarding::Summary, settings: &mdl_core::settings::Settings) -> (Option<String>, Option<PathBuf>) {
    let Some(disc) = settings.game_path.clone() else {
        return (sum.deluxe_version.clone(), sum.deluxe_image.clone());
    };
    // The kept stock copy is a disc, not a Deluxe version: no version, so no
    // Deluxe mods, roster card or downloader folder for it.
    let version = mdl_core::kept_versions::version_of(data, PROFILE, &disc)
        .or_else(|| if sum.deluxe_image.as_ref() == Some(&disc) { sum.deluxe_version.clone() } else { None })
        .filter(|v| !v.eq_ignore_ascii_case(mdl_core::game_import::STOCK_VERSION));
    (version, Some(disc))
}

/// The version shown, the mods and the roster card follow the disc Play
/// starts.
#[cfg(test)]
mod playing_tests {
    use super::*;

    #[test]
    fn the_version_that_plays_is_the_disc_in_settings_else_first_runs() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let first = mdl_core::game_import::version_file(data, PROFILE, "0.6");
        let newer = mdl_core::game_import::version_file(data, PROFILE, "0.6.1");
        let sum = mdl_core::onboarding::Summary {
            deluxe_version: Some("0.6".into()),
            deluxe_image: Some(first.clone()),
            ..Default::default()
        };
        let mut settings = mdl_core::settings::Settings::default();
        assert_eq!(playing_in(data, &sum, &settings), (Some("0.6".into()), Some(first.clone())), "nothing chosen: first run's");
        settings.game_path = Some(newer.clone());
        assert_eq!(playing_in(data, &sum, &settings), (Some("0.6.1".into()), Some(newer)), "an update or a choice since");
        settings.game_path = Some(first.clone());
        assert_eq!(playing_in(data, &sum, &settings), (Some("0.6".into()), Some(first)));
        let elsewhere = dir.path().join("my discs/Deluxe.iso");
        settings.game_path = Some(elsewhere.clone());
        assert_eq!(playing_in(data, &sum, &settings), (None, Some(elsewhere)), "a disc that is no kept version has no version");
        let stock = mdl_core::game_import::version_file(data, PROFILE, mdl_core::game_import::STOCK_VERSION);
        settings.game_path = Some(stock.clone());
        assert_eq!(playing_in(data, &sum, &settings), (None, Some(stock)), "the kept stock copy is no Deluxe version");
    }
}

fn state(p: &Platform) -> Result<StateView, String> {
    let flow = open_flow(p)?;
    let (stage, position, total) = match flow.next() {
        Next::Show { stage, position, total, .. } | Next::Reconcile { stage, position, total, .. } => {
            (stage.slug().to_string(), position, total)
        }
        Next::AlreadyComplete { .. } => ("ready".to_string(), 0, 0),
    };
    let sum = flow.summary();
    let shown = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string());
    let view = mdl_core::sdl_input::current_player_view(p);
    let pads: Vec<PadView> = view.gamepads().map(|pad| PadView { device: pad.device(), name: pad.name.clone() }).collect();
    let pad_note = match &view.source {
        mdl_core::devices::sdl::Source::Unsupported(why) => Some(why.clone()),
        _ if pads.is_empty() => Some("No controller is plugged in. One can be plugged in at any time before Play.".into()),
        _ => None,
    };
    let settings = load_settings(p)?;
    let (version, image) = playing(p, &sum, &settings)?;
    let (mods, mods_note) = mod_switches(p, &settings, version.as_deref());
    let mods_note = match (old_downloader_note(&texture_serial_dirs(p, &settings)), mods_note) {
        (Some(old), Some(note)) => Some(format!("{old} {note}")),
        (old, note) => old.or(note),
    };
    let data = p.paths.data_root().map_err(s)?;
    let managed = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?;
    let deluxe_kept = mdl_core::kept_versions::kept_discs(&data, PROFILE)
        .map_err(s)?
        .into_iter()
        .map(|(v, disc)| DeluxeKeptView { plays: image.as_ref() == Some(&disc), version: v, disc: disc.display().to_string() })
        .collect();
    Ok(StateView {
        stage,
        position,
        total,
        stages: flow.plan().iter().map(|p| p.stage.slug().to_string()).collect(),
        data_root: data.display().to_string(),
        // What Play starts: Settings wins when the player changed it since.
        emulator: shown(&settings.runtime_exe.clone().or(sum.emulator.clone())),
        deluxe_version: version,
        deluxe_image: shown(&image),
        stock_disc: shown(&sum.stock_disc),
        bios_folder: shown(&sum.bios_folder),
        memory_cards: sum.memory_cards.clone(),
        cards_note: first_run_ps2::cards_sentence(
            &first_run_ps2::CardCopy {
                copied: sum.memory_cards.clone().unwrap_or_default(),
                kept: sum.memory_cards_kept.clone(),
                not_copied: sum.memory_cards_not_copied.clone(),
            },
            &first_run_ps2::slot_cards(&managed),
        ),
        controller: sum.controller.clone().or(sum.no_controller_because.clone().map(|b| format!("none ({b})"))),
        suggested_bios: first_run_ps2::suggested_bios_folder().map(|p| p.display().to_string()),
        suggested_cards: first_run_ps2::suggested_card_folders().iter().map(|p| p.display().to_string()).collect(),
        pads,
        pad_note,
        texture_folder: settings.texture_install_dir.as_ref().map(|p| p.display().to_string()),
        own_ps2_folder: mdl_core::player_ps2::own_data_root(&managed.join("PenguinScreen2")).map(|p| p.display().to_string()),
        own_ps2_chosen: mdl_core::player_ps2::read_chosen(&managed.join("PenguinScreen2")).folder.is_some(),
        pack_waiting_note: pack_waiting_note(&managed.join("PenguinScreen2")),
        pack_move_pending: mdl_core::player_ps2::pack_waiting(&managed.join("PenguinScreen2"), PROFILE.game_id).is_some(),
        mods,
        mods_note,
        kept_mods: kept_mods(p, &settings),
        deluxe_kept,
        downloader: mdl_core::texture_downloader::installed(&mdl_core::texture_downloader::root(&data)).map(|i| i.tag),
        cards_folder: first_run_ps2::managed_cards_dir(&managed).display().to_string(),
    })
}

fn settings_file(p: &Platform) -> Result<PathBuf, String> {
    mdl_core::settings::settings_path(p).map_err(s)
}

fn load_settings(p: &Platform) -> Result<mdl_core::settings::Settings, String> {
    mdl_core::settings::Settings::load(&settings_file(p)?).map_err(s)
}

/// The JSGME texture mods the installed pack carries, each with its switch.
/// The JSGME mods the player can switch, read where the launch reads them
/// (`mods::penguinscreen2::mods_root`: the mods folder the settings name, else
/// the one beside the folder the downloader installed into, else the one the
/// downloader keeps beside this version's pack in PenguinScreen2's folder).
fn mod_switches(p: &Platform, settings: &mdl_core::settings::Settings, version: Option<&str>) -> (Vec<ModView>, Option<String>) {
    match mdl_core::session::managed_penguinscreen2_dir(p) {
        Ok(d) => mod_switches_in(&d.join("PenguinScreen2"), settings, version),
        Err(e) => (Vec::new(), Some(e.to_string())),
    }
}

/// [`mod_switches`] for the emulator data folder `emulator_data`.
fn mod_switches_in(emulator_data: &Path, settings: &mdl_core::settings::Settings, version: Option<&str>) -> (Vec<ModView>, Option<String>) {
    use mdl_core::mods::penguinscreen2 as pack;
    let base = pack::pack_base_for(settings, version.unwrap_or_default());
    let root = pack::mods_root(settings, emulator_data, PROFILE.game_id, &base);
    if !root.is_dir() {
        return (
            Vec::new(),
            Some(format!("No texture mods folder yet ({}). Install the texture pack with the texture downloader.", root.display())),
        );
    }
    match mdl_core::jsgme::deluxe_mod_names(&root) {
        Ok(names) if names.is_empty() => (Vec::new(), Some(format!("The mods folder {} has no mods.", root.display()))),
        Ok(names) => (
            names.into_iter().map(|n| ModView { on: settings.texture_mods.contains(&n), name: n }).collect(),
            None,
        ),
        Err(e) => (Vec::new(), Some(e.to_string())),
    }
}

/// The launcher's own copy of the emulator's `textures/<serial>/` folder, and
/// the one in use when that is another (the player's own PenguinScreen2
/// folder, where the pack lives once moved).
fn managed_serial_dirs(p: &Platform) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(managed) = mdl_core::session::managed_penguinscreen2_dir(p) {
        let emulator_data = managed.join("PenguinScreen2");
        let own = mdl_core::mods::penguinscreen2::launcher_serial_textures_dir(&emulator_data, PROFILE.game_id);
        let in_use = mdl_core::mods::penguinscreen2::serial_textures_dir(&emulator_data, PROFILE.game_id);
        dirs.push(own.clone());
        if in_use != own {
            dirs.push(in_use);
        }
    }
    dirs
}

/// The `textures/<serial>/` folders a texture downloader may have installed
/// into: the launcher's own PenguinScreen2 textures folder, the one in use
/// (the player's own PenguinScreen2 folder) and the texture folder the
/// settings name.
fn texture_serial_dirs(p: &Platform, settings: &mdl_core::settings::Settings) -> Vec<PathBuf> {
    let mut dirs = managed_serial_dirs(p);
    if let Some(installed) = &settings.texture_install_dir {
        dirs.push(installed.join(PROFILE.game_id));
    }
    dirs
}

/// The folder the texture downloader keeps a player's own textures in; its
/// sync never touches it, and neither does any sentence here.
const USER_CUSTOMS: &str = "user-customs";

/// What the texture downloader before v2.0.7 left in `serial_dir`
/// (`textures/<serial>/`): `09JSGME.exe` directly there and the pack's files
/// loose in `replacements/`, not in a `<base>--v<version>` folder.
/// PenguinScreen2 loads only such a folder, so it never loads these. Only reads.
struct OldLayout {
    /// The loose entries in `replacements/`, by name, sorted; never a pack
    /// folder, a hidden or set-aside name, or `user-customs`.
    loose: Vec<String>,
    /// Whether `replacements/user-customs` is there.
    user_customs: bool,
    /// The pack folders in `replacements/` (a later downloader's), sorted.
    packs: Vec<String>,
    /// The entries directly in `serial_dir` that a pack's side folder
    /// (`<serial>/<base>/`) also holds under the same name: the older
    /// downloader's copies of what the later one put there. Sorted.
    copies: Vec<String>,
}

fn old_downloader_layout(serial_dir: &Path) -> Option<OldLayout> {
    use mdl_core::mods::penguinscreen2 as pack;
    if !serial_dir.join("09JSGME.exe").is_file() {
        return None;
    }
    let mut out = OldLayout { loose: Vec::new(), user_customs: false, packs: Vec::new(), copies: Vec::new() };
    for e in std::fs::read_dir(serial_dir.join("replacements")).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with(KEPT_PREFIX) {
            continue;
        }
        if name == USER_CUSTOMS {
            out.user_customs = true;
        } else if pack::is_pack_folder_name(&name) {
            out.packs.push(name);
        } else {
            out.loose.push(name);
        }
    }
    if out.loose.is_empty() {
        return None;
    }
    out.loose.sort();
    out.packs.sort();
    for p in &out.packs {
        let Some((base, _)) = p.split_once("--v") else { continue };
        let Ok(side) = std::fs::read_dir(serial_dir.join(base)) else { continue };
        for e in side.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if std::fs::symlink_metadata(serial_dir.join(&name)).is_ok() && !out.copies.contains(&name) {
                out.copies.push(name);
            }
        }
    }
    out.copies.sort();
    Some(out)
}

/// The Mods page's sentence for what an older texture downloader installed.
/// The launcher moves and deletes nothing: before a later downloader's pack
/// is there it says to install again; after, it names what the older one
/// left, which the game does not load and the player may delete.
fn old_downloader_note(serial_dirs: &[PathBuf]) -> Option<String> {
    let (dir, old) = serial_dirs.iter().find_map(|d| old_downloader_layout(d).map(|o| (d, o)))?;
    let keep = if old.user_customs {
        " Keep replacements/user-customs: it holds your own textures."
    } else {
        ""
    };
    if old.packs.is_empty() {
        return Some(format!(
            "The texture pack in {} was installed by an older texture downloader (before v2.0.7), in a layout \
             PenguinScreen2 does not load, so the game shows its own textures. Press Texture downloader to install it \
             again: a downloader from v2.0.7 on installs the folder PenguinScreen2 loads.{keep}",
            dir.display()
        ));
    }
    let beside = if old.copies.is_empty() { String::new() } else { format!("; and in {}: {}", dir.display(), old.copies.join(", ")) };
    Some(format!(
        "The texture pack {} is installed and is the one PenguinScreen2 loads. An older texture downloader's copy is \
         still in {}, which the game does not load, so you can delete it to free space, unless you put files of your own \
         in these folders: in replacements: {}{beside}.{keep}",
        old.packs.join(", "),
        dir.display(),
        old.loose.join(", ")
    ))
}

#[cfg(test)]
mod old_downloader_note_tests {
    use super::old_downloader_note;
    use std::fs;

    #[test]
    fn only_the_old_layout_gets_the_sentence_and_nothing_moves() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("SLUS-21770");
        let dirs = vec![serial.clone()];
        assert_eq!(old_downloader_note(&dirs), None, "no folder");

        // The layout v2.0.7 installs: a named pack folder, 09JSGME.exe beside the pack, not in <serial>/.
        fs::create_dir_all(serial.join("replacements/madden09deluxe-0-7--v20261214-d30a1d5-main")).unwrap();
        fs::create_dir_all(serial.join("madden09deluxe-0-7/MODS")).unwrap();
        fs::write(serial.join("madden09deluxe-0-7/09JSGME.exe"), b"x").unwrap();
        assert_eq!(old_downloader_note(&dirs), None, "the v2.0.7 layout");

        // 09JSGME.exe in <serial>/ with only named or set-aside folders in replacements/: not the old layout.
        fs::write(serial.join("09JSGME.exe"), b"x").unwrap();
        fs::create_dir_all(serial.join("replacements/launcher-kept_old")).unwrap();
        assert_eq!(old_downloader_note(&dirs), None, "no loose pack files");

        // The layout v2.0.6 installs: loose files in replacements/.
        fs::write(serial.join("replacements/abc123.dds"), b"x").unwrap();
        // (A named pack folder is already there, so the sentence names the old copy.)
        let note = old_downloader_note(&dirs).expect("the old layout gets the sentence");
        assert!(note.contains(&serial.display().to_string()) && note.contains("in replacements: abc123.dds"), "{note}");
        assert!(serial.join("replacements/abc123.dds").is_file() && serial.join("09JSGME.exe").is_file(), "nothing moved");
    }

    /// Loose files with no `09JSGME.exe` in `textures/<serial>/` are not the
    /// older downloader's: no sentence.
    #[test]
    fn loose_files_without_the_old_mark_get_no_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("SLUS-21770");
        fs::create_dir_all(serial.join("replacements/teams")).unwrap();
        fs::write(serial.join("replacements/abc123.dds"), b"x").unwrap();
        assert_eq!(old_downloader_note(&[serial]), None);
    }

    /// Before a later downloader's pack: install again. After (the old copy
    /// still beside it, as the Steam Machine run of v2.0.7 over v2.0.6 left
    /// it): name the old copy, never the pack, user-customs, the emulator's
    /// or the player's own folders.
    #[test]
    fn after_a_reinstall_the_sentence_names_only_the_old_copy() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("SLUS-21770");
        let dirs = vec![serial.clone()];
        for f in ["09JSGME.exe", "JSGME README.txt"] {
            fs::create_dir_all(&serial).unwrap();
            fs::write(serial.join(f), b"x").unwrap();
        }
        for d in ["MODS", "alternates", "dumps", "my own", "replacements/- gear", "replacements/teams", "replacements/user-customs"] {
            fs::create_dir_all(serial.join(d)).unwrap();
        }
        let before = old_downloader_note(&dirs).unwrap();
        assert!(before.contains("Press Texture downloader") && before.contains("Keep replacements/user-customs"), "{before}");

        let pack = "madden09deluxe-0-7--v20261214-d30a1d5-main";
        fs::create_dir_all(serial.join("replacements").join(pack)).unwrap();
        for d in ["MODS", "alternates"] {
            fs::create_dir_all(serial.join("madden09deluxe-0-7").join(d)).unwrap();
        }
        for f in ["09JSGME.exe", "JSGME README.txt", "only-in-the-new-side-folder.txt"] {
            fs::write(serial.join("madden09deluxe-0-7").join(f), b"x").unwrap();
        }
        let after = old_downloader_note(&dirs).unwrap();
        assert!(!after.contains("Press Texture downloader"), "{after}");
        assert!(after.contains(&format!("The texture pack {pack} is installed")), "{after}");
        assert!(after.contains("in replacements: - gear, teams;"), "{after}");
        assert!(after.contains("unless you put files of your own in these folders"), "{after}");
        assert!(after.contains(": 09JSGME.exe, JSGME README.txt, MODS, alternates."), "{after}");
        assert!(after.contains("Keep replacements/user-customs"), "{after}");
        for never in ["dumps", "my own", "madden09deluxe-0-7,", "user-customs,", "only-in-the-new-side-folder"] {
            assert!(!after.contains(never), "{never:?} named: {after}");
        }
        assert!(serial.join("replacements/teams").is_dir() && serial.join("MODS").is_dir(), "nothing moved");
    }
}

/// The name a version prune gives the folder it sets a removed pack's player
/// files aside in: `textures/<serial>/launcher-kept_<pack folder>[_<n>]/`
/// (`mdl_core::kept_versions`).
pub const KEPT_PREFIX: &str = "launcher-kept_";

/// The set-aside folders for this game: in the launcher's own PenguinScreen2
/// textures folder (where a prune puts them) and in the texture folder the
/// settings name, when that is another folder.
fn kept_mods(p: &Platform, settings: &mdl_core::settings::Settings) -> Vec<KeptModsView> {
    let mut serial_dirs = managed_serial_dirs(p);
    if let Some(installed) = &settings.texture_install_dir {
        serial_dirs.push(installed.join(PROFILE.game_id));
    }
    kept_mods_in(&serial_dirs)
}

/// [`kept_mod_folders`] of each `textures/<serial>/` folder, a folder named
/// twice (the same folder by another path) listed once.
fn kept_mods_in(serial_dirs: &[PathBuf]) -> Vec<KeptModsView> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for dir in serial_dirs {
        let real = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        out.extend(kept_mod_folders(dir));
    }
    out
}

/// The `launcher-kept_*` folders directly in `serial_dir`, by name, each with
/// its file count and bytes. Only reads; never follows a link (a link named
/// like one is not listed, and a link inside one is not counted).
fn kept_mod_folders(serial_dir: &Path) -> Vec<KeptModsView> {
    let Ok(entries) = std::fs::read_dir(serial_dir) else { return Vec::new() };
    let mut out: Vec<KeptModsView> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if !name.starts_with(KEPT_PREFIX) || !e.file_type().ok()?.is_dir() {
                return None;
            }
            let path = e.path();
            let (files, bytes) = files_and_bytes(&path);
            Some(KeptModsView { name, path: path.display().to_string(), files, bytes })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Regular files under `root` and their bytes, never following a link.
fn files_and_bytes(root: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => {
                    files += 1;
                    bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                }
                _ => {}
            }
        }
    }
    (files, bytes)
}

fn blocking<T: Send + 'static>(f: impl FnOnce(&Platform) -> Result<T, String> + Send + 'static) -> impl std::future::Future<Output = Result<T, String>> {
    async move {
        tauri::async_runtime::spawn_blocking(move || f(&Platform::detect()))
            .await
            .map_err(|e| format!("The step stopped unexpectedly: {e}"))?
    }
}

#[tauri::command]
pub async fn m09_state() -> Result<StateView, String> {
    blocking(state).await
}

#[tauri::command]
pub async fn m09_welcome() -> Result<StateView, String> {
    blocking(|p| {
        let mut f = open_flow(p)?;
        advance(f.reach(Stage::Welcome))?;
        advance(f.satisfy(Stage::Welcome, Satisfaction::Acknowledged))?;
        state(p)
    })
    .await
}

#[tauri::command]
pub async fn m09_choose_emulator(path: String) -> Result<StateView, String> {
    blocking(move |p| {
        let exe = first_run_ps2::check_emulator(Path::new(&path)).map_err(s)?;
        let mut f = open_flow(p)?;
        advance(f.satisfy(Stage::Emulator, Satisfaction::EmulatorChosen { path: exe.clone() }))?;
        // Kept in Settings too, where Play and the command line read it.
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.runtime_exe = Some(exe);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// First run without a PenguinScreen2 of the player's own: download, check
/// and keep the newest release (as Settings' "Download and keep it" does),
/// then choose it, exactly as choosing the program by hand would.
#[tauri::command]
pub async fn m09_ps2_first_run() -> Result<StateView, String> {
    blocking(|p| {
        use mdl_core::ps2_release as pr;
        let root = pr::root(&p.paths.data_root().map_err(s)?);
        let http = ps2_http();
        let release = pr::latest(&http, &pr::source(None), ps2_os()?).map_err(s)?;
        let kept = pr::install(&http, &root, &release).map_err(s)?;
        let exe = first_run_ps2::check_emulator(&kept.program).map_err(s)?;
        let mut f = open_flow(p)?;
        advance(f.satisfy(Stage::Emulator, Satisfaction::EmulatorChosen { path: exe.clone() }))?;
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.runtime_exe = Some(exe);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// The stock disc: checked against the update chain, the newest Deluxe
/// version built from it into its own file. Takes minutes (a download and a
/// patch of a 4 GB image).
#[tauri::command]
pub async fn m09_stock_disc(path: String) -> Result<StateView, String> {
    blocking(move |p| {
        let stock = PathBuf::from(&path);
        let done = first_run_ps2::build_deluxe(p, PROFILE, &stock, |stage| tracing_line(stage)).map_err(s)?;
        let mut f = open_flow(p)?;
        advance(f.satisfy(
            Stage::StockDisc,
            Satisfaction::DeluxeBuilt { stock, version: done.version, image: done.path.clone(), sha256: done.sha256 },
        ))?;
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.game_path = Some(done.path);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// The release's roster card, installed into the launcher's PenguinScreen2
/// folder right after the memory card step (so the player's own cards are
/// copied first and keep their names and slots), before that folder's first
/// boot. Settings' "Install the release's roster card" runs it again. `use_ejected_slot` is the player's Yes to the core's
/// ejected-slot question (`version_files::EJECTED_SLOT_{1,2}_QUESTION`): the
/// page's `M09EjectedSlot.answer` runs this again with `useEjectedSlot: true`
/// when the first try answers the question. Says what happened.
#[tauri::command]
pub async fn m09_roster_card(use_ejected_slot: Option<bool>) -> Result<String, String> {
    blocking(move |p| roster_card_blocking(p, use_ejected_slot.unwrap_or(false))).await
}

pub fn roster_card_blocking(p: &Platform, use_ejected_slot: bool) -> Result<String, String> {
    let f = open_flow(p)?;
    let sum = f.summary();
    let settings = load_settings(p)?;
    let version = playing(p, &sum, &settings)?.0.ok_or("No Deluxe version is built yet.")?;
    let emu = settings.runtime_exe.or(sum.emulator).ok_or("No PenguinScreen2 program is set. Choose it first.")?;
    let data_root = p.paths.data_root().map_err(s)?;
    let Some(dir) = mdl_core::game_import::fetch_release_dir(&data_root, PROFILE, &version).map_err(s)? else {
        return Ok(format!("No release of the team names version {version}, so there is no roster card to install."));
    };
    let managed = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?;
    let report = mdl_core::game_import::install_release_card(&emu, &managed.join("PenguinScreen2"), PROFILE, &version, &dir, use_ejected_slot)
        .map_err(|e| e.to_string())?;
    Ok(match report {
        Some(r) => r.explain().join(" "),
        None => "This version's release has no roster card.".to_string(),
    })
}

fn tracing_line(stage: &str) {
    eprintln!("import: {stage}");
}

#[tauri::command]
pub async fn m09_bios_folder(path: String) -> Result<StateView, String> {
    blocking(move |p| {
        let folder = first_run_ps2::check_bios_folder(Path::new(&path)).map_err(s)?;
        let mut f = open_flow(p)?;
        advance(f.satisfy(Stage::BiosFolder, Satisfaction::BiosFolder { folder }))?;
        state(p)
    })
    .await
}

/// Copy the player's memory cards in (`from` given), or decline (`from`
/// absent). Nothing in the launcher's folder is ever replaced.
#[tauri::command]
pub async fn m09_memory_cards(from: Option<String>) -> Result<StateView, String> {
    blocking(move |p| {
        let mut f = open_flow(p)?;
        match from {
            Some(from) => {
                let managed = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?;
                let from = PathBuf::from(from);
                let done = first_run_ps2::copy_cards(&from, &first_run_ps2::managed_cards_dir(&managed)).map_err(s)?;
                advance(f.satisfy(Stage::MemoryCards, Satisfaction::CardsCopied { from, copied: done.copied, kept: done.kept, not_copied: done.not_copied }))?;
            }
            None => advance(f.satisfy(Stage::MemoryCards, Satisfaction::CardsDeclined))?,
        }
        state(p)
    })
    .await
}

/// The controller: the pad the launcher will bind to port 1 (PenguinScreen2's
/// own layout is written on every Play), or none for now.
#[tauri::command]
pub async fn m09_controller() -> Result<StateView, String> {
    blocking(|p| {
        let mut f = open_flow(p)?;
        let view = mdl_core::sdl_input::current_player_view(p);
        let answer = match view.gamepads().next() {
            Some(pad) => Satisfaction::Controller {
                device: format!("{} ({})", pad.device(), pad.name),
                family: mdl_core::controller::DeviceFamily::Generic,
                port: 0,
            },
            None => Satisfaction::NoController { because: "no controller was plugged in during setup".into() },
        };
        advance(f.satisfy(Stage::ControllerSetup, answer))?;
        state(p)
    })
    .await
}

#[tauri::command]
pub async fn m09_updates(automatic: bool) -> Result<StateView, String> {
    blocking(move |p| {
        let mut f = open_flow(p)?;
        advance(f.reach(Stage::Updates))?;
        advance(f.satisfy(Stage::Updates, Satisfaction::Updates { automatic }))?;
        state(p)
    })
    .await
}

/// Preparation: write the launcher's PenguinScreen2 settings (the BIOS
/// folder, no wizard, no stop prompt, the pads), check them, then show Ready.
#[tauri::command]
pub async fn m09_prepare() -> Result<StateView, String> {
    blocking(|p| {
        let mut f = open_flow(p)?;
        let sum = f.summary();
        let (Some(emu), Some(image), Some(bios)) = (sum.emulator, sum.deluxe_image, sum.bios_folder) else {
            return Err("Answer the earlier steps first.".into());
        };
        advance(f.reach(Stage::Preparation))?;
        let problems = first_run_ps2::prepare(p, PROFILE, &emu, &image, &bios).map_err(s)?;
        advance(f.record_task(PrepTask::WriteConfig))?;
        if !problems.is_empty() {
            return Err(format!("The settings were written but are not right: {}", problems.join(" ")));
        }
        advance(f.record_task(PrepTask::CheckEverything))?;
        advance(f.satisfy(Stage::Preparation, Satisfaction::Prepared))?;
        advance(f.reach(Stage::Completion))?;
        state(p)
    })
    .await
}

#[tauri::command]
pub async fn m09_finish() -> Result<StateView, String> {
    blocking(|p| {
        let mut f = open_flow(p)?;
        advance(f.finish())?;
        state(p)
    })
    .await
}

/// What Play is given: the program and image first run chose (Settings wins
/// when the player changed them since).
fn play_inputs(p: &Platform) -> Result<(PathBuf, PathBuf), String> {
    let f = open_flow(p)?;
    if !f.is_complete() {
        return Err("Finish setting up first.".into());
    }
    let sum = f.summary();
    let settings = load_settings(p)?;
    let emu = settings.runtime_exe.or(sum.emulator).ok_or("No PenguinScreen2 program is set. In Settings, under PenguinScreen2, download it or press Use on a kept version.")?;
    let image = settings.game_path.or(sum.deluxe_image).ok_or("No Deluxe version is built yet.")?;
    Ok((emu, image))
}

/// "after 2 minutes", "after 1 minute", "after less than a minute": the same
/// threshold as `minutes()` in `ui/shell.js` (under 1 is under a minute), so
/// the message and the page agree, and one minute is singular.
pub(crate) fn after_minutes(minutes: f64) -> String {
    if minutes < 1.0 {
        return "after less than a minute".to_string();
    }
    let n = minutes.round() as u64;
    if n == 1 { "after 1 minute".to_string() } else { format!("after {n} minutes") }
}

/// Run `run` (the game session) holding the launch guard as a game session, so
/// content updates are held off while the game runs. The guard is taken in the
/// thread that runs the session and dropped when `run` returns or panics. When
/// an update holds the guard, or a game already runs, `run` is never called and
/// the guard's own refusal is returned.
pub(crate) fn held_as_game_session<T>(run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _session = crate::LaunchGuard::acquire_session()?;
    run()
}

/// Play: boot the Deluxe version in PenguinScreen2 and wait for it to close.
/// The BIOS folder is not passed, so a folder PenguinScreen2 adopted since
/// first run (its `~/PS2-BIOS` drop folder) is left as the emulator wrote it.
pub fn play_blocking(p: &Platform) -> Result<String, String> {
    let (emu, image) = play_inputs(p)?;
    let req = first_run_ps2::launch_request(PROFILE, &emu, &image, None, false);
    match held_as_game_session(|| Session::run(p, &req).map_err(s))? {
        Launched::Refused(r) => Err(r.message()),
        Launched::Finished { end, minutes, .. } => Ok(match end {
            SessionEnd::Exited { code: Some(0) } => format!("The game closed normally {}.", after_minutes(minutes)),
            SessionEnd::Exited { code } => format!("The game exited with status {}.", code.unwrap_or(-1)),
            SessionEnd::Crashed { detail } => format!("PenguinScreen2 stopped unexpectedly: {detail}"),
            other => format!("The game ended: {other:?}"),
        }),
    }
}

#[tauri::command]
pub async fn m09_play() -> Result<String, String> {
    blocking(play_blocking).await
}

/// A texture mod's switch: on or off for this game. Applied the next time
/// Play starts the game (the launcher composes the pack before PenguinScreen2
/// starts), so a change while the game runs needs a restart.
#[tauri::command]
pub async fn m09_set_mod(name: String, on: bool) -> Result<StateView, String> {
    blocking(move |p| {
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        let version = playing(p, &open_flow(p)?.summary(), &settings)?.0;
        let (mods, _) = mod_switches(p, &settings, version.as_deref());
        if !mods.iter().any(|m| m.name == name) {
            return Err(format!("There is no texture mod called {name:?} in the installed pack."));
        }
        settings.texture_mods.retain(|m| m != &name);
        if on {
            settings.texture_mods.push(name);
        }
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// The cheats list for the version that plays: `cheats` absent and `note`
/// saying why when there is none.
#[derive(Debug, Serialize)]
pub struct CheatsView {
    cheats: Option<Vec<mdl_core::cheats::CheatState>>,
    off_for_this_game: bool,
    note: Option<String>,
}

/// The version that plays, its emulator folder, its CRC and the release's
/// cheats for it. The release's zip is downloaded once into
/// `<data>/games/madden09/releases/<tag>/`; without a connection, a zip
/// downloaded before for this version is used.
fn cheats_for(p: &Platform) -> Result<Result<(PathBuf, String, Vec<mdl_core::cheats::Cheat>), String>, String> {
    use mdl_core::cheats;
    use mdl_core::version_files as vf;
    let f = open_flow(p)?;
    let sum = f.summary();
    let settings = load_settings(p)?;
    let (version, image) = playing(p, &sum, &settings)?;
    let (Some(version), Some(image)) = (version, image) else { return Ok(Err("No Deluxe version is built yet.".into())) };
    let crc = mdl_core::iso9660::disc_crc(&image).map_err(|e| format!("The launcher could not read the game's CRC from {}: {e}", image.display()))?.hex();
    let data_root = p.paths.data_root().map_err(s)?;
    let releases = data_root.join("games").join(PROFILE.id).join("releases");
    let Some(api) = vf::release_api(PROFILE) else { return Ok(Err(cheats::NO_CHEATS.into())) };
    let fetched = vf::fetch_release_tag(api, &version).and_then(|tag| match tag {
        Some(tag) => cheats::fetch_zip(api, &tag, &releases.join(&tag)),
        None => Ok(None),
    });
    let bytes = match fetched {
        Ok(Some(b)) => b,
        Ok(None) => return Ok(Err(cheats::NO_CHEATS.into())),
        Err(e) => match cached_cheats_zip(&releases, &version) {
            Some(b) => b,
            None => return Err(e.to_string()),
        },
    };
    let list = cheats::read_zip(&bytes, &crc).map_err(s)?;
    if list.is_empty() {
        return Ok(Err(cheats::NO_CHEATS_FOR_THIS_VERSION.into()));
    }
    let managed = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?;
    Ok(Ok((managed.join("PenguinScreen2"), crc, list)))
}

/// A cheats zip downloaded before for `version` (a release folder `v<version>`
/// or `v<version>-...`), for when the release cannot be reached.
fn cached_cheats_zip(releases: &Path, version: &str) -> Option<Vec<u8>> {
    let exact = format!("v{version}");
    let prefix = format!("v{version}-");
    std::fs::read_dir(releases).ok()?.flatten().find_map(|d| {
        let n = d.file_name().to_string_lossy().into_owned();
        if n != exact && !n.starts_with(&prefix) {
            return None;
        }
        std::fs::read_dir(d.path()).ok()?.flatten().find_map(|f| {
            let name = f.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(mdl_core::cheats::ZIP_SUFFIX).then(|| std::fs::read(f.path()).ok()).flatten()
        })
    })
}

#[tauri::command]
pub async fn m09_cheats() -> Result<CheatsView, String> {
    blocking(|p| {
        Ok(match cheats_for(p)? {
            Err(note) => CheatsView { cheats: None, off_for_this_game: false, note: Some(note) },
            Ok((emu, crc, list)) => {
                let mut v = mdl_core::cheats::view(&emu, PROFILE.game_id, &crc, &list).map_err(s)?;
                let mut note = None;
                if !v.left_over.is_empty() {
                    // Cheats the launcher turned on that the release no longer
                    // has: removed now, the way a switch would, while nothing runs.
                    let on: Vec<String> = v.cheats.iter().filter(|c| c.on).map(|c| c.cheat.id.clone()).collect();
                    let swept = (|| -> Result<String, String> {
                        let _guard = crate::LaunchGuard::acquire()?;
                        let settings = load_settings(p)?;
                        let sum = open_flow(p)?.summary();
                        if let Some(runtime) = settings.runtime_exe.or(sum.emulator) {
                            mdl_core::runtime::ensure_emulator_idle(&runtime, mdl_core::game_profile::Emulator::PenguinScreen2).map_err(s)?;
                        }
                        Ok(mdl_core::cheats::apply(&emu, PROFILE.game_id, &crc, &list, &on).map_err(s)?.explain())
                    })();
                    note = Some(match swept {
                        Ok(done) => done,
                        Err(why) => format!(
                            "Still on, but no longer in the release: {}. They are removed the next time this list opens while the game is closed. ({why})",
                            v.left_over.join(", ")
                        ),
                    });
                    v = mdl_core::cheats::view(&emu, PROFILE.game_id, &crc, &list).map_err(s)?;
                }
                CheatsView { cheats: Some(v.cheats), off_for_this_game: v.off_for_this_game, note }
            }
        })
    })
    .await
}

/// Make exactly the cheats in `on` the ones that are on. Not while the game
/// runs: the launch lock is held, and the emulator must be closed.
#[tauri::command]
pub async fn m09_cheats_apply(on: Vec<String>) -> Result<String, String> {
    blocking(move |p| {
        let _guard = crate::LaunchGuard::acquire()?;
        let (emu, crc, list) = cheats_for(p)??;
        let settings = load_settings(p)?;
        let sum = open_flow(p)?.summary();
        if let Some(runtime) = settings.runtime_exe.or(sum.emulator) {
            mdl_core::runtime::ensure_emulator_idle(&runtime, mdl_core::game_profile::Emulator::PenguinScreen2).map_err(s)?;
        }
        let done = mdl_core::cheats::apply(&emu, PROFILE.game_id, &crc, &list, &on).map_err(s)?;
        Ok(done.explain())
    })
    .await
}

/// The folder the texture downloader installed the pack into (it holds
/// `SLUS-21770/`).
#[tauri::command]
pub async fn m09_texture_folder(path: String) -> Result<StateView, String> {
    blocking(move |p| {
        let folder = std::fs::canonicalize(&path).map_err(|_| format!("There is no folder at {path}."))?;
        if !folder.join(PROFILE.game_id).is_dir() {
            return Err(format!("{} has no {} folder. Choose the folder the texture downloader installed into.", folder.display(), PROFILE.game_id));
        }
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.texture_install_dir = Some(folder);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// The sentence for a texture pack that is not yet in the player's own
/// PenguinScreen2 folder: the last move's problem when there was one, else
/// that it moves at the next Play. `None` when it is in place.
fn pack_waiting_note(emulator_data: &Path) -> Option<String> {
    let (now, wanted) = mdl_core::player_ps2::pack_waiting(emulator_data, PROFILE.game_id)?;
    Some(match mdl_core::player_ps2::read_chosen(emulator_data).move_problem {
        Some(problem) => problem,
        None => format!(
            "The texture pack is in {}. It moves to your PenguinScreen2 folder {} the next time you press Play, so \
             PenguinScreen2 opened on its own finds it too.",
            now.display(),
            wanted.display()
        ),
    })
}

/// "Your PenguinScreen2 folder" in Settings: the folder the player's own
/// PenguinScreen2 keeps its data in, when it is not the usual one (a portable
/// copy, the Flatpak). `None` goes back to the usual folder. A folder without
/// `inis/PenguinScreen2.ini` is refused. The pack moves there at the next Play.
#[tauri::command]
pub async fn m09_own_ps2_folder(path: Option<String>) -> Result<String, String> {
    blocking(move |p| {
        let emulator_data = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?.join("PenguinScreen2");
        let folder = path.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(PathBuf::from);
        mdl_core::player_ps2::choose(&emulator_data, folder.as_deref(), PROFILE.game_id).map_err(s)
    })
    .await
}

/// The "Texture downloader" button: fetch the downloader's newest release
/// from its own GitHub releases (GitHub's sha256 digest checked, each version
/// kept in its own folder, the older one retired only once the new one is in
/// place), then start it as its own program.
///
/// A downloader that reads the launcher's request (its `--help` says so,
/// asked with no display) is pointed at the launcher's own PenguinScreen2
/// texture folder and the pack name the built Deluxe version's profile asks
/// for, so it installs the folder the launcher and PenguinScreen2 look for
/// (2026-12-12: installed under another name, the pack was never loaded). One
/// that does not (v2.0.6) is started plainly, and the player is told.
#[tauri::command]
pub async fn m09_texture_downloader() -> Result<String, String> {
    blocking(|p| {
        // Windows works as Linux does: fetch the
        // downloader's Windows build, check it and start it with the request.
        // Only when that fails and none is installed (no release carries the
        // Windows build yet) does it open the team's download page (Q3).
        let asset = mdl_core::texture_downloader::asset_name(PROFILE)
            .ok_or_else(|| mdl_core::texture_downloader::no_asset_sentence(PROFILE))?;
        let data = p.paths.data_root().map_err(s)?;
        let root = mdl_core::texture_downloader::root(&data);
        let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", mdl_core::build_version()));
        let ready = match mdl_core::texture_downloader::ensure_latest(&http, &root, asset) {
            Ok(ready) => ready,
            Err(e) => match mdl_core::texture_downloader::downloads_page(PROFILE) {
                Some(page) => {
                    mdl_core::platform::imp::open_url(p, page).map_err(s)?;
                    return Ok(mdl_core::texture_downloader::downloads_page_sentence(PROFILE, &e.to_string()));
                }
                None => return Err(s(e)),
            },
        };
        let takes = mdl_core::texture_downloader::takes_request(&ready.installed).map_err(s)?;
        let settings = load_settings(p)?;
        let version = playing(p, &open_flow(p)?.summary(), &settings)?.0;
        // The textures folder in use: the player's own PenguinScreen2 folder,
        // or the launcher's own while a pack installed before still sits there
        // (the next Play moves it; the downloader then finds it moved).
        let emulator_data = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?.join("PenguinScreen2");
        let textures = mdl_core::mods::penguinscreen2::textures_root_in_use(&emulator_data, PROFILE.game_id);
        // Which texture release a version takes depends on whether it is the
        // newest Deluxe version, which only the team's update chain says.
        let newest = match (takes && version.is_some(), PROFILE.update_chain_url) {
            (true, Some(url)) => mdl_core::update_chain::fetch(url)
                .map_err(|e| format!("The Deluxe update list could not be read, so the texture release for your version is not known: {e}"))?
                .latest_version,
            _ => String::new(),
        };
        if let Some(args) = mdl_core::texture_downloader::request_for(takes, &textures, version.as_deref(), &newest, &settings) {
            mdl_core::texture_downloader::start(&ready.installed, &args).map_err(s)?;
            let v = version.as_deref().unwrap_or_default();
            let base = mdl_core::mods::penguinscreen2::pack_base_for(&settings, v);
            let release = mdl_core::texture_downloader::pack_ref_for(v, &newest).unwrap_or_default();
            let set = format!(
                " It is set to install the texture pack for Deluxe {v} (the team's {release} textures) as {base} in the launcher's texture folder {}.",
                textures.display()
            );
            return Ok(match ready.note {
                Some(n) => format!("{n} The texture downloader {} is open.{set}", ready.installed.tag),
                None => format!("The texture downloader {} is open.{set}", ready.installed.tag),
            });
        }
        mdl_core::texture_downloader::start(&ready.installed, &[]).map_err(s)?;
        // A downloader that does not read the launcher's request
        // (`texture_downloader::takes_request`), or no Deluxe version built
        // yet: it opens as it always does; the player is told.
        let plain = if takes {
            " No Deluxe version is built yet, so it opened as it always does: choose the game and folder in it."
        } else {
            " This release does not take the launcher's folder and version yet, so it opened as it always \
                     does: choose the game and folder in it."
        };
        Ok(match ready.note {
            Some(n) => format!("{n} The texture downloader {} is open.{plain}", ready.installed.tag),
            None => format!("The texture downloader {} is open.{plain}", ready.installed.tag),
        })
    })
    .await
}

/// A file or folder dialog for the setup and settings pages.
#[tauri::command]
pub async fn m09_pick(kind: String) -> Result<Option<String>, String> {
    let d = rfd::AsyncFileDialog::new();
    let picked = match kind.as_str() {
        "emulator" => d.set_title(format!("Choose {}", mdl_core::runtime::PENGUINSCREEN2_TO_CHOOSE)).pick_file().await,
        "stock" => d.set_title("Choose your stock Madden NFL 09 disc image").add_filter("Disc image", &["iso"]).pick_file().await,
        "bios" | "cards" | "textures" => d.set_title("Choose a folder").pick_folder().await,
        "ps2folder" => d.set_title("Choose your PenguinScreen2 folder (it holds inis)").pick_folder().await,
        _ => return Err("Unknown choice.".into()),
    };
    Ok(picked.map(|f| f.path().display().to_string()))
}

/// Open a launcher folder in the system's file manager.
#[tauri::command]
pub async fn m09_open_folder(which: String) -> Result<(), String> {
    blocking(move |p| {
        let data = p.paths.data_root().map_err(s)?;
        let managed = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?;
        let folder = match which.as_str() {
            "data" => data,
            "cards" => first_run_ps2::managed_cards_dir(&managed),
            "versions" => mdl_core::game_import::versions_dir(&data, PROFILE),
            _ => return Err("Unknown folder.".into()),
        };
        std::fs::create_dir_all(&folder).map_err(s)?;
        crate::shell_tools::open_with_system(folder.as_os_str())
    })
    .await
}

/// Open one of the set-aside mods folders the Mods tab lists, in the system's
/// file manager. Only a folder the list holds now is opened; nothing is
/// changed.
#[tauri::command]
pub async fn m09_open_kept(path: String) -> Result<(), String> {
    blocking(move |p| {
        let settings = load_settings(p)?;
        let kept = kept_mods(p, &settings);
        let Some(k) = kept.iter().find(|k| k.path == path) else {
            return Err(format!("{path} is not one of the kept mods folders any more."));
        };
        crate::shell_tools::open_with_system(Path::new(&k.path).as_os_str())
    })
    .await
}

/// Open a Madden Deluxe page in the browser.
#[tauri::command]
pub async fn m09_open_site(url: String) -> Result<(), String> {
    if !url.starts_with(DELUXE_SITE) {
        return Err("Only Madden Deluxe pages open from here.".into());
    }
    crate::shell_tools::open_with_system(std::ffi::OsStr::new(&url))
}

/// The window's ejected-slot question is the core's, word for word: the page
/// (`ui/ejected-slot.js`) matches the core's error text to know it may ask,
/// and the command takes the answer under the name the page sends.
#[cfg(test)]
mod ejected_slot_pin_tests {
    use mdl_core::version_files::{
        EJECTED_SLOT_1_LEFT, EJECTED_SLOT_1_QUESTION, EJECTED_SLOT_2_LEFT, EJECTED_SLOT_2_QUESTION,
    };

    const PAGE: &str = include_str!("../ui/ejected-slot.js");
    const NODE_TEST: &str = include_str!("../tests-js/ejected-slot.test.cjs");
    const WINDOW: &str = include_str!("../ui/madden.js");
    const COMMANDS: &str = include_str!("madden.rs");
    const MAIN: &str = include_str!("main.rs");

    /// What follows "Slot <n>" in a sentence, the same for both slots.
    fn tail(slot1: &str, slot2: &str) -> String {
        let a = slot1.strip_prefix("Slot 1").expect("slot 1's sentence starts with its slot");
        let b = slot2.strip_prefix("Slot 2").expect("slot 2's sentence starts with its slot");
        assert_eq!(a, b, "the two slots' sentences differ only in the number");
        a.to_string()
    }

    fn js_regex_escape(text: &str) -> String {
        text.chars().fold(String::new(), |mut out, c| {
            if "\\^$.|?*+()[]{}/".contains(c) {
                out.push('\\');
            }
            out.push(c);
            out
        })
    }

    #[test]
    fn the_pages_question_pattern_is_the_cores_question() {
        let tail = tail(EJECTED_SLOT_1_QUESTION, EJECTED_SLOT_2_QUESTION);
        let pattern = format!("/^Slot ([12]){}$/", js_regex_escape(&tail));
        assert!(PAGE.contains(&pattern), "ui/ejected-slot.js does not match the core's question; expected {pattern}");
        for q in [EJECTED_SLOT_1_QUESTION, EJECTED_SLOT_2_QUESTION] {
            assert!(NODE_TEST.contains(&format!("\"{q}\"")), "the node test does not hold the core's question {q:?}");
        }
    }

    #[test]
    fn the_pages_no_sentence_is_the_cores() {
        let tail = tail(EJECTED_SLOT_1_LEFT, EJECTED_SLOT_2_LEFT);
        let built = format!("\"Slot \" + slot + \"{tail}\"");
        assert!(PAGE.contains(&built), "ui/ejected-slot.js's No sentence is not the core's; expected {built}");
    }

    #[test]
    fn the_answer_reaches_the_command_that_installs_the_card() {
        // Tauri passes the page's camelCase `useEjectedSlot` as the command's
        // `use_ejected_slot`.
        assert!(PAGE.contains("useEjectedSlot: true"), "the page's Yes no longer sends useEjectedSlot");
        assert!(COMMANDS.contains("pub async fn m09_roster_card(use_ejected_slot: Option<bool>)"));
        assert!(COMMANDS.contains("install_release_card(&emu, &managed.join(\"PenguinScreen2\"), PROFILE, &version, &dir, use_ejected_slot)"));
        assert!(MAIN.contains("madden::m09_roster_card,"), "the command is not registered with the window");
        // The page runs it through `run`, which puts the question.
        assert!(WINDOW.contains("run(\"m09_roster_card\""));
        assert!(WINDOW.contains("M09EjectedSlot.answer((x) => invoke(cmd, x)"));
    }
}

/// The window's mod switches list the mods folder the launch applies
/// (`mods::penguinscreen2::mods_root`, which `session_request` uses), in each
/// of its three cases.
#[cfg(test)]
mod mod_switch_folder_tests {
    use super::mod_switches_in;
    use mdl_core::mods::penguinscreen2 as pack;
    use mdl_core::settings::Settings;

    fn names(v: &[super::ModView]) -> Vec<String> {
        v.iter().map(|m| m.name.clone()).collect()
    }

    #[test]
    fn the_window_lists_the_mods_the_launch_reads() {
        let dir = tempfile::tempdir().unwrap();
        let emu = dir.path().join("PenguinScreen2");
        let installed = dir.path().join("downloader");
        let own = dir.path().join("my-mods");
        let cases = [
            (Settings::default(), "beside-the-pack"),
            (Settings { texture_install_dir: Some(installed.clone()), ..Settings::default() }, "beside-the-install"),
            (
                Settings { texture_install_dir: Some(installed.clone()), texture_mods_dir: Some(own.clone()), ..Settings::default() },
                "the-named-folder",
            ),
        ];
        for (settings, mod_name) in &cases {
            let root = pack::mods_root(settings, &emu, "SLUS-21770", &pack::pack_base_for(settings, "0.6.1"));
            std::fs::create_dir_all(root.join(mod_name)).unwrap();
            std::fs::create_dir_all(root.join("!BACKUP")).unwrap();
            let (mods, note) = mod_switches_in(&emu, settings, Some("0.6.1"));
            assert_eq!(names(&mods), vec![mod_name.to_string()], "{mod_name}: {note:?} (root {})", root.display());
            std::fs::remove_dir_all(&root).unwrap();
            let (mods, note) = mod_switches_in(&emu, settings, Some("0.6.1"));
            assert!(mods.is_empty() && note.is_some(), "{mod_name}: no folder, no switches, a sentence");
        }
    }
}

#[cfg(test)]
mod after_minutes_tests {
    use super::after_minutes;

    #[test]
    fn zero_one_and_two_minutes_read_as_a_person_would_say_them() {
        assert_eq!(after_minutes(0.0), "after less than a minute");
        assert_eq!(after_minutes(0.4), "after less than a minute");
        assert_eq!(after_minutes(0.99), "after less than a minute");
        assert_eq!(after_minutes(1.0), "after 1 minute");
        assert_eq!(after_minutes(1.4), "after 1 minute");
        assert_eq!(after_minutes(2.0), "after 2 minutes");
        assert_eq!(after_minutes(2.6), "after 3 minutes");
    }
}

/// The Mods tab's list of set-aside folders: only `launcher-kept_*` folders,
/// each with its own files and bytes, links never followed, a folder named
/// twice listed once.
#[cfg(test)]
mod kept_mods_tests {
    use super::{kept_mod_folders, kept_mods_in, KeptModsView};
    use std::path::Path;

    fn put(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    fn view(serial: &Path, name: &str, files: u64, bytes: u64) -> KeptModsView {
        KeptModsView { name: name.to_string(), path: serial.join(name).display().to_string(), files, bytes }
    }

    #[test]
    fn the_kept_folders_are_listed_with_their_files_and_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("textures").join("SLUS-21770");
        let a = serial.join("launcher-kept_madden09deluxe-0-6-1--v3");
        put(&a.join("MODS/Uniforms/replacements/a.png"), 5);
        put(&a.join("MODS/Uniforms/replacements/deep/b.png"), 7);
        put(&serial.join("launcher-kept_madden09deluxe-0-6-1--v3_2/replacements/user-customs/c.png"), 3);
        std::fs::create_dir_all(serial.join("launcher-kept_empty")).unwrap();
        // Not set aside by a prune: the live MODS folder, the pack, a file.
        put(&serial.join("MODS/Live/x.png"), 11);
        put(&serial.join("replacements/madden09deluxe--v4/y.png"), 13);
        put(&serial.join("launcher-kept_note.txt"), 17);
        #[cfg(unix)]
        {
            let outside = dir.path().join("outside");
            put(&outside.join("big.png"), 1000);
            std::os::unix::fs::symlink(&outside, serial.join("launcher-kept_link")).unwrap();
            std::os::unix::fs::symlink(&outside, a.join("MODS/link")).unwrap();
        }
        let listed = kept_mod_folders(&serial);
        assert_eq!(
            listed,
            vec![
                view(&serial, "launcher-kept_empty", 0, 0),
                view(&serial, "launcher-kept_madden09deluxe-0-6-1--v3", 2, 12),
                view(&serial, "launcher-kept_madden09deluxe-0-6-1--v3_2", 1, 3),
            ]
        );
        // Read only: everything is still there.
        assert!(a.join("MODS/Uniforms/replacements/deep/b.png").is_file());
        // No folder: nothing listed.
        assert!(kept_mod_folders(&dir.path().join("none")).is_empty());
        // Two folders, one of them named twice.
        let other = dir.path().join("downloader").join("SLUS-21770");
        put(&other.join("launcher-kept_madden09deluxe-0-5--v2/MODS/m/z.png"), 2);
        let both = kept_mods_in(&[serial.clone(), other.clone(), serial.join("..").join("SLUS-21770")]);
        let names: Vec<&str> = both.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "launcher-kept_empty",
                "launcher-kept_madden09deluxe-0-6-1--v3",
                "launcher-kept_madden09deluxe-0-6-1--v3_2",
                "launcher-kept_madden09deluxe-0-5--v2"
            ]
        );
    }
}

/// The page: the Mods tab holds the switches (the same ids `draw` fills),
/// Settings keeps the texture folder, the downloader and Folders, and every
/// `m09_*` command the window registers is one the page calls.
#[cfg(test)]
mod mods_tab_tests {
    const HTML: &str = include_str!("../ui/madden.html");
    const WINDOW: &str = include_str!("../ui/madden.js");
    const MAIN: &str = include_str!("main.rs");

    /// The `<section id="...">` element's text, up to its `</section>`.
    fn section<'a>(id: &str) -> &'a str {
        let start = HTML.find(&format!("<section id=\"{id}\"")).unwrap_or_else(|| panic!("madden.html has no section {id}"));
        let len = HTML[start..].find("</section>").expect("the section ends");
        &HTML[start..start + len]
    }

    #[test]
    fn the_mods_tab_holds_the_switches_shows_no_placeholders_and_settings_keeps_the_rest() {
        assert!(HTML.contains("<button data-page=\"mods\" type=\"button\">Mods</button>"), "no Mods tab in the nav");
        let mods = section("mods-page");
        for id in ["id=\"mods\"", "id=\"mods-note\"", "id=\"kept-mods\""] {
            assert!(mods.contains(id), "the Mods tab has no {id}");
        }
        // Features that do nothing yet are not shown to players.
        for later in ["Install a mod from a file", "Mod load order", "Remove kept mods", "Not connected yet"] {
            assert!(!mods.contains(later), "the Mods tab still shows the placeholder {later:?}");
        }
        let settings = section("settings");
        assert!(!settings.contains("id=\"mods\""), "the switches are still in Settings");
        for id in ["id=\"textures-folder\"", "id=\"downloader\"", "data-folder=\"cards\"", "id=\"facts\"", "id=\"deluxe-kept\""] {
            assert!(settings.contains(id), "Settings lost {id}");
        }
        assert!(WINDOW.contains("$(\"mods-page\").hidden"), "draw does not show and hide the Mods tab");
    }

    #[test]
    fn every_registered_m09_command_is_called_by_the_page() {
        let registered: Vec<&str> = MAIN
            .lines()
            .filter_map(|l| l.trim().strip_prefix("madden::m09_"))
            .map(|rest| rest.trim_end_matches(','))
            .collect();
        assert!(registered.len() >= 19, "found only {registered:?} in main.rs");
        assert!(registered.contains(&"open_kept"), "m09_open_kept is not registered with the window");
        for name in registered {
            assert!(WINDOW.contains(&format!("\"m09_{name}\"")), "madden.js never calls m09_{name}");
        }
    }
}

/// The Madden Play holds the launch guard as a game session while the game
/// runs. The session closure stands in for `Session::run`, so no emulator starts.
#[cfg(test)]
mod play_session_guard_tests {
    use super::held_as_game_session;
    use crate::{guard_test_lock, session_active, LaunchGuard};

    // What the content updates check before adopting or promoting (content_updates.rs).
    fn an_update_may_start() -> bool {
        !session_active() && LaunchGuard::acquire().is_ok()
    }

    fn released() {
        assert!(!session_active(), "the game state was released");
        assert!(an_update_may_start(), "an update may start once the game is closed");
    }

    #[test]
    fn the_game_session_is_held_while_play_runs_and_released_on_every_way_out() {
        let _serial = guard_test_lock();
        released();

        // During the session: a game session, no update, no second Play.
        let mut ran = false;
        let out: Result<u8, String> = held_as_game_session(|| {
            ran = true;
            assert!(session_active(), "Play marks the game as running");
            assert!(LaunchGuard::acquire().is_err(), "an update cannot take the guard during play");
            let mut second_ran = false;
            let second: Result<(), String> = held_as_game_session(|| { second_ran = true; Ok(()) });
            assert_eq!(second.unwrap_err(), "A game session is already active.");
            assert!(!second_ran, "a second Play never starts a session");
            Ok(7)
        });
        assert!(ran);
        assert_eq!(out, Ok(7));
        released();

        // The session returns an error (a failed start).
        let out: Result<(), String> = held_as_game_session(|| {
            assert!(session_active());
            Err("could not start".into())
        });
        assert_eq!(out.unwrap_err(), "could not start");
        released();

        // The session panics.
        let caught = std::panic::catch_unwind(|| {
            let _: Result<(), String> = held_as_game_session(|| {
                assert!(session_active());
                panic!("the session panicked");
            });
        });
        assert!(caught.is_err());
        released();
    }

    #[test]
    fn play_is_refused_while_an_update_holds_the_guard() {
        let _serial = guard_test_lock();
        {
            let _update = LaunchGuard::acquire().unwrap();
            let mut ran = false;
            let out: Result<(), String> = held_as_game_session(|| { ran = true; Ok(()) });
            assert_eq!(out.unwrap_err(), "The launcher is applying changes. Please wait for them to finish.");
            assert!(!ran, "Play never starts the game under an update");
            assert!(!session_active());
        }
        released();
    }
}

// ---------------------------------------------------------------------------
// Updates in the window: PenguinScreen2 from its releases, and a
// newer Deluxe version along the update chain. Each is a check, then a button
// the player presses: nothing is installed or switched by itself.
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Ps2KeptView {
    version: String,
    program: String,
    plays: bool,
}

#[derive(Debug, Serialize)]
pub struct Ps2View {
    newest: Option<String>,
    note: Option<String>,
    offer: bool,
    kept: Vec<Ps2KeptView>,
}

fn ps2_http() -> mdl_core::net::UreqHttp {
    mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", env!("CARGO_PKG_VERSION")))
}

fn ps2_os() -> Result<mdl_core::ps2_release::Os, String> {
    mdl_core::ps2_release::Os::this().ok_or_else(|| "PenguinScreen2 releases are for Linux and Windows.".to_string())
}

/// The launcher's own update: what this build is, what the newest release
/// is, and whether this launcher can put it in place.
#[derive(Debug, Serialize)]
pub struct LauncherView {
    current: String,
    newest: Option<String>,
    offer: bool,
    note: Option<String>,
    /// Why this launcher cannot replace itself, when it cannot.
    cannot: Option<String>,
    /// The player chose automatic updates, and this version was not applied
    /// automatically before: apply it now without asking.
    auto: bool,
}

fn launcher_os() -> Result<mdl_core::ps2_release::Os, String> {
    mdl_core::ps2_release::Os::this().ok_or_else(|| "Launcher releases are for Linux and Windows.".to_string())
}

fn launcher_http() -> mdl_core::net::UreqHttp {
    mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", mdl_core::build_version()))
}

fn launcher_cannot(os: mdl_core::ps2_release::Os) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    mdl_core::launcher_update::cannot_replace_itself(os, &exe, std::env::var("APPIMAGE").ok().as_deref())
}

/// Whether the player answered the first-run Updates question with
/// "by themselves". Unanswered is not yes.
fn chose_automatic(p: &Platform) -> Result<bool, String> {
    let saved = load_settings(p)?.automatic_updates;
    Ok(saved.or(open_flow(p)?.summary().automatic_updates) == Some(true))
}

/// Look for a newer launcher. Never fails for a network reason: an
/// unreachable GitHub is a note.
#[tauri::command]
pub async fn m09_launcher_check() -> Result<LauncherView, String> {
    blocking(|p| {
        use mdl_core::launcher_update as lu;
        let os = launcher_os()?;
        let current = mdl_core::build_version();
        let c = lu::check(&launcher_http(), &lu::source(None), os, current);
        let cannot = launcher_cannot(os);
        let newest = c.latest.as_ref().map(|r| r.version.clone());
        let record = lu::read_record(&p.paths.data_root().map_err(s)?);
        let auto = c.offer
            && cannot.is_none()
            && chose_automatic(p)?
            && newest.as_deref().is_some_and(|v| lu::auto_due(&record, v, current));
        Ok(LauncherView { current: current.to_string(), newest, offer: c.offer, note: c.note, cannot, auto })
    })
    .await
}

/// Download, check and put the newest launcher in place, then close this one.
/// Windows: the installer replaces the program and starts the new launcher.
/// Linux: the AppImage is replaced (the old one kept as `.previous`) and the
/// new one is started once this one has closed. Refused while a game runs.
#[tauri::command]
pub async fn m09_launcher_update(app: tauri::AppHandle, automatic: bool) -> Result<String, String> {
    let done = blocking(move |p| {
        use mdl_core::launcher_update as lu;
        let _guard = crate::LaunchGuard::acquire()?;
        let os = launcher_os()?;
        if let Some(why) = launcher_cannot(os) {
            return Err(why);
        }
        let current = mdl_core::build_version();
        let http = launcher_http();
        let release = lu::latest(&http, &lu::source(None), os).map_err(s)?;
        if !lu::newer(&release.version, current) {
            return Err(format!("No update to offer: the newest release is {} and this is {current}.", release.version));
        }
        let data = p.paths.data_root().map_err(s)?;
        // An automatic update is recorded before it starts, so a new version
        // that fails to start is not tried again at every launch. If this
        // attempt fails before anything is replaced (a download cut off, a
        // checksum that does not match), the record is put back as it was,
        // and the next start tries again.
        let before = automatic.then(|| lu::read_record(&data));
        if let Some(previous) = &before {
            if !lu::auto_due(previous, &release.version, current) {
                return Err(format!("Launcher {} was already tried automatically. Use Update to try again.", release.version));
            }
            let mut record = previous.clone();
            record.auto_applied = Some(release.version.clone());
            lu::write_record(&data, &record).map_err(s)?;
        }
        let put_back = |e: String| {
            if let Some(previous) = &before {
                let _ = lu::write_record(&data, previous);
            }
            e
        };
        match os {
            mdl_core::ps2_release::Os::Windows => {
                lu::update_windows(&http, &release, &data).map_err(s).map_err(put_back)?;
            }
            mdl_core::ps2_release::Os::Linux => {
                let current_file = lu::running_appimage(std::env::var("APPIMAGE").ok().as_deref())
                    .ok_or("No AppImage to replace.")?;
                let ran = lu::update_appimage(&http, &release, &current_file).map_err(s).map_err(put_back)?;
                // Started once this launcher has closed: the single-instance
                // lock would otherwise hand the new one back to this one.
                // With the desktop's environment: the old AppImage's folders,
                // which this process's environment names, are gone by then.
                let mut relaunch = std::process::Command::new("/bin/sh");
                mdl_core::child_env::apply(&mut relaunch);
                // From the new AppImage's folder: this launcher's own folder
                // is inside the AppImage it has just replaced.
                if let Some(folder) = ran.parent() {
                    relaunch.current_dir(folder);
                }
                relaunch
                    .args(["-c", "sleep 2; exec \"$0\"", &ran.display().to_string()])
                    .spawn()
                    .map_err(|e| format!("Launcher {} is in place, but it could not be started: {e}. Start it again yourself.", release.version))?;
            }
        }
        Ok(release.version)
    })
    .await?;
    app.exit(0);
    Ok(format!("Updating the launcher to {done}."))
}

/// What PenguinScreen2 releases offer, and the versions kept.
#[tauri::command]
pub async fn m09_ps2_check() -> Result<Ps2View, String> {
    blocking(|p| {
        use mdl_core::ps2_release as pr;
        let root = pr::root(&p.paths.data_root().map_err(s)?);
        let in_use = load_settings(p)?.runtime_exe;
        let c = pr::check(&ps2_http(), &pr::source(None), &root, in_use.as_deref(), ps2_os()?);
        Ok(Ps2View {
            newest: c.latest.as_ref().map(|r| r.version.clone()),
            note: c.note.clone(),
            offer: c.offer,
            kept: c
                .kept
                .iter()
                .map(|k| Ps2KeptView {
                    version: k.version.clone(),
                    program: k.program.display().to_string(),
                    plays: c.in_use.as_deref() == Some(k.version.as_str()),
                })
                .collect(),
        })
    })
    .await
}

/// Download, check and keep the newest PenguinScreen2 beside the others. The
/// version that plays is not changed.
#[tauri::command]
pub async fn m09_ps2_install() -> Result<String, String> {
    blocking(|p| {
        use mdl_core::ps2_release as pr;
        let root = pr::root(&p.paths.data_root().map_err(s)?);
        let http = ps2_http();
        let release = pr::latest(&http, &pr::source(None), ps2_os()?).map_err(s)?;
        let k = pr::install(&http, &root, &release).map_err(s)?;
        Ok(format!("PenguinScreen2 {} is kept and checked. Choose it below to play with it; the version you have stays.", k.version))
    })
    .await
}

/// Make a kept PenguinScreen2 the one that plays (checked again first).
#[tauri::command]
pub async fn m09_ps2_use(version: String) -> Result<StateView, String> {
    blocking(move |p| {
        use mdl_core::ps2_release as pr;
        let root = pr::root(&p.paths.data_root().map_err(s)?);
        let k = pr::select(&root, &version).map_err(s)?;
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.runtime_exe = Some(k.program);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// Play kept Deluxe version `version` from now on. Only the
/// disc in Settings changes; every kept version stays as it is.
#[tauri::command]
pub async fn m09_use_deluxe(version: String) -> Result<StateView, String> {
    blocking(move |p| {
        let data = p.paths.data_root().map_err(s)?;
        let disc = mdl_core::kept_versions::choose_version(&data, PROFILE, &version).map_err(s)?;
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.game_path = Some(disc);
        settings.save(&file).map_err(s)?;
        state(p)
    })
    .await
}

/// Build the newest Deluxe version along the update chain, from the kept
/// version with the fewest steps (else the stock disc), into a new file, and
/// play it from now on. The version played before is kept.
#[tauri::command]
pub async fn m09_deluxe_update() -> Result<String, String> {
    blocking(|p| {
        let url = PROFILE.update_chain_url.ok_or("Madden 09 has no update chain.")?;
        let chain = mdl_core::update_chain::fetch(url).map_err(|e| format!("The Deluxe update list could not be read: {e}"))?;
        let data = p.paths.data_root().map_err(s)?;
        let stock = open_flow(p)?.summary().stock_disc.clone();
        let supply = mdl_core::game_import::PatchSupply { dir: None, download: true, xdelta: None };
        let done = mdl_core::game_import::update_to(PROFILE, &chain, &data, stock.as_deref(), None, &supply, tracing_line)
            .map_err(|e| format!("{e} Every version you keep is as it was."))?;
        if let Err(e) = mdl_core::game_profile::finish_import(&data, PROFILE, &chain, &done).map_err(s)? {
            return Err(e.to_string());
        }
        let file = settings_file(p)?;
        let mut settings = load_settings(p)?;
        settings.game_path = Some(done.path.clone());
        settings.save(&file).map_err(s)?;
        Ok(if done.reused {
            format!("Deluxe {} is the newest and you have it.", done.version)
        } else {
            format!("Deluxe {} is built into its own file and plays from now on. The version you had is kept.", done.version)
        })
    })
    .await
}
