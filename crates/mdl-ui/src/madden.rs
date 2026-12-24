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
    /// Turned on, but the installed pack's mods folder has no mod of this
    /// name, so Play skips it. Listed so the player can see it and turn it
    /// off; it cannot be turned on.
    missing: bool,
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
    /// The player's own PenguinScreen2 folder the launcher uses (chosen in
    /// Settings, else the usual one), and whether it was chosen.
    own_ps2_folder: Option<String>,
    own_ps2_chosen: bool,
    /// The textures folder the texture pack goes in (the downloader installs
    /// there, Play loads from there), where that comes from in words, whether
    /// the player chose it, and a sentence when PenguinScreen2 opened on its
    /// own does not look there.
    pack_folder: Option<String>,
    pack_folder_from: String,
    pack_folder_chosen: bool,
    pack_folder_note: Option<String>,
    /// Said when the folder in use also holds a texture pack in the layout
    /// PCSX2 uses, which PenguinScreen2 does not load ([`old_downloader_note`]).
    pack_layout_note: Option<String>,
    /// Set while the texture pack is not yet in the player's own PenguinScreen2
    /// folder: why it has not moved (the last attempt's sentence), or that it
    /// moves at the next Play.
    pack_waiting_note: Option<String>,
    /// The next Play moves the pack first (it may take a minute across drives).
    pack_move_pending: bool,
    /// The graphics set Play writes (`performance` or `steam-deck`), whether
    /// the player chose it, what it does, and the settings that stay the
    /// player's because they set them in PenguinScreen2 itself.
    graphics: String,
    graphics_chosen: bool,
    graphics_about: String,
    graphics_kept: Option<String>,
    mods: Vec<ModView>,
    mods_note: Option<String>,
    /// The folders version prunes set aside, read only.
    kept_mods: Vec<KeptModsView>,
    /// Every kept Deluxe version, the one that plays marked.
    deluxe_kept: Vec<DeluxeKeptView>,
    downloader: Option<String>,
    cards_folder: String,
    /// When the playing version has no texture
    /// pack and one other Deluxe version has, that pack's name, and a sentence
    /// offering to move it here ([`texture_carry`]).
    texture_carry_from: Option<String>,
    texture_carry_note: Option<String>,
    /// Texture updates run by themselves (the player did not choose "Ask me first").
    texture_updates_automatic: bool,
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
    let layout_note = old_downloader_note(&managed_serial_dirs(p));
    let mods_note = match (layout_note.clone(), mods_note) {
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
    let pack_folder = pack_folder_view(&managed.join("PenguinScreen2"));
    let carry = texture_carry(p, &settings, version.as_deref(), &data);
    let (graphics, graphics_chosen) = mdl_core::graphics::chosen(settings.graphics.as_deref());
    let graphics_kept = graphics_kept_note(&managed.join("PenguinScreen2"), graphics);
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
        own_ps2_folder: mdl_core::player_ps2::own_data_root(&managed.join("PenguinScreen2")).map(|p| p.display().to_string()),
        own_ps2_chosen: mdl_core::player_ps2::read_chosen(&managed.join("PenguinScreen2")).folder.is_some(),
        pack_folder: Some(pack_folder.folder.display().to_string()),
        pack_folder_from: pack_folder.from.to_string(),
        pack_folder_chosen: pack_folder.chosen,
        pack_folder_note: pack_folder.note,
        pack_layout_note: layout_note,
        pack_waiting_note: pack_waiting_note(&managed.join("PenguinScreen2")),
        pack_move_pending: mdl_core::player_ps2::pack_waiting(&managed.join("PenguinScreen2"), PROFILE.game_id).is_some(),
        graphics: graphics.id().to_string(),
        graphics_chosen,
        graphics_about: graphics.describe().to_string(),
        graphics_kept,
        mods,
        mods_note,
        kept_mods: kept_mods(p),
        deluxe_kept,
        downloader: mdl_core::texture_downloader::installed(&mdl_core::texture_downloader::root(&data)).map(|i| i.tag),
        cards_folder: first_run_ps2::managed_cards_dir(&managed).display().to_string(),
        texture_carry_from: carry.0,
        texture_carry_note: carry.1,
        texture_updates_automatic: mdl_core::settings::automatic_texture_updates(&settings),
    })
}

/// The sentence naming the graphics settings that stay the player's: what
/// the next Play would leave in the launcher's copy of PenguinScreen2's
/// settings file, by the record beside it.
fn graphics_kept_note(emulator_data: &Path, preset: mdl_core::graphics::Preset) -> Option<String> {
    let inis = emulator_data.join("inis");
    let text = std::fs::read_to_string(inis.join("PenguinScreen2.ini")).ok()?;
    let doc = mdl_core::ini::IniDocument::parse(&text);
    let record = mdl_core::graphics::Record::load(&inis.join(mdl_core::graphics::RECORD_FILE));
    mdl_core::graphics::kept_sentence(&mdl_core::graphics::plan(&doc, &record, preset).players)
}

/// "Graphics" in Settings: the set the next Play writes, Performance or
/// Steam Deck. Kept in the launcher's settings file; a setting the player set
/// in PenguinScreen2 itself stays theirs.
#[tauri::command]
pub async fn m09_graphics(preset: String) -> Result<String, String> {
    blocking(move |p| {
        let chosen = mdl_core::graphics::Preset::from_id(&preset).ok_or_else(|| "That is not a graphics choice.".to_string())?;
        let path = settings_file(p)?;
        let mut settings = mdl_core::settings::Settings::load(&path).map_err(s)?;
        settings.graphics = Some(chosen.id().to_string());
        settings.save(&path).map_err(s)?;
        Ok(format!("{} is chosen. It takes effect the next time you press Play.", chosen.label()))
    })
    .await
}

fn settings_file(p: &Platform) -> Result<PathBuf, String> {
    mdl_core::settings::settings_path(p).map_err(s)
}

fn load_settings(p: &Platform) -> Result<mdl_core::settings::Settings, String> {
    mdl_core::settings::Settings::load(&settings_file(p)?).map_err(s)
}

/// The JSGME texture mods the installed pack carries, each with its switch.
/// The JSGME mods the player can switch, read where the launch reads them
/// (`mods::penguinscreen2::mods_root`: the one the downloader keeps beside
/// this version's pack in the folder in use, unless the command line named
/// a mods folder outright). A mod that is turned on but is not in that folder
/// is listed too, marked missing: Play skips it, and only its row lets the
/// player turn it off.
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
    // No mods folder (the pack is not installed, or not yet): nothing is listed,
    // and nothing turned on is called missing, since it comes back with the pack.
    if !root.is_dir() {
        return (
            Vec::new(),
            Some(format!("No texture mods folder yet ({}). Install the texture pack with the texture downloader.", root.display())),
        );
    }
    let (names, note) = match mdl_core::jsgme::deluxe_mod_names(&root) {
        Ok(names) if names.is_empty() => (Vec::new(), Some(format!("The mods folder {} has no mods.", root.display()))),
        Ok(names) => (names, None),
        Err(e) => return (Vec::new(), Some(e.to_string())),
    };
    let mut mods: Vec<ModView> =
        names.iter().map(|n| ModView { on: settings.texture_mods.contains(n), name: n.clone(), missing: false }).collect();
    let mut missing: Vec<String> = Vec::new();
    for name in &settings.texture_mods {
        if !names.contains(name) && !missing.contains(name) {
            missing.push(name.clone());
            mods.push(ModView { name: name.clone(), on: true, missing: true });
        }
    }
    if missing.is_empty() {
        return (mods, note);
    }
    let said = format!(
        "Turned on, but not in the installed pack's mods folder ({}), so Play does not apply them: {}. Turn them off \
         here, or put each mod's folder there.",
        root.display(),
        missing.join(", ")
    );
    (mods, Some(match note {
        Some(n) => format!("{n} {said}"),
        None => said,
    }))
}

/// Turn a texture mod on or off in the settings. `listed` is what the Mods
/// page shows ([`mod_switches`]): a mod of the installed pack goes either
/// way; one that is turned on but missing from the pack can only be turned
/// off; any other name is refused.
fn set_mod_in(settings: &mut mdl_core::settings::Settings, listed: &[ModView], name: &str, on: bool) -> Result<(), String> {
    let Some(row) = listed.iter().find(|m| m.name == name) else {
        return Err(format!("There is no texture mod called {name:?} in the installed pack."));
    };
    if on && row.missing {
        return Err(format!("The texture mod {name:?} is not in the installed pack's mods folder, so it cannot be turned on."));
    }
    settings.texture_mods.retain(|m| m != name);
    if on {
        settings.texture_mods.push(name.to_string());
    }
    Ok(())
}

/// The launcher's own copy of the emulator's `textures/<serial>/` folder, and
/// the one in use when that is another (the player's own PenguinScreen2
/// folder or the textures folder they chose, where the pack lives once
/// moved). These are the only folders the launcher reads a pack, its mods,
/// the folders a prune set aside and another layout's copy from.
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

/// The folder the texture downloader keeps a player's own textures in; its
/// sync never touches it, and neither does any sentence here.
const USER_CUSTOMS: &str = "user-customs";

/// A texture pack in the layout the texture downloader installs for PCSX2
/// (and installed for every emulator before v2.0.7), found in `serial_dir`
/// (`textures/<serial>/`): `09JSGME.exe` directly there and the pack's files
/// loose in `replacements/`, not in a `<base>--v<version>` folder.
/// PenguinScreen2 loads only such a folder, so it never loads these; PCSX2
/// does, so in a textures folder shared with PCSX2 they are PCSX2's pack.
/// Only reads.
struct OldLayout {
    /// The loose entries in `replacements/`, by name, sorted; never a pack
    /// folder, a hidden or set-aside name, or `user-customs`.
    loose: Vec<String>,
    /// Whether `replacements/user-customs` is there.
    user_customs: bool,
    /// The pack folders in `replacements/` (a later downloader's), sorted.
    packs: Vec<String>,
    /// The entries directly in `serial_dir` that a pack's side folder
    /// (`<serial>/<base>/`) also holds under the same name: the other
    /// layout's copies of what the PenguinScreen2 install put there. Sorted.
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
            // A named pack of the player's own is neither the launcher's pack
            // nor part of the PCSX2-layout copy: it is not named at all.
            if pack::is_launchers_pack_folder(serial_dir, &name) {
                out.packs.push(name);
            }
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

/// The sentence, on the Mods page and under the folder line in Settings, for
/// a pack in the PCSX2 layout ([`OldLayout`]) in a folder the launcher uses.
/// The launcher moves and deletes nothing. Before PenguinScreen2's pack is
/// there it says to install it, beside the other one; after, it names the
/// PCSX2-layout copy, says to keep it when the folder is also PCSX2's, and
/// that it may be deleted only when it is not.
fn old_downloader_note(serial_dirs: &[PathBuf]) -> Option<String> {
    let (dir, old) = serial_dirs.iter().find_map(|d| old_downloader_layout(d).map(|o| (d, o)))?;
    let keep = if old.user_customs {
        " Keep replacements/user-customs: it holds your own textures."
    } else {
        ""
    };
    if old.packs.is_empty() {
        return Some(format!(
            "The texture pack in {} is in the layout the texture downloader installs for PCSX2 (and installed for \
             every emulator before v2.0.7). PenguinScreen2 does not load that layout, so the game shows its own \
             textures. Press Texture downloader to install the pack PenguinScreen2 loads: it goes beside this one, \
             about 4 GB more.{keep}",
            dir.display()
        ));
    }
    let beside = if old.copies.is_empty() { String::new() } else { format!("; and in {}: {}", dir.display(), old.copies.join(", ")) };
    Some(format!(
        "The texture pack {} is installed and is the one PenguinScreen2 loads. The same folder, {}, also holds a copy \
         in the layout PCSX2 uses, which PenguinScreen2 does not load. If you also use this folder with PCSX2, keep \
         it: it is PCSX2's texture pack. If you do not, you can delete it to free space, unless you put files of your \
         own in these folders: in replacements: {}{beside}.{keep}",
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

        // The layout installed for PCSX2 (and by v2.0.6 for everything): loose files in replacements/.
        fs::write(serial.join("replacements/abc123.dds"), b"x").unwrap();
        // (A named pack folder is already there, so the sentence names the other copy.)
        let note = old_downloader_note(&dirs).expect("the PCSX2 layout gets the sentence");
        assert!(note.contains(&serial.display().to_string()) && note.contains("in replacements: abc123.dds"), "{note}");
        assert!(serial.join("replacements/abc123.dds").is_file() && serial.join("09JSGME.exe").is_file(), "nothing moved");
    }

    /// Loose files with no `09JSGME.exe` in `textures/<serial>/` are not a
    /// pack in the PCSX2 layout: no sentence.
    #[test]
    fn loose_files_without_the_old_mark_get_no_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("SLUS-21770");
        fs::create_dir_all(serial.join("replacements/teams")).unwrap();
        fs::write(serial.join("replacements/abc123.dds"), b"x").unwrap();
        assert_eq!(old_downloader_note(&[serial]), None);
    }

    /// Before a later downloader's pack: install again. After (the old copy
    /// still beside the new pack, as a newer downloader installing over an older
    /// one leaves it): name the old copy, never the pack, user-customs, the
    /// emulator's or the player's own folders.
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

    /// A named pack of the player's own beside a PCSX2-layout copy is not the
    /// launcher's pack: before the launcher's pack is installed the sentence
    /// says to install it, and it never names the player's pack (not "The
    /// texture pack my-own-pack--v1 is installed and is the one PenguinScreen2
    /// loads").
    #[test]
    fn a_named_pack_of_the_players_own_is_not_the_launchers() {
        let dir = tempfile::tempdir().unwrap();
        let serial = dir.path().join("SLUS-21770");
        let dirs = vec![serial.clone()];
        fs::create_dir_all(serial.join("replacements/my-own-pack--v1")).unwrap();
        fs::write(serial.join("09JSGME.exe"), b"x").unwrap();
        fs::write(serial.join("replacements/loose-0001.png"), b"x").unwrap();
        let before = old_downloader_note(&dirs).unwrap();
        assert!(before.contains("Press Texture downloader"), "{before}");
        assert!(!before.contains("my-own-pack"), "{before}");

        // A pack the downloader recorded installing counts, whatever its name.
        fs::create_dir_all(serial.join("replacements/their-build--v2")).unwrap();
        fs::create_dir_all(serial.join("their-build")).unwrap();
        fs::write(serial.join("their-build/.pack-install.json"), b"{}").unwrap();
        let recorded = old_downloader_note(&dirs).unwrap();
        assert!(recorded.contains("The texture pack their-build--v2 is installed"), "{recorded}");
        assert!(!recorded.contains("my-own-pack"), "{recorded}");
    }
}

/// The name a version prune gives the folder it sets a removed pack's player
/// files aside in: `textures/<serial>/launcher-kept_<pack folder>[_<n>]/`
/// (`mdl_core::kept_versions`).
pub const KEPT_PREFIX: &str = "launcher-kept_";

/// The set-aside folders for this game: in the launcher's own PenguinScreen2
/// textures folder and in the folder in use (a prune puts them beside the
/// pack it removes).
fn kept_mods(p: &Platform) -> Vec<KeptModsView> {
    kept_mods_in(&managed_serial_dirs(p))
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
    if let Some(why) = texture_job_blocks_play(p) {
        return Err(why);
    }
    if let Some(why) = texture_below_minimum(p) {
        return Err(why);
    }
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
        set_mod_in(&mut settings, &mods, &name, on)?;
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

/// The sentence for a texture pack that is not yet in the player's own
/// PenguinScreen2 folder: the last move's problem when there was one, else
/// that it moves at the next Play. `None` when it is in place.
fn pack_waiting_note(emulator_data: &Path) -> Option<String> {
    let (now, wanted) = mdl_core::player_ps2::pack_waiting(emulator_data, PROFILE.game_id)?;
    let elsewhere = chosen_elsewhere(emulator_data);
    Some(match mdl_core::player_ps2::read_chosen(emulator_data).move_problem {
        Some(problem) => problem,
        None if elsewhere => format!(
            "The texture pack is in {}. It moves to the textures folder you chose, {}, the next time you press Play.",
            now.display(),
            wanted.display()
        ),
        None => format!(
            "The texture pack is in {}. It moves to your PenguinScreen2 folder {} the next time you press Play, so \
             PenguinScreen2 opened on its own finds it too.",
            now.display(),
            wanted.display()
        ),
    })
}

/// Whether the player chose a textures folder for the pack that is not their
/// PenguinScreen2's own (PenguinScreen2 opened on its own does not look there).
fn chosen_elsewhere(emulator_data: &Path) -> bool {
    let Some(chosen) = mdl_core::player_ps2::read_chosen(emulator_data).textures else {
        return false;
    };
    !mdl_core::player_ps2::penguinscreen2_textures_root(emulator_data).is_some_and(|t| mdl_core::player_ps2::same_folder(&t, &chosen))
}

/// The texture pack's folder as Settings shows it, beside the Texture
/// downloader button.
struct PackFolderView {
    /// The textures folder in use: the downloader installs there and Play
    /// loads from there ([`mdl_core::mods::penguinscreen2::textures_root_in_use`]).
    folder: PathBuf,
    /// Where that folder comes from, in words.
    from: &'static str,
    /// Whether the player chose it ([`mdl_core::player_ps2::choose_textures`]).
    chosen: bool,
    /// Said when PenguinScreen2 opened on its own loads its textures from
    /// another folder.
    note: Option<String>,
}

fn pack_folder_view(emulator_data: &Path) -> PackFolderView {
    use mdl_core::player_ps2 as own;
    pack_folder_view_of(
        mdl_core::mods::penguinscreen2::textures_root_in_use(emulator_data, PROFILE.game_id),
        own::penguinscreen2_textures_root(emulator_data),
        own::read_chosen(emulator_data).textures,
        &emulator_data.join("textures"),
    )
}

/// [`pack_folder_view`] from its parts: the folder in use, the player's
/// PenguinScreen2's own textures folder, the folder they chose (if any) and
/// the launcher's own textures folder.
fn pack_folder_view_of(folder: PathBuf, theirs: Option<PathBuf>, chosen: Option<PathBuf>, launchers: &Path) -> PackFolderView {
    use mdl_core::player_ps2 as own;
    let is_theirs = theirs.as_deref().is_some_and(|t| own::same_folder(t, &folder));
    let from = if is_theirs {
        "your PenguinScreen2's own textures folder"
    } else if own::same_folder(&folder, launchers) {
        "the launcher's own folder"
    } else if chosen.as_deref().is_some_and(|c| own::same_folder(c, &folder)) {
        "chosen by you"
    } else {
        "the pack is still here until the next Play"
    };
    // The reminder names the folder chosen: while a pack waits to move, the
    // folder in use (shown beside it) is still the earlier one.
    let elsewhere = chosen.as_ref().filter(|c| !theirs.as_deref().is_some_and(|t| own::same_folder(t, c)));
    let note = match (elsewhere, &theirs) {
        (Some(c), Some(t)) => Some(format!(
            "You chose {} for the texture pack, not your PenguinScreen2's own textures folder ({}). PenguinScreen2 opened \
             on its own loads textures from its own folder, so it does not show the Deluxe textures; Play in the launcher \
             does.",
            c.display(),
            t.display()
        )),
        _ => None,
    };
    PackFolderView { folder, from, chosen: chosen.is_some(), note }
}

/// "Change folder" beside the Texture downloader button in Settings: the
/// textures folder the texture pack goes in, in place of the player's
/// PenguinScreen2's own (`None`: back to that one). The downloader then
/// installs there and Play loads from there; a pack already installed moves
/// at the next Play. The player's own PenguinScreen2 settings are not written.
#[tauri::command]
pub async fn m09_pack_folder(path: Option<String>) -> Result<String, String> {
    blocking(move |p| {
        let emulator_data = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?.join("PenguinScreen2");
        let folder = path.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(PathBuf::from);
        // The short sentence: the page shows the standing reminder beside the folder.
        mdl_core::player_ps2::choose_textures_with(&emulator_data, folder.as_deref(), PROFILE.game_id).map(|c| c.short()).map_err(s)
    })
    .await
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

/// The serial's texture folder in use (`<textures>/<serial>`): the player's own
/// PenguinScreen2 folder, or the launcher's own while a pack still waits there.
fn textures_serial_dir(p: &Platform) -> Result<PathBuf, String> {
    let emulator_data = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?.join("PenguinScreen2");
    Ok(mdl_core::mods::penguinscreen2::textures_root_in_use(&emulator_data, PROFILE.game_id).join(PROFILE.game_id))
}

/// When the playing version has no texture pack
/// and exactly one other Deluxe version has one, that pack's name and the
/// sentence offering to move it here. Reads folders only.
fn texture_carry(
    p: &Platform,
    settings: &mdl_core::settings::Settings,
    version: Option<&str>,
    data: &Path,
) -> (Option<String>, Option<String>) {
    use mdl_core::mods::penguinscreen2 as pack;
    let Some(v) = version else { return (None, None) };
    let Ok(serial) = textures_serial_dir(p) else { return (None, None) };
    let base = pack::pack_base_for(settings, v);
    let Some(from) = mdl_core::texture_releases::carry_source(&serial, &base) else { return (None, None) };
    // Name the other pack by its Deluxe version when a kept version uses it; only
    // then is there a version left without textures to mention.
    let from_version = mdl_core::kept_versions::kept_discs(data, PROFILE)
        .unwrap_or_default()
        .into_iter()
        .map(|(kv, _)| kv)
        .find(|kv| pack::pack_base_for(settings, kv) == from);
    let (whose, left) = match &from_version {
        Some(kv) => (format!("for Deluxe {kv}"), format!(" Deluxe {kv} then plays without textures until you move them back.")),
        None => (format!("in the pack {from}"), String::new()),
    };
    let note = format!(
        "Deluxe {v} has no texture pack yet. The textures you have are {whose}. Move textures here gives them to Deluxe {v} and opens the texture downloader to update them; it downloads only the files that changed.{left} You can also play Deluxe {v} without textures."
    );
    (Some(from), Some(note))
}

/// What the texture check found for the playing version's pack, for the Play
/// page and Settings. Every field is empty when there is nothing to say.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TextureCheckView {
    /// The team's `main` moved on and changed texture files.
    update: Option<String>,
    /// The installed textures are older than the version's minimum (D2); Play
    /// refuses until they are updated.
    below_minimum: Option<String>,
    /// Why part of the check could not be made; said quietly, never a refusal.
    note: Option<String>,
}

/// The last texture check: when, for which version, pack and installed commit,
/// and what it found. A Sync changes the commit, so it is checked again then.
struct TextureCheck {
    at: std::time::Instant,
    key: String,
    view: TextureCheckView,
}
static TEXTURE_CHECK: std::sync::Mutex<Option<TextureCheck>> = std::sync::Mutex::new(None);
/// GitHub allows 60 requests an hour without a token; a check takes one to three.
const TEXTURE_CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// The playing version, its pack's install record (commit and release) and the
/// key a texture check is kept under. `None` when no version or no installed pack.
fn texture_check_subject(p: &Platform) -> Result<Option<(String, String, String, String)>, String> {
    let settings = load_settings(p)?;
    let Some(v) = playing(p, &open_flow(p)?.summary(), &settings)?.0 else { return Ok(None) };
    let base = mdl_core::mods::penguinscreen2::pack_base_for(&settings, &v);
    let side = textures_serial_dir(p)?.join(&base);
    let Some((commit, release)) = mdl_core::kept_versions::installed_release(&side) else { return Ok(None) };
    let key = format!("{v}|{base}|{commit}|{release}");
    Ok(Some((v, commit, release, key)))
}

/// Check the playing version's textures against the team's minimum and the
/// newest textures on `main`, at most every 30 minutes for the same pack and
/// commit. Called by the page after it is drawn; never blocks anything.
#[tauri::command]
pub async fn m09_texture_check() -> Result<TextureCheckView, String> {
    blocking(|p| {
        let Some((v, commit, release, key)) = texture_check_subject(p)? else { return Ok(TextureCheckView::default()) };
        if let Some(c) = TEXTURE_CHECK.lock().map_err(s)?.as_ref() {
            if c.key == key && c.at.elapsed() < TEXTURE_CHECK_EVERY {
                return Ok(c.view.clone());
            }
        }
        let view = texture_check_now(&v, &commit, &release);
        *TEXTURE_CHECK.lock().map_err(s)? = Some(TextureCheck { at: std::time::Instant::now(), key, view: view.clone() });
        Ok(view)
    })
    .await
}

fn texture_check_now(v: &str, commit: &str, release: &str) -> TextureCheckView {
    use mdl_core::texture_releases as tr;
    let mut view = TextureCheckView::default();
    let mut notes: Vec<String> = Vec::new();
    let Some(url) = PROFILE.update_chain_url else { return view };
    let chain = match mdl_core::update_chain::fetch(url) {
        Ok(c) => c,
        Err(e) => {
            view.note = Some(format!("The Deluxe update list could not be read, so the textures were not checked: {e}"));
            return view;
        }
    };
    let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", mdl_core::build_version()));
    if let Some(cv) = chain.versions.iter().find(|c| c.version.trim() == v.trim()) {
        match cv.min_textures_commit() {
            Ok(Some(min)) => match tr::standing(&http, &min, commit) {
                Ok(tr::Standing::Below) => {
                    view.below_minimum = Some(format!(
                        "Deluxe {v} needs newer textures than the ones installed. Press Update textures before you play; the texture downloader downloads only the files that changed."
                    ))
                }
                Ok(tr::Standing::NewEnough) => {}
                Err(e) => notes.push(format!("Whether the textures are new enough for Deluxe {v} could not be checked: {e}")),
            },
            Ok(None) => {}
            Err(bad) => notes.push(format!("The Deluxe update list names a texture minimum the launcher cannot read ({bad})")),
        }
    }
    if release == tr::PLAYERS_BRANCH && chain.latest_version.trim() == v.trim() {
        match tr::check_update(&http, commit, tr::PLAYERS_BRANCH) {
            Ok(found) => view.update = tr::update_sentence(&found),
            Err(e) => notes.push(format!("Whether a texture update is available could not be checked: {e}")),
        }
    }
    if !notes.is_empty() {
        view.note = Some(notes.join(" "));
    }
    view
}

/// Design D2: Play refuses while the last texture check for exactly the
/// installed commit found it below the version's minimum. Reads what the page's
/// check kept; Play itself asks no one, so it works offline.
fn texture_below_minimum(p: &Platform) -> Option<String> {
    let (_, _, _, key) = texture_check_subject(p).ok()??;
    let kept = TEXTURE_CHECK.lock().ok()?;
    let c = kept.as_ref()?;
    (c.key == key).then(|| c.view.below_minimum.clone()).flatten()
}

/// Design D1/D5: move the one other Deluxe version's texture pack to the
/// playing version and open the texture downloader on Sync, set to this
/// version's release. Refused with nothing moved when the downloader's Sync
/// would ask for a GitHub token, when PenguinScreen2 is open, or when the move
/// itself is refused.
#[tauri::command]
pub async fn m09_texture_carry() -> Result<String, String> {
    blocking(|p| {
        use mdl_core::mods::penguinscreen2 as pack;
        use mdl_core::texture_downloader as td;
        let guard = crate::LaunchGuard::acquire()?;
        let settings = load_settings(p)?;
        let sum = open_flow(p)?.summary();
        let v = playing(p, &sum, &settings)?.0.ok_or("Build a Deluxe version first.")?;
        let base = pack::pack_base_for(&settings, &v);
        let serial = textures_serial_dir(p)?;
        let from = mdl_core::texture_releases::carry_source(&serial, &base)
            .ok_or_else(|| format!("There is no other version's texture pack to move to Deluxe {v}; nothing was moved."))?;
        // A downloader that runs in the background: move, then update in the background.
        let data = p.paths.data_root().map_err(s)?;
        if let Some(installed) = background_downloader(&data) {
            if let Some(runtime) = settings.runtime_exe.clone().or(sum.emulator.clone()) {
                mdl_core::runtime::ensure_emulator_idle(&runtime, mdl_core::game_profile::Emulator::PenguinScreen2).map_err(s)?;
            }
            mdl_core::texture_releases::carry_pack(&serial, &from, &base).map_err(s)?;
            let textures = serial.parent().map(Path::to_path_buf).ok_or("The texture folder is not known.")?;
            start_texture_job(guard, &data, &installed, mdl_core::texture_jobs::Kind::Sync, &v, &settings, &textures)
                .map_err(|e| format!("The textures were moved to Deluxe {v}, but their update did not start ({e})."))?;
            return Ok(format!("The textures were moved to Deluxe {v} and are being updated in the background."));
        }
        let _guard = guard;
        // The downloader first: only one whose Sync needs no GitHub token is sent to Sync.
        let asset = td::asset_name(PROFILE).ok_or_else(|| td::no_asset_sentence(PROFILE))?;
        let root = td::root(&p.paths.data_root().map_err(s)?);
        let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", mdl_core::build_version()));
        let ready = td::ensure_latest(&http, &root, asset).map_err(|e| format!("The texture downloader could not be made ready, so nothing was moved: {e}"))?;
        if !td::abilities(&ready.installed).map_err(s)?.syncs_without_token {
            return Err(format!(
                "The texture downloader {} asks for a GitHub token to update textures, so the launcher moved nothing. A newer release of the texture downloader will not; until then you can play Deluxe {v} without textures.",
                ready.installed.tag
            ));
        }
        let chain = match PROFILE.update_chain_url {
            Some(url) => Some(mdl_core::update_chain::fetch(url).map_err(|e| {
                format!("The Deluxe update list could not be read, so the texture release for Deluxe {v} is not known; nothing was moved: {e}")
            })?),
            None => None,
        };
        let newest = chain.as_ref().map(|c| c.latest_version.clone()).unwrap_or_default();
        let pinned = chain.as_ref().and_then(|c| c.min_textures_for(&v));
        let textures = serial.parent().map(Path::to_path_buf).ok_or("The texture folder is not known.")?;
        let args = td::request_for(true, &textures, Some(&v), &newest, pinned.as_deref(), &settings)
            .ok_or_else(|| format!("Deluxe {v} has no texture release to name, so nothing was moved."))?;
        if let Some(runtime) = settings.runtime_exe.clone().or(sum.emulator.clone()) {
            mdl_core::runtime::ensure_emulator_idle(&runtime, mdl_core::game_profile::Emulator::PenguinScreen2).map_err(s)?;
        }
        mdl_core::texture_releases::carry_pack(&serial, &from, &base).map_err(s)?;
        td::start(&ready.installed, &args).map_err(|e| {
            format!("The textures were moved to Deluxe {v}, but the texture downloader did not start ({e}). Press Update textures to update them.")
        })?;
        let release = td::release_words(&td::pack_ref_for(&v, &newest, pinned.as_deref()).unwrap_or_default());
        Ok(format!(
            "The textures were moved to Deluxe {v}. The texture downloader is open on Sync, set to the team's {release}: press Run Sync, and it downloads only the files that changed."
        ))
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
        let abilities = mdl_core::texture_downloader::abilities(&ready.installed).map_err(s)?;
        let takes = abilities.takes_request;
        let settings = load_settings(p)?;
        let version = playing(p, &open_flow(p)?.summary(), &settings)?.0;
        // The textures folder in use: the player's own PenguinScreen2 folder,
        // or the launcher's own while a pack installed before still sits there
        // (the next Play moves it; the downloader then finds it moved).
        let emulator_data = mdl_core::session::managed_penguinscreen2_dir(p).map_err(s)?.join("PenguinScreen2");
        let textures = mdl_core::mods::penguinscreen2::textures_root_in_use(&emulator_data, PROFILE.game_id);
        // Which texture release a version takes depends on whether it is the
        // newest Deluxe version, which only the team's update chain says.
        let chain = match (takes && version.is_some(), PROFILE.update_chain_url) {
            (true, Some(url)) => Some(mdl_core::update_chain::fetch(url).map_err(|e| {
                format!("The Deluxe update list could not be read, so the texture release for your version is not known: {e}")
            })?),
            _ => None,
        };
        let newest = chain.as_ref().map(|c| c.latest_version.clone()).unwrap_or_default();
        let pinned = chain.as_ref().zip(version.as_deref()).and_then(|(c, v)| c.min_textures_for(v));
        if let Some(args) = mdl_core::texture_downloader::request_for(takes, &textures, version.as_deref(), &newest, pinned.as_deref(), &settings) {
            mdl_core::texture_downloader::start(&ready.installed, &args).map_err(s)?;
            let v = version.as_deref().unwrap_or_default();
            let base = mdl_core::mods::penguinscreen2::pack_base_for(&settings, v);
            let release = mdl_core::texture_downloader::release_words(
                &mdl_core::texture_downloader::pack_ref_for(v, &newest, pinned.as_deref()).unwrap_or_default(),
            );
            // An installed pack opens on Sync; an older downloader's Sync asks for a GitHub token.
            let installed = matches!(mdl_core::mods::penguinscreen2::find_pack_folder(&textures.join(PROFILE.game_id).join("replacements"), &base), Ok(Some(_)));
            let what = if installed { "update" } else { "install" };
            let set = if chosen_elsewhere(&emulator_data) {
                format!(
                    " It is set to {what} the texture pack for Deluxe {v} (the team's {release}) as {base} in the textures folder you chose, {}. To install somewhere else, use Change folder beside the Texture downloader button and open the downloader again.",
                    textures.display()
                )
            } else {
                format!(
                    " It is set to {what} the texture pack for Deluxe {v} (the team's {release}) as {base} in the launcher's texture folder {}. To install somewhere else, use Change folder beside the Texture downloader button and open the downloader again.",
                    textures.display()
                )
            };
            let token = if installed && !abilities.syncs_without_token {
                " This release's Sync asks for a GitHub token; a newer release of the texture downloader will not."
            } else {
                ""
            };
            return Ok(match ready.note {
                Some(n) => format!("{n} The texture downloader {} is open.{set}{token}", ready.installed.tag),
                None => format!("The texture downloader {} is open.{set}{token}", ready.installed.tag),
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

// ---------------------------------------------------------------------------
// Texture jobs in the background (texture_jobs.rs): a downloader whose --help
// says it runs headless installs, moves and updates the playing version's
// textures by itself while nothing is playing, and updates itself too, so the
// launcher neither fetches nor replaces it. Older downloaders keep the window
// and the Update textures / Move textures here buttons.
// ---------------------------------------------------------------------------

/// The texture job this launcher runs now: its downloader's process (once
/// started) and the Stop flag. `None` when none runs.
struct JobHandle {
    pid: Option<u32>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
static TEXTURE_JOB: std::sync::Mutex<Option<JobHandle>> = std::sync::Mutex::new(None);
/// The installed downloader's abilities, kept by its program's sha256 (one --help each).
static DOWNLOADER_ABILITIES: std::sync::Mutex<Option<(String, mdl_core::texture_downloader::Abilities)>> = std::sync::Mutex::new(None);
/// A failed job starts again by itself only after this long (Try again starts it at once).
const TEXTURE_JOB_RETRY_AFTER: u64 = 30 * 60;
/// Set when the player pressed Stop: nothing starts by itself again until Try again or the
/// next start of the launcher.
static TEXTURE_JOB_STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn texture_job_running() -> bool {
    TEXTURE_JOB.lock().map(|j| j.is_some()).unwrap_or(false)
}

/// What the Play page shows about texture jobs.
#[derive(Serialize, Default, Clone, Debug, PartialEq, Eq)]
pub struct TextureJobView {
    /// The installed downloader runs in the background: the jobs replace
    /// Update textures and Move textures here.
    background: bool,
    running: bool,
    /// running, done, failed or stopped (the last job's), when there was one.
    state: Option<String>,
    sentence: Option<String>,
    self_update: Option<String>,
    /// A failed or stopped job can be started again (Try again).
    retry: bool,
    /// Nothing runs yet, and the player is asked first: the sentence, and what the button
    /// starts ("install", "update" or "move"). A first install is always asked (about 3 GB);
    /// an update or a move only when the player chose "Ask me first".
    offer: Option<String>,
    offer_kind: Option<String>,
}

fn texture_job_view(data: &Path, background: bool) -> TextureJobView {
    use mdl_core::texture_jobs as tj;
    let running = texture_job_running();
    let Some(r) = tj::read(data, running) else { return TextureJobView { background, running, ..Default::default() } };
    let state = serde_json::to_value(r.state).ok().and_then(|v| v.as_str().map(str::to_string));
    TextureJobView {
        background,
        running,
        retry: matches!(r.state, tj::State::Failed | tj::State::Stopped) && !running,
        sentence: Some(r.sentence()),
        self_update: r.self_update.clone(),
        state,
        offer: None,
        offer_kind: None,
    }
}

/// Whether `installed` runs headless (and so updates itself), from one --help kept by its sha256.
fn runs_headless(installed: &mdl_core::texture_downloader::Installed) -> bool {
    use mdl_core::texture_downloader as td;
    let Ok(mut kept) = DOWNLOADER_ABILITIES.lock() else { return false };
    match kept.as_ref() {
        Some((sha, a)) if *sha == installed.program_sha256 => a.headless,
        _ => match td::abilities(installed) {
            Ok(a) => {
                *kept = Some((installed.program_sha256.clone(), a));
                a.headless
            }
            Err(_) => false,
        },
    }
}
/// Set once this launcher has fetched the downloader for the background jobs.
static DOWNLOADER_FETCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The downloader for the background jobs. One that runs headless updates
/// itself, so it is used as it is: never fetched or replaced. When none is
/// installed (the launcher installs it the first time) or the installed one
/// cannot update itself, the newest release is fetched and checked as the
/// buttons do, once a session. `None` when no downloader that runs headless
/// can be had.
fn background_downloader(data: &Path) -> Option<mdl_core::texture_downloader::Installed> {
    use mdl_core::texture_downloader as td;
    let root = td::root(data);
    if let Some(installed) = td::installed(&root).filter(|i| td::verify(i).is_ok()) {
        if runs_headless(&installed) {
            return Some(installed);
        }
    }
    if DOWNLOADER_FETCHED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    let asset = td::asset_name(PROFILE)?;
    let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", mdl_core::build_version()));
    let ready = td::ensure_latest(&http, &root, asset).ok()?;
    runs_headless(&ready.installed).then_some(ready.installed)
}

/// Start a job for Deluxe `v` in a thread that holds `guard` (so Play and the
/// other launcher actions wait) until the downloader exits.
fn start_texture_job(
    guard: crate::LaunchGuard,
    data: &Path,
    installed: &mdl_core::texture_downloader::Installed,
    kind: mdl_core::texture_jobs::Kind,
    v: &str,
    settings: &mdl_core::settings::Settings,
    textures: &Path,
) -> Result<(), String> {
    use mdl_core::texture_downloader as td;
    use mdl_core::texture_jobs as tj;
    let chain = match PROFILE.update_chain_url {
        Some(url) => Some(mdl_core::update_chain::fetch(url).map_err(|e| {
            format!("The Deluxe update list could not be read, so the texture release for Deluxe {v} is not known: {e}")
        })?),
        None => None,
    };
    let newest = chain.as_ref().map(|c| c.latest_version.clone()).unwrap_or_default();
    let pinned = chain.as_ref().and_then(|c| c.min_textures_for(v));
    let request = td::request_for(true, textures, Some(v), &newest, pinned.as_deref(), settings)
        .ok_or_else(|| format!("Deluxe {v} has no texture release to name."))?;
    let release = td::pack_ref_for(v, &newest, pinned.as_deref()).unwrap_or_default();
    td::verify(installed).map_err(s)?;
    let args = tj::job_args(kind, &request);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *TEXTURE_JOB.lock().map_err(s)? = Some(JobHandle { pid: None, stop: stop.clone() });
    let record = tj::Record::new(kind, v, &release);
    let _ = tj::write(data, &record);
    let (data, program) = (data.to_path_buf(), installed.program.clone());
    std::thread::spawn(move || {
        let _guard = guard;
        let _ended = tj::run(
            &program,
            &args,
            &data,
            record,
            |pid| {
                if let Ok(mut j) = TEXTURE_JOB.lock() {
                    if let Some(h) = j.as_mut() {
                        h.pid = Some(pid);
                    }
                }
            },
            || stop.load(std::sync::atomic::Ordering::SeqCst),
        );
        // How it ended is in its record (texture-job.json). The next texture check asks GitHub again about the pack as it is now.
        if let Ok(mut c) = TEXTURE_CHECK.lock() {
            *c = None;
        }
        if let Ok(mut j) = TEXTURE_JOB.lock() {
            *j = None;
        }
    });
    Ok(())
}

/// After the page's texture check: start what the playing version's textures
/// need, in the background, when the installed downloader runs headless and
/// nothing plays. No pack and another version's pack: move it here, then
/// update it. No pack at all: install. A pack the check found below its
/// version's minimum or behind the newest textures: update it. A job that
/// failed less than 30 minutes ago is not started again unless `force` (Try
/// again, Update textures); `force` also updates a pack that looks current.
#[tauri::command]
pub async fn m09_texture_auto(force: bool) -> Result<TextureJobView, String> {
    blocking(move |p| {
        use mdl_core::mods::penguinscreen2 as pack;
        use mdl_core::texture_jobs as tj;
        let data = p.paths.data_root().map_err(s)?;
        if texture_job_running() {
            return Ok(texture_job_view(&data, true));
        }
        if force {
            TEXTURE_JOB_STOPPED.store(false, std::sync::atomic::Ordering::SeqCst);
        } else if TEXTURE_JOB_STOPPED.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(texture_job_view(&data, true));
        }
        let Some(installed) = background_downloader(&data) else { return Ok(TextureJobView::default()) };
        if crate::session_active() {
            return Ok(texture_job_view(&data, true));
        }
        let settings = load_settings(p)?;
        let sum = open_flow(p)?.summary();
        let Some(v) = playing(p, &sum, &settings)?.0 else { return Ok(texture_job_view(&data, true)) };
        let base = pack::pack_base_for(&settings, &v);
        let serial = textures_serial_dir(p)?;
        let textures = serial.parent().map(Path::to_path_buf).ok_or("The texture folder is not known.")?;
        let has_pack = matches!(pack::find_pack_folder(&serial.join("replacements"), &base), Ok(Some(_)));
        // Not again by itself soon after the last job for this version failed, or after an update
        // of it finished (a check that still finds an update then waits for Try again, never a
        // loop). A finished install does not hold back an update that comes after it.
        if !force {
            if let Some(r) = tj::read(&data, false) {
                let recent = r.finished.is_some_and(|f| tj::now().saturating_sub(f) < TEXTURE_JOB_RETRY_AFTER);
                let settled = r.state == tj::State::Failed || (r.state == tj::State::Done && r.kind == tj::Kind::Sync && has_pack);
                if r.version == v && settled && recent {
                    return Ok(texture_job_view(&data, true));
                }
            }
        }
        let carry_from = if has_pack { None } else { mdl_core::texture_releases::carry_source(&serial, &base) };
        let wants_update = has_pack && {
            let key = texture_check_subject(p).ok().flatten().map(|(_, _, _, k)| k);
            let kept = TEXTURE_CHECK.lock().map_err(s)?;
            kept.as_ref().is_some_and(|c| Some(&c.key) == key.as_ref() && (c.view.update.is_some() || c.view.below_minimum.is_some()))
        };
        if has_pack && !wants_update && !force {
            return Ok(texture_job_view(&data, true));
        }
        let update_sentence = if has_pack {
            let kept = TEXTURE_CHECK.lock().map_err(s)?;
            kept.as_ref().and_then(|c| c.view.below_minimum.clone().or_else(|| c.view.update.clone()))
        } else {
            None
        };
        let automatic = mdl_core::settings::automatic_texture_updates(&settings);
        if let Some((sentence, kind)) = texture_offer(force, automatic, has_pack, carry_from.as_deref(), &v, update_sentence.as_deref()) {
            let mut view = texture_job_view(&data, true);
            view.offer = Some(sentence);
            view.offer_kind = Some(kind.to_string());
            return Ok(view);
        }
        // Play and the other actions wait while the job runs; nothing starts while they run.
        let Ok(guard) = crate::LaunchGuard::acquire() else { return Ok(texture_job_view(&data, true)) };
        if let Some(from) = carry_from.as_deref() {
            if let Some(runtime) = settings.runtime_exe.clone().or(sum.emulator.clone()) {
                mdl_core::runtime::ensure_emulator_idle(&runtime, mdl_core::game_profile::Emulator::PenguinScreen2).map_err(s)?;
            }
            mdl_core::texture_releases::carry_pack(&serial, from, &base).map_err(s)?;
        }
        let kind = if has_pack || carry_from.is_some() { tj::Kind::Sync } else { tj::Kind::Install };
        start_texture_job(guard, &data, &installed, kind, &v, &settings, &textures)?;
        Ok(texture_job_view(&data, true))
    })
    .await
}

/// What the automatic path asks first instead of starting: `None` to start. A first install
/// (no pack, none to move) always; an update or a move when texture updates do not run by
/// themselves. `force` (the player pressed the button) never asks.
fn texture_offer(force: bool, automatic: bool, has_pack: bool, carry_from: Option<&str>, v: &str, update: Option<&str>) -> Option<(String, &'static str)> {
    if force {
        return None;
    }
    if !has_pack && carry_from.is_none() {
        return Some((format!("The Deluxe {v} textures are not installed yet (about 3 GB to download)."), "install"));
    }
    if automatic {
        return None;
    }
    match carry_from {
        Some(_) if !has_pack => Some((
            format!("Deluxe {v} has no texture pack yet. Move the textures you have for your other Deluxe version here and update them?"),
            "move",
        )),
        _ => update.map(|u| (u.to_string(), "update")),
    }
}

#[cfg(test)]
mod texture_offer_tests {
    use super::texture_offer;

    #[test]
    fn a_first_install_is_always_asked_and_the_rest_only_when_the_player_asks_first() {
        let kind = |o: Option<(String, &'static str)>| o.map(|(_, k)| k);
        // No pack, none to move: asked, whatever the setting.
        assert_eq!(kind(texture_offer(false, true, false, None, "0.7", None)), Some("install"));
        assert_eq!(kind(texture_offer(false, false, false, None, "0.7", None)), Some("install"));
        assert!(texture_offer(false, true, false, None, "0.7", None).unwrap().0.contains("about 3 GB"));
        // By themselves: an update or a move starts.
        assert_eq!(kind(texture_offer(false, true, true, None, "0.7", Some("An update is available."))), None);
        assert_eq!(kind(texture_offer(false, true, false, Some("madden09deluxe-0-7"), "0.8", None)), None);
        // Ask me first: offered.
        assert_eq!(kind(texture_offer(false, false, true, None, "0.7", Some("An update is available."))), Some("update"));
        assert_eq!(kind(texture_offer(false, false, false, Some("madden09deluxe-0-7"), "0.8", None)), Some("move"));
        // The button (force) never asks.
        assert_eq!(kind(texture_offer(true, false, false, None, "0.7", None)), None);
        assert_eq!(kind(texture_offer(true, false, true, None, "0.7", Some("x"))), None);
    }
}

/// Save the texture-update choice (Settings, and setup's Updates step).
#[tauri::command]
pub async fn m09_texture_updates(automatic: bool) -> Result<bool, String> {
    blocking(move |p| {
        mdl_core::settings::set_automatic_texture_updates(&settings_file(p)?, automatic).map_err(s)?;
        Ok(automatic)
    })
    .await
}

/// The last texture job, for the page while one runs.
#[tauri::command]
pub async fn m09_texture_job() -> Result<TextureJobView, String> {
    blocking(|p| {
        let data = p.paths.data_root().map_err(s)?;
        let background = DOWNLOADER_ABILITIES.lock().map(|a| a.as_ref().is_some_and(|(_, a)| a.headless)).unwrap_or(false);
        Ok(texture_job_view(&data, background))
    })
    .await
}

/// Stop the running texture job (and any newer copy of the downloader it started).
pub(crate) fn stop_texture_job() {
    if let Ok(j) = TEXTURE_JOB.lock() {
        if let Some(h) = j.as_ref() {
            h.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(pid) = h.pid {
                mdl_core::texture_jobs::stop(pid);
            }
        }
    }
}

#[tauri::command]
pub async fn m09_texture_job_stop() -> Result<TextureJobView, String> {
    blocking(|p| {
        TEXTURE_JOB_STOPPED.store(true, std::sync::atomic::Ordering::SeqCst);
        stop_texture_job();
        let data = p.paths.data_root().map_err(s)?;
        for _ in 0..50 {
            if !texture_job_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(texture_job_view(&data, true))
    })
    .await
}

/// The sentence Play answers while a texture job runs.
fn texture_job_blocks_play(p: &Platform) -> Option<String> {
    if !texture_job_running() {
        return None;
    }
    let data = p.paths.data_root().ok()?;
    let now = texture_job_view(&data, true).sentence.unwrap_or_default();
    Some(format!("Play waits while the textures are installed or updated: {now}. To play now, press Stop beside it."))
}

/// A file or folder dialog for the setup and settings pages.
#[tauri::command]
pub async fn m09_pick(kind: String) -> Result<Option<String>, String> {
    let d = rfd::AsyncFileDialog::new();
    let picked = match kind.as_str() {
        "emulator" => d.set_title(format!("Choose {}", mdl_core::runtime::PENGUINSCREEN2_TO_CHOOSE)).pick_file().await,
        "stock" => d.set_title("Choose your stock Madden NFL 09 disc image").add_filter("Disc image", &["iso"]).pick_file().await,
        "bios" | "cards" => d.set_title("Choose a folder").pick_folder().await,
        "ps2folder" => d.set_title("Choose your PenguinScreen2 folder (it holds inis)").pick_folder().await,
        "packfolder" => d.set_title("Choose the textures folder for the texture pack (it holds or will hold SLUS-21770)").pick_folder().await,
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
        let kept = kept_mods(p);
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
        let own = dir.path().join("my-mods");
        // A pack in the launcher's own copy makes that the folder in use, so the
        // default case stays inside this test's folder.
        let pack_file = emu.join("textures").join("SLUS-21770").join("replacements").join("madden09deluxe-0-6-1--v1").join("a.png");
        std::fs::create_dir_all(pack_file.parent().unwrap()).unwrap();
        std::fs::write(&pack_file, b"pack").unwrap();
        let cases = [
            (Settings::default(), "beside-the-pack"),
            (Settings { texture_mods_dir: Some(own.clone()), ..Settings::default() }, "the-named-folder"),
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
        assert!(!settings.contains("id=\"textures-folder\""), "Settings still has the earlier texture pack folder button");
        for id in ["id=\"downloader\"", "id=\"pack-folder\"", "id=\"pack-folder-theirs\"", "id=\"pack-folder-path\"", "id=\"pack-folder-warn\"", "id=\"pack-layout-note\"", "data-folder=\"cards\"", "id=\"facts\"", "id=\"deluxe-kept\""] {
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

// begin: tests that fail without the change that took out the earlier "Texture pack folder" setting
#[cfg(test)]
mod mods_beside_the_pack_tests {
    use super::{mod_switches_in, old_downloader_note};
    use mdl_core::settings::Settings;
    use std::path::Path;

    fn put(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// The settings 1.0.0 saved after the player chose a texture pack folder,
    /// read from a file's text the way the launcher reads them.
    fn saved_by_1_0_0(dir: &Path, folder: &Path, mods: &[&str]) -> Settings {
        let path = dir.join("settings.json");
        let mods = mods.iter().map(|m| format!("{m:?}")).collect::<Vec<_>>().join(", ");
        let text = format!(
            "{{\"schema\": {:?}, \"texture_install_dir\": {:?}, \"texture_mods\": [{mods}]}}",
            Settings::default().schema,
            folder.to_string_lossy()
        );
        std::fs::write(&path, text).unwrap();
        Settings::load(&path).expect("a 1.0.0 settings file still loads")
    }

    /// A pack in the layout the downloader gives PCSX2, with a mod of its own.
    fn pcsx2_layout(serial: &Path) {
        put(&serial.join("09JSGME.exe"), b"exe");
        put(&serial.join("replacements/loose.png"), b"loose");
        put(&serial.join("MODS/OldMod/replacements/user-customs/o.png"), b"old");
    }

    #[test]
    fn the_mods_page_lists_the_mods_of_the_pack_in_use_whatever_1_0_0_saved() {
        let dir = tempfile::tempdir().unwrap();
        let emu = dir.path().join("launcher").join("PenguinScreen2");
        // The launcher's own copy holds the pack, so it is the folder in use.
        let serial = emu.join("textures").join("SLUS-21770");
        put(&serial.join("replacements/madden09deluxe-0-7--v1/a.png"), b"pack");
        put(&serial.join("madden09deluxe-0-7/MODS/Field/replacements/user-customs/f.png"), b"mod");
        let other = dir.path().join("pcsx2").join("textures");
        pcsx2_layout(&other.join("SLUS-21770"));
        // The folder 1.0.0 saved: that other install, or the very folder in use.
        for folder in [other.clone(), emu.join("textures")] {
            let s = saved_by_1_0_0(dir.path(), &folder, &["Field"]);
            let (mods, note) = mod_switches_in(&emu, &s, Some("0.7"));
            let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(names, ["Field"], "saved folder {}: {note:?}", folder.display());
            assert_eq!(note, None, "saved folder {}", folder.display());
        }
    }

    #[test]
    fn a_pack_in_the_pcsx2_layout_is_called_that_and_is_kept_when_pcsx2_uses_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        // Before PenguinScreen2's pack is there.
        let serial = dir.path().join("SLUS-21770");
        pcsx2_layout(&serial);
        let before = old_downloader_note(&[serial.clone()]).expect("a sentence");
        assert!(before.contains("PCSX2") && before.contains("beside this one"), "{before}");
        assert!(!before.contains("older texture downloader") && !before.contains("install it again"), "{before}");
        assert!(!before.contains("delete"), "nothing is offered for deleting yet: {before}");
        // Both layouts in one folder: a folder shared with PCSX2.
        put(&serial.join("replacements/madden09deluxe-0-7--v1/a.png"), b"pack");
        put(&serial.join("madden09deluxe-0-7/MODS/Field/replacements/user-customs/f.png"), b"mod");
        let both = old_downloader_note(&[serial.clone()]).expect("a sentence");
        assert!(both.contains("the layout PCSX2 uses"), "{both}");
        assert!(both.contains("If you also use this folder with PCSX2, keep it"), "{both}");
        assert!(!both.contains("older texture downloader"), "{both}");
        let keep = both.find("keep it").unwrap();
        let delete = both.find("delete").expect("deleting is still offered to a player who has no PCSX2 there");
        assert!(keep < delete, "keeping is said before deleting: {both}");
    }
}
// end: tests that fail without the change

#[cfg(test)]
mod missing_mod_tests {
    use super::{mod_switches_in, set_mod_in};
    use mdl_core::settings::Settings;
    use std::path::{Path, PathBuf};

    fn put(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// A launcher folder whose own copy holds the pack (so it is the folder in
    /// use), and that pack's mods folder.
    fn pack_in_use(dir: &Path) -> (PathBuf, PathBuf) {
        let emu = dir.join("launcher").join("PenguinScreen2");
        let serial = emu.join("textures").join("SLUS-21770");
        put(&serial.join("replacements/madden09deluxe-0-7--v1/a.png"), b"pack");
        (emu, serial.join("madden09deluxe-0-7").join("MODS"))
    }

    fn rows(emu: &Path, s: &Settings) -> (Vec<(String, bool, bool)>, Option<String>) {
        let (mods, note) = mod_switches_in(emu, s, Some("0.7"));
        (mods.into_iter().map(|m| (m.name, m.on, m.missing)).collect(), note)
    }

    #[test]
    fn a_mod_turned_on_that_the_pack_does_not_have_is_listed_and_can_only_be_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let (emu, mods_dir) = pack_in_use(dir.path());
        put(&mods_dir.join("Field/replacements/user-customs/f.png"), b"mod");
        put(&mods_dir.join("Lights/replacements/user-customs/l.png"), b"mod");
        let mut s = Settings { texture_mods: vec!["Gone".into(), "Field".into(), "Gone".into()], ..Settings::default() };
        let (listed, note) = rows(&emu, &s);
        assert_eq!(
            listed,
            vec![("Field".to_string(), true, false), ("Lights".to_string(), false, false), ("Gone".to_string(), true, true)],
            "the pack's mods, then the one it does not have, once"
        );
        let note = note.expect("the player is told");
        assert!(note.contains("Gone") && note.contains("does not apply"), "{note}");
        // It cannot be turned on; turning it off takes it out of the settings and the list.
        let (mods, _) = mod_switches_in(&emu, &s, Some("0.7"));
        assert!(set_mod_in(&mut s, &mods, "Gone", true).unwrap_err().contains("cannot be turned on"));
        assert_eq!(s.texture_mods.iter().filter(|m| *m == "Gone").count(), 2, "a refusal changes nothing");
        set_mod_in(&mut s, &mods, "Gone", false).unwrap();
        assert_eq!(s.texture_mods, vec!["Field".to_string()]);
        let (listed, note) = rows(&emu, &s);
        assert_eq!(listed, vec![("Field".to_string(), true, false), ("Lights".to_string(), false, false)]);
        assert_eq!(note, None);
        // A name the page does not list is still refused, on or off; the pack's own mods go both ways.
        let (mods, _) = mod_switches_in(&emu, &s, Some("0.7"));
        assert!(set_mod_in(&mut s, &mods, "Gone", false).is_err());
        assert!(set_mod_in(&mut s, &mods, "Never There", true).is_err());
        set_mod_in(&mut s, &mods, "Lights", true).unwrap();
        set_mod_in(&mut s, &mods, "Field", false).unwrap();
        assert_eq!(s.texture_mods, vec!["Lights".to_string()]);
    }

    #[test]
    fn with_no_mods_folder_nothing_turned_on_is_called_missing() {
        let dir = tempfile::tempdir().unwrap();
        // The pack folder is there, its mods folder is not (yet).
        let (emu, mods_dir) = pack_in_use(dir.path());
        assert!(!mods_dir.exists());
        let s = Settings { texture_mods: vec!["Field".into()], ..Settings::default() };
        let (listed, note) = rows(&emu, &s);
        assert!(listed.is_empty(), "{listed:?}");
        assert!(note.unwrap().contains("No texture mods folder yet"));
    }
}

#[cfg(test)]
mod pack_folder_view_tests {
    use super::pack_folder_view_of;
    use std::path::PathBuf;

    #[test]
    fn the_folder_line_says_where_the_folder_comes_from_and_the_reminder_names_the_folder_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str| {
            let p = dir.path().join(name);
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let (theirs, chosen, old, launchers) = (make("theirs"), make("chosen"), make("old"), make("launchers"));
        let view = |folder: &PathBuf, chosen: Option<&PathBuf>| pack_folder_view_of(folder.clone(), Some(theirs.clone()), chosen.cloned(), &launchers);

        let v = view(&theirs, None);
        assert_eq!((v.from, v.chosen, v.note), ("your PenguinScreen2's own textures folder", false, None));
        let v = view(&launchers, None);
        assert_eq!((v.from, v.chosen, v.note.is_none()), ("the launcher's own folder", false, true));

        let v = view(&chosen, Some(&chosen));
        assert_eq!((v.from, v.chosen), ("chosen by you", true));
        let note = v.note.expect("the reminder");
        assert!(note.contains(&chosen.display().to_string()) && note.contains("does not show the Deluxe textures"), "{note}");

        // A pack still waits to move: the line shows the earlier folder, and says so; the reminder still names
        // the folder chosen, never "this folder".
        let v = view(&old, Some(&chosen));
        assert_eq!((v.from, v.chosen), ("the pack is still here until the next Play", true));
        let note = v.note.expect("the reminder");
        assert!(note.contains(&chosen.display().to_string()) && !note.contains("this folder"), "{note}");
        assert!(!note.contains(&old.display().to_string()), "{note}");

        // Their PenguinScreen2's own folder chosen by name is no choice elsewhere: no reminder.
        assert_eq!(view(&theirs, Some(&theirs)).note, None);
    }
}
