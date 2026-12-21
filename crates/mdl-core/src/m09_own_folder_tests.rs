//! The texture pack and the conversion file in the player's own PenguinScreen2
//! folder: one shared copy of the pack, so PenguinScreen2 opened from its own
//! shortcut opens a Deluxe disc as the launcher's Play does.
//!
//! Seeded faults that must turn these RED (`MDL_TEXC_SEED`):
//! - `pack-stays`: the launcher keeps using its own textures folder;
//! - `no-pack-move`: the pack is never moved;
//! - `no-own-conversion`: no conversion file in the player's folder;
//! - `chosen-ignored`: the folder chosen in Settings is ignored (the usual one is used);
//! - `no-cross-copy`: a pack on another drive is never copied across;
//! - `no-copy-check`: the copy is put in place without checking every file arrived;
//! - `spelling-differs`: one folder written two ways counts as two folders.
//! - `textures-ignored`: the textures folder chosen for the pack in Settings is ignored.
//! - `anything-is-a-pack`: a folder that holds anything counts as holding the launcher's pack.

use std::path::{Path, PathBuf};

use crate::m09_version_check_tests::{appimage, metainfo};
use crate::mods::penguinscreen2 as pack;
use crate::mods::ps2_conversion as conv;
use crate::player_ps2::set_own_root_for_test;
use crate::session::{gate_conversion, ConversionGate};

const SERIAL: &str = "SLUS-21770";
const CRC: u32 = 0x0647_B0F8;

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A launcher emulator folder and a player's own PenguinScreen2 folder, side
/// by side in one temporary folder; the player's folder is set for this
/// thread and cleared when the guard drops.
struct Folders {
    _t: tempfile::TempDir,
    emu: PathBuf,
    own: PathBuf,
}

impl Drop for Folders {
    fn drop(&mut self) {
        set_own_root_for_test(None);
        pack::set_across_for_test(false, None);
        pack::drop_one_file_for_test(false);
    }
}

fn folders() -> Folders {
    let t = tempfile::tempdir().unwrap();
    let emu = t.path().join("launcher").join("PenguinScreen2");
    let own = t.path().join("Documents").join("PenguinScreen2");
    std::fs::create_dir_all(&emu).unwrap();
    set_own_root_for_test(Some(own.clone()));
    Folders { _t: t, emu, own }
}

/// A Deluxe 0.7 pack as the downloader installs it: the pack folder and the
/// side folder with its MODS.
fn install_pack(serial_dir: &Path) {
    put(&serial_dir.join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main").join("a.png"), b"pack");
    put(&serial_dir.join("madden09deluxe-0-7").join("MODS").join("Field").join("b.png"), b"mod");
}

#[test]
fn a_fresh_player_installs_the_pack_into_their_own_penguinscreen2_folder() {
    let f = folders();
    // Nothing in the launcher's folder: the folder in use is the player's own.
    let in_use = pack::serial_textures_dir(&f.emu, SERIAL);
    assert_eq!(in_use, f.own.join("textures").join(SERIAL));
    assert_eq!(pack::replacements_dir(&f.emu, SERIAL), f.own.join("textures").join(SERIAL).join("replacements"));
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), f.own.join("textures"));
    assert_eq!(
        pack::default_mods_dir(&f.emu, SERIAL, "madden09deluxe-0-7"),
        f.own.join("textures").join(SERIAL).join("madden09deluxe-0-7").join("MODS")
    );
    // The downloader installs there; the launch finds the pack there.
    install_pack(&in_use);
    let found = pack::find_pack_folder(&pack::replacements_dir(&f.emu, SERIAL), "madden09deluxe-0-7").unwrap();
    assert_eq!(found, Some(in_use.join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main")));
    // Nothing to move.
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn a_pack_installed_before_moves_once_to_the_players_folder_whole() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    // Until it moves, the launcher keeps using its own copy.
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), old);
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("moved"), "{note}");
    let new = f.own.join("textures").join(SERIAL);
    assert!(!old.exists(), "nothing left behind");
    assert_eq!(std::fs::read(new.join("replacements/madden09deluxe-0-7--v20261214-d30a1d5-main/a.png")).unwrap(), b"pack");
    assert_eq!(std::fs::read(new.join("madden09deluxe-0-7/MODS/Field/b.png")).unwrap(), b"mod", "the MODS side folder moves too");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), new);
    // Once moved, nothing more to do.
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn a_players_own_textures_for_the_game_are_never_mixed_or_touched() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let theirs = f.own.join("textures").join(SERIAL).join("replacements").join("their-pack--v1").join("t.png");
    put(&theirs, b"theirs");
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("stays") && note.contains("already holds"), "{note}");
    assert!(old.join("replacements").is_dir(), "the launcher's copy stays");
    assert_eq!(std::fs::read(&theirs).unwrap(), b"theirs");
    assert!(!f.own.join("textures").join(SERIAL).join("madden09deluxe-0-7").exists(), "nothing moved in beside theirs");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), old, "the launcher keeps using its own copy");
}

#[test]
fn an_empty_players_folder_of_that_name_is_no_obstacle() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    std::fs::create_dir_all(f.own.join("textures").join(SERIAL)).unwrap();
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("moved"));
    assert!(f.own.join("textures").join(SERIAL).join("replacements").is_dir());
}

#[test]
fn a_moved_textures_folder_in_the_players_settings_is_followed() {
    let f = folders();
    let elsewhere = f.own.parent().unwrap().join("big-disk").join("tex");
    put(&f.own.join("inis").join("PenguinScreen2.ini"), format!("[Folders]\nTextures = {}\n", elsewhere.display()).as_bytes());
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), elsewhere.join(SERIAL));
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("moved"));
    assert!(elsewhere.join(SERIAL).join("replacements").is_dir());
}

#[test]
fn no_known_player_folder_keeps_the_launchers_own() {
    let f = folders();
    set_own_root_for_test(None);
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), pack::launcher_serial_textures_dir(&f.emu, SERIAL));
    install_pack(&pack::launcher_serial_textures_dir(&f.emu, SERIAL));
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn the_launchers_emulator_is_pointed_at_the_folder_in_use() {
    let f = folders();
    let own_textures = f.emu.join("textures");
    let players = f.own.join("textures");
    std::fs::create_dir_all(&players).unwrap();
    let want = crate::first_run_ps2::canonical_plain(&players).unwrap().to_string_lossy().into_owned();
    // The player's folder: absolute, once.
    let set = crate::user_template::penguinscreen2_textures_folder(&f.emu, &players, None);
    assert_eq!(set.as_deref(), Some(want.as_str()));
    assert_eq!(crate::user_template::penguinscreen2_textures_folder(&f.emu, &players, Some(&want)), None, "already right");
    // The launcher's own: the key is left alone, or set back.
    assert_eq!(crate::user_template::penguinscreen2_textures_folder(&f.emu, &own_textures, None), None);
    assert_eq!(crate::user_template::penguinscreen2_textures_folder(&f.emu, &own_textures, Some("textures")), None);
    assert_eq!(
        crate::user_template::penguinscreen2_textures_folder(&f.emu, &own_textures, Some(&want)).as_deref(),
        Some("textures")
    );
}

#[test]
fn the_conversion_file_is_also_written_into_the_players_own_folder() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let app = appimage(t.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    let gate = gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7");
    assert!(matches!(gate, Ok(ConversionGate::Provided(conv::ConversionOutcome::Written(_)))), "{gate:?}");
    let name = conv::conversion_file_name("0.7");
    let launchers = conv::user_tier_dir(&f.emu, SERIAL).join(&name);
    let players = conv::user_tier_dir(&f.own, SERIAL).join(&name);
    assert!(launchers.is_file(), "the launcher's own folder, as before");
    let text = std::fs::read_to_string(&players).expect("the player's own folder too");
    assert!(conv::is_ours(&text) && conv::lists_crc(&text, CRC) && text.contains("pack: \"madden09deluxe-0-7\""), "{text}");
    // The player's settings file is never written.
    assert!(!f.own.join("inis").exists());
}

#[test]
fn a_players_own_file_for_the_disc_is_left_alone_and_no_second_one_is_written() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let app = appimage(t.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    let theirs = conv::user_tier_dir(&f.own, SERIAL).join("my-deluxe--v1.yaml");
    let text = format!(
        "{SERIAL}:\n  kind: conversion\n  version: \"1\"\n  enabled: true\n  mod: {{ name: \"Mine\", version: \"0.7\", by: \"me\" }}\n  crcs: [0x{CRC:08X}]\n"
    );
    put(&theirs, text.as_bytes());
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), text);
    assert!(!conv::user_tier_dir(&f.own, SERIAL).join(conv::conversion_file_name("0.7")).exists());
}

#[test]
fn a_moved_vrmods_folder_gets_no_file_and_an_older_build_writes_none_there() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    // [Folders] VRMods moved: the launcher does not follow it.
    put(&f.own.join("inis").join("PenguinScreen2.ini"), b"[Folders]\nVRMods = elsewhere\n");
    let app = appimage(t.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    assert!(!f.own.join("elsewhere").exists() && !f.own.join("vrmods").exists());
    std::fs::remove_file(f.own.join("inis").join("PenguinScreen2.ini")).unwrap();
    // An older PenguinScreen2: no file anywhere.
    let old = appimage(t.path(), "Old.AppImage", Some(metainfo("0.9").as_bytes()));
    let old_version = crate::ps2_version::runtime_version(&old);
    gate_conversion(&f.emu, &old, &old_version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    assert!(!f.own.join("vrmods").exists());
}

#[test]
fn a_removed_version_takes_its_conversion_files_with_it_and_leaves_others() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let app = appimage(t.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.8", 0x1234_5678, "madden09deluxe-0-8").unwrap();
    let name7 = conv::conversion_file_name("0.7");
    let name8 = conv::conversion_file_name("0.8");
    let lines = crate::session::remove_version_conversions(&f.emu, SERIAL, "0.7");
    assert_eq!(lines.len(), 2, "{lines:?}");
    for root in [&f.emu, &f.own] {
        assert!(!conv::user_tier_dir(root, SERIAL).join(&name7).exists());
        assert!(conv::user_tier_dir(root, SERIAL).join(&name8).is_file(), "another version's file stays");
    }
    // A file the launcher did not write is never removed.
    let theirs = conv::user_tier_dir(&f.own, SERIAL).join(conv::conversion_file_name("0.6"));
    put(&theirs, b"SLUS-21770:\n  kind: conversion\n");
    assert!(crate::session::remove_version_conversions(&f.emu, SERIAL, "0.6").is_empty());
    assert!(theirs.is_file());
}

/// A portable PenguinScreen2's data folder, set up (it holds its settings file).
fn portable_folder(t: &Path) -> PathBuf {
    let p = t.join("Games").join("PenguinScreen2-portable").join("PenguinScreen2");
    put(&p.join("inis").join("PenguinScreen2.ini"), b"[UI]\nSettingsVersion = 1\n");
    p
}

#[test]
fn a_chosen_folder_must_be_a_penguinscreen2_data_folder_and_not_the_launchers_copy() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let empty = t.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let err = crate::player_ps2::choose(&f.emu, Some(&empty), SERIAL).unwrap_err().to_string();
    assert!(err.contains("no inis folder holding PenguinScreen2.ini"), "{err}");
    put(&f.emu.join("inis").join("PenguinScreen2.ini"), b"[UI]\n");
    let err = crate::player_ps2::choose(&f.emu, Some(&f.emu), SERIAL).unwrap_err().to_string();
    assert!(err.contains("launcher's own copy"), "{err}");
    assert_eq!(crate::player_ps2::read_chosen(&f.emu), crate::player_ps2::Chosen::default(), "nothing recorded");
    assert_eq!(crate::player_ps2::own_data_root(&f.emu), Some(f.own.clone()), "still the usual folder");
}

#[test]
fn a_portable_folder_chosen_gets_the_pack_and_the_conversion_file() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let portable = portable_folder(t.path());
    let real = std::fs::canonicalize(&portable).unwrap();
    let note = crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    assert!(note.contains("now uses"), "{note}");
    assert_eq!(crate::player_ps2::own_data_root(&f.emu), Some(real.clone()));
    // A pack in the launcher's folder moves straight to the chosen one.
    install_pack(&pack::launcher_serial_textures_dir(&f.emu, SERIAL));
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("moved"));
    assert!(real.join("textures").join(SERIAL).join("replacements").is_dir());
    assert!(!f.own.join("textures").exists(), "never into the usual folder");
    // The conversion file goes there too.
    let app_dir = tempfile::tempdir().unwrap();
    let app = appimage(app_dir.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    assert!(conv::user_tier_dir(&real, SERIAL).join(conv::conversion_file_name("0.7")).is_file());
    assert!(!conv::user_tier_dir(&f.own, SERIAL).exists());
}

#[test]
fn changing_the_folder_moves_the_pack_at_the_next_play_and_takes_the_launchers_files_along() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    // The pack and the conversion file in the usual folder, as after an earlier Play.
    install_pack(&pack::launcher_serial_textures_dir(&f.emu, SERIAL));
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).is_some());
    let app_dir = tempfile::tempdir().unwrap();
    let app = appimage(app_dir.path(), "PenguinScreen2.AppImage", Some(metainfo("1.0").as_bytes()));
    let version = crate::ps2_version::runtime_version(&app);
    gate_conversion(&f.emu, &app, &version, SERIAL, "0.7", CRC, "madden09deluxe-0-7").unwrap();
    let theirs = conv::user_tier_dir(&f.own, SERIAL).join("their-own--v1.yaml");
    put(&theirs, b"SLUS-21770:\n  kind: conversion\n");
    // Choose a portable folder: the pack stays where it is until the next Play.
    let portable = portable_folder(t.path());
    let real = std::fs::canonicalize(&portable).unwrap();
    let note = crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    assert!(note.contains("next time you press Play"), "{note}");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), f.own.join("textures").join(SERIAL), "still where it is");
    assert!(!conv::user_tier_dir(&f.own, SERIAL).join(conv::conversion_file_name("0.7")).exists(), "the launcher's file left");
    assert!(theirs.is_file(), "the player's own file stays");
    // The next Play moves it.
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("earlier PenguinScreen2 folder"));
    assert!(real.join("textures").join(SERIAL).join("replacements").is_dir());
    assert!(!f.own.join("textures").join(SERIAL).exists());
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).previous, None, "forgotten once moved");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), real.join("textures").join(SERIAL));
    // Back to the usual folder: it moves back the same way.
    assert!(crate::player_ps2::choose(&f.emu, None, SERIAL).unwrap().contains("next time"));
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("moved"));
    assert!(f.own.join("textures").join(SERIAL).join("replacements").is_dir());
    assert_eq!(crate::player_ps2::read_chosen(&f.emu), crate::player_ps2::Chosen::default(), "no record left");
}

#[test]
fn a_chosen_folder_already_holding_textures_for_the_game_is_never_mixed() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let portable = portable_folder(t.path());
    let real = std::fs::canonicalize(&portable).unwrap();
    let mine = real.join("textures").join(SERIAL).join("replacements").join("mine--v1").join("m.png");
    put(&mine, b"mine");
    crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("already holds"));
    assert!(old.join("replacements").is_dir(), "stays in the launcher's folder");
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
}

/// Every file under a folder with its bytes, relative to it, sorted.
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                out.push((e.path().strip_prefix(dir).unwrap().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn across_drives_the_pack_is_copied_checked_put_in_place_and_only_then_removed() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let before = contents(&old);
    pack::set_across_for_test(true, None);
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("copied to the other drive"), "{note}");
    let new = f.own.join("textures").join(SERIAL);
    assert_eq!(contents(&new), before, "every file, every byte");
    assert!(!old.exists(), "the source goes once the copy is in place");
    assert!(!f.own.join("textures").join(format!(".{SERIAL}.launcher-copy")).exists(), "no copy folder left");
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).move_problem, None);
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), None);
}

#[test]
fn across_drives_without_room_nothing_moves_and_the_window_is_told() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let before = contents(&old);
    pack::set_across_for_test(true, Some(1_000));
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("stays") && note.contains("GB free"), "{note}");
    assert!(note.contains("does not show the Deluxe textures"), "the player is told what it means: {note}");
    assert_eq!(contents(&old), before, "the source untouched");
    assert!(!f.own.join("textures").join(SERIAL).exists());
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).move_problem.as_deref(), Some(note.as_str()), "kept for the window");
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), Some((old.clone(), f.own.join("textures").join(SERIAL))));
    // With room again, the next Play moves it and the problem goes.
    pack::set_across_for_test(true, None);
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("copied"));
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).move_problem, None);
}

#[test]
fn a_copy_cut_short_is_caught_before_anything_is_put_in_place() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let before = contents(&old);
    pack::set_across_for_test(true, None);
    pack::drop_one_file_for_test(true);
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("missing from the copy"), "{note}");
    assert_eq!(contents(&old), before, "the source untouched");
    assert!(!f.own.join("textures").join(SERIAL).exists(), "nothing put in place");
    assert!(!f.own.join("textures").join(format!(".{SERIAL}.launcher-copy")).exists(), "the half copy removed");
}

#[test]
fn a_copy_left_by_a_killed_run_is_cleared_first() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let stale = f.own.join("textures").join(format!(".{SERIAL}.launcher-copy"));
    put(&stale.join("half.png"), b"half");
    pack::set_across_for_test(true, None);
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("copied"));
    assert!(!stale.exists());
    assert!(!f.own.join("textures").join(SERIAL).join("half.png").exists(), "the stale half copy never mixes in");
}

#[test]
fn one_folder_written_two_ways_is_one_folder_and_nothing_waits_to_move() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let portable = portable_folder(t.path());
    let real = std::fs::canonicalize(&portable).unwrap();
    // The pack already in the chosen folder, and a record that names that folder in
    // another spelling (as the long \\?\ form was kept on Windows before).
    install_pack(&real.join("textures").join(SERIAL));
    // A second path to the same folder (a link): Path equality alone calls these
    // two folders, as it did the long and the plain Windows forms.
    let other_spelling = t.path().join("PenguinScreen2-link");
    std::os::unix::fs::symlink(&real, &other_spelling).unwrap();
    assert_ne!(other_spelling, real, "two spellings");
    std::fs::write(
        f.emu.parent().unwrap().join(crate::player_ps2::CHOSEN_FILE),
        format!("{{\"folder\": {:?}}}", other_spelling.to_string_lossy()),
    )
    .unwrap();
    let note = crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    assert!(note.contains("already"), "{note}");
    let record = crate::player_ps2::read_chosen(&f.emu);
    assert_eq!(record.previous, None, "nothing waits to move");
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), None);
    // A record that already carries the same folder as an earlier one is cleared.
    std::fs::write(
        f.emu.parent().unwrap().join(crate::player_ps2::CHOSEN_FILE),
        format!("{{\"folder\": {:?}, \"previous\": {:?}}}", real.to_string_lossy(), other_spelling.to_string_lossy()),
    )
    .unwrap();
    crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).previous, None);
    // And the move finds nothing to do (no stale "already holds" problem).
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).move_problem, None);
}

// The textures folder the player chooses for the pack in Settings ("Change
// folder" beside the Texture downloader button), in place of their
// PenguinScreen2's own.

/// A folder of the player's own for the pack, beside the other folders.
fn chosen_textures(f: &Folders) -> PathBuf {
    let dir = f.own.parent().unwrap().parent().unwrap().join("Games").join("old-emulator").join("textures");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

#[test]
fn a_chosen_textures_folder_is_where_the_downloader_installs_and_play_loads() {
    let f = folders();
    let mine = chosen_textures(&f);
    let note = crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    assert!(note.contains("not your PenguinScreen2's own textures folder"), "the player is told: {note}");
    assert!(!note.contains("next time"), "nothing to move: {note}");
    // The downloader's request and [Folders] Textures both read this.
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), mine);
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), mine.join(SERIAL));
    let set = crate::user_template::penguinscreen2_textures_folder(&f.emu, &pack::textures_root_in_use(&f.emu, SERIAL), None);
    assert_eq!(set.as_deref(), Some(mine.to_string_lossy().as_ref()), "the launcher's emulator is pointed there");
    install_pack(&pack::serial_textures_dir(&f.emu, SERIAL));
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None, "installed in place: nothing moves");
    assert!(!f.own.join("textures").join(SERIAL).exists(), "nothing in their PenguinScreen2's folder");
    // The player's own settings file is never written.
    assert!(!f.own.join("inis").exists());
}

#[test]
fn an_installed_pack_moves_to_the_chosen_folder_at_the_next_play_and_back_again() {
    let f = folders();
    let theirs = f.own.join("textures").join(SERIAL);
    install_pack(&theirs);
    let before = contents(&theirs);
    let mine = chosen_textures(&f);
    let note = crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    assert!(note.contains("next time you press Play"), "{note}");
    // Until the next Play, the pack is used where it is.
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), theirs);
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), Some((theirs.clone(), mine.join(SERIAL))));
    let moved = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(moved.contains("textures folder you chose") && moved.contains("does not look there"), "{moved}");
    assert_eq!(contents(&mine.join(SERIAL)), before, "every file, every byte");
    assert!(!theirs.exists());
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), mine.join(SERIAL));
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).previous_textures, None, "forgotten once moved");
    // Back to their PenguinScreen2's own: it moves back the same way.
    let back = crate::player_ps2::choose_textures(&f.emu, None, SERIAL).unwrap();
    assert!(back.contains("PenguinScreen2's own textures folder") && back.contains("next time"), "{back}");
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("finds it too"));
    assert_eq!(contents(&theirs), before);
    assert_eq!(crate::player_ps2::read_chosen(&f.emu), crate::player_ps2::Chosen::default(), "no record left");
}

#[test]
fn a_pack_in_the_launchers_own_copy_moves_to_the_chosen_folder() {
    let f = folders();
    let old = pack::launcher_serial_textures_dir(&f.emu, SERIAL);
    install_pack(&old);
    let mine = chosen_textures(&f);
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), old, "until the next Play");
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("textures folder you chose"));
    assert!(mine.join(SERIAL).join("replacements").is_dir());
    assert!(!old.exists());
}

#[test]
fn a_chosen_textures_folder_already_holding_the_game_is_never_mixed() {
    let f = folders();
    let theirs = f.own.join("textures").join(SERIAL);
    install_pack(&theirs);
    let mine = chosen_textures(&f);
    let old_pack = mine.join(SERIAL).join("replacements").join("old-pack--v1").join("o.png");
    put(&old_pack, b"old");
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(note.contains("stays") && note.contains("textures folder you chose") && note.contains("already holds"), "{note}");
    assert!(theirs.join("replacements").is_dir(), "the pack stays where it was");
    assert_eq!(std::fs::read(&old_pack).unwrap(), b"old", "what was there is untouched");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), theirs, "the launcher keeps using the pack where it is");
}

#[test]
fn changing_the_penguinscreen2_folder_leaves_a_chosen_textures_folder_alone() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let mine = chosen_textures(&f);
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    install_pack(&mine.join(SERIAL));
    let note = crate::player_ps2::choose(&f.emu, Some(&portable_folder(t.path())), SERIAL).unwrap();
    assert!(note.contains("stays in the textures folder you chose"), "{note}");
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), mine);
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).previous, None);
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn a_textures_folder_that_cannot_hold_the_pack_is_refused() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let say = |dir: &Path| crate::player_ps2::choose_textures(&f.emu, Some(dir), SERIAL).unwrap_err().to_string();
    assert!(say(&t.path().join("missing")).contains(crate::player_ps2::NO_SUCH_TEXTURES_FOLDER));
    let game = t.path().join("tex").join(SERIAL);
    std::fs::create_dir_all(game.join("replacements")).unwrap();
    assert!(say(&game).contains(crate::player_ps2::IS_A_GAME_FOLDER));
    assert!(say(&game.join("replacements")).contains(crate::player_ps2::IS_A_GAME_FOLDER));
    let inside = f.emu.join("textures");
    std::fs::create_dir_all(&inside).unwrap();
    assert!(say(&inside).contains(crate::player_ps2::TEXTURES_IN_THE_LAUNCHERS_COPY));
    assert_eq!(crate::player_ps2::read_chosen(&f.emu), crate::player_ps2::Chosen::default(), "nothing kept");
    // Their PenguinScreen2's own textures folder is no choice at all.
    let theirs = f.own.join("textures");
    std::fs::create_dir_all(&theirs).unwrap();
    let note = crate::player_ps2::choose_textures(&f.emu, Some(&theirs), SERIAL).unwrap();
    assert!(note.contains("PenguinScreen2's own textures folder"), "{note}");
    assert_eq!(crate::player_ps2::read_chosen(&f.emu), crate::player_ps2::Chosen::default());
}

#[test]
fn a_record_from_an_older_launcher_still_reads() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let portable = std::fs::canonicalize(portable_folder(t.path())).unwrap();
    install_pack(&f.own.join("textures").join(SERIAL));
    // 1.0.0 wrote only these keys; a pack waiting in the earlier folder still moves.
    std::fs::write(
        f.emu.parent().unwrap().join(crate::player_ps2::CHOSEN_FILE),
        format!("{{\"folder\": {:?}, \"previous\": {:?}}}", portable.to_string_lossy(), f.own.to_string_lossy()),
    )
    .unwrap();
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), f.own.join("textures").join(SERIAL));
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("earlier PenguinScreen2 folder"));
    assert!(portable.join("textures").join(SERIAL).join("replacements").is_dir());
}

// begin: tests that fail without the change that took out the earlier "Texture pack folder" setting
// (1.0.0 kept a folder in the settings and read the texture mods from it).

/// One JSGME mod: a texture under user-customs, as the team's mods place them.
fn put_mod(mods_root: &Path, name: &str, file: &str) {
    put(&mods_root.join(name).join("replacements").join("user-customs").join(file), name.as_bytes());
}

/// A settings file as 1.0.0 saved it after the player chose a texture pack
/// folder, written as text so it is read the way a launcher reads it.
fn settings_file_from_1_0_0(path: &Path, folder: &Path, mods: &[&str]) {
    let mut v = serde_json::to_value(crate::settings::Settings::default()).unwrap();
    v["texture_install_dir"] = serde_json::json!(folder.to_string_lossy());
    v["texture_mods"] = serde_json::json!(mods);
    std::fs::write(path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

#[test]
fn the_mods_applied_are_the_ones_beside_the_pack_in_use_whatever_1_0_0_saved() {
    let f = folders();
    let in_use = pack::serial_textures_dir(&f.emu, SERIAL);
    install_pack(&in_use);
    let beside = in_use.join("madden09deluxe-0-7").join("MODS");
    put_mod(&beside, "Field", "field.png");
    let pack_dir = in_use.join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main");
    // Another install, in the layout the downloader gives PCSX2, with a mod of its own.
    let other = f.own.parent().unwrap().parent().unwrap().join("Games").join("pcsx2").join("textures");
    put(&other.join(SERIAL).join("09JSGME.exe"), b"exe");
    put(&other.join(SERIAL).join("replacements").join("loose.png"), b"loose");
    put_mod(&other.join(SERIAL).join("MODS"), "OldMod", "old.png");
    let dir = tempfile::tempdir().unwrap();
    // The folder 1.0.0 saved: that other install, or the very folder in use.
    for folder in [other.clone(), in_use.parent().unwrap().to_path_buf()] {
        let path = dir.path().join("settings.json");
        settings_file_from_1_0_0(&path, &folder, &["OldMod", "Field"]);
        let s = crate::settings::Settings::load(&path).expect("a 1.0.0 settings file still loads");
        assert_eq!(pack::mods_root(&s, &f.emu, SERIAL, "madden09deluxe-0-7"), beside, "saved folder {}", folder.display());
        let req = pack::session_request(&s, &f.emu, SERIAL, "0.7").unwrap().expect("a request");
        let (report, notes) = pack::apply_for_launch_unlocked(&req);
        assert!(report.is_some(), "{notes:?}");
        assert!(pack_dir.join("user-customs").join("field.png").is_file(), "the pack's own mod is applied");
        assert!(!pack_dir.join("user-customs").join("old.png").exists(), "a mod from another install is never copied in");
    }
}

#[test]
fn the_folder_1_0_0_saved_is_read_past_and_gone_at_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    settings_file_from_1_0_0(&path, &dir.path().join("textures"), &["Field"]);
    let s = crate::settings::Settings::load(&path).expect("a 1.0.0 settings file still loads");
    assert_eq!(s.texture_mods, vec!["Field".to_string()], "the rest of the file is kept");
    s.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("texture_install_dir"), "the folder is no longer kept: {text}");
    assert!(text.contains("Field"), "{text}");
}

// end: tests that fail without the change

// begin: tests that fail without the change that made a folder change move only the launcher's pack
// (before it, "the pack sits here" was "the folder holds anything", and the whole folder moved).

/// A pack in the layout the texture downloader installs for PCSX2: the JSGME
/// program, loose textures in replacements/, MODS beside them.
fn pcsx2_layout_pack(serial_dir: &Path) {
    put(&serial_dir.join("09JSGME.exe"), b"exe");
    put(&serial_dir.join("replacements").join("loose.png"), b"pcsx2 pack");
    put(&serial_dir.join("replacements").join("- uniforms").join("u.png"), b"pcsx2 uniforms");
    put_mod(&serial_dir.join("MODS"), "OldMod", "o.png");
}

/// A new, empty textures folder of the player's, on its own.
fn new_textures_folder(t: &tempfile::TempDir) -> PathBuf {
    let dir = t.path().join("new-textures");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

/// The player's textures folder shared with PCSX2: PCSX2's pack, a named
/// pack and a file of the player's own, and beside them the launcher's pack
/// with a mod and a folder a version prune set aside. Returns the folder and
/// what was in it that is not the launcher's.
fn shared_with_pcsx2(f: &Folders) -> (PathBuf, Vec<(String, Vec<u8>)>) {
    let shared = f.own.join("textures").join(SERIAL);
    pcsx2_layout_pack(&shared);
    put(&shared.join("replacements").join("their-pack--v1").join("t.png"), b"theirs");
    put(&shared.join("my notes.txt"), b"mine");
    let others = contents(&shared);
    install_pack(&shared);
    put_mod(&shared.join("madden09deluxe-0-7").join("MODS"), "Field", "field.png");
    put(&shared.join("launcher-kept_madden09deluxe-0-6--v1").join("pack folder").join("k.png"), b"kept");
    (shared, others)
}

/// The launcher's files of [`shared_with_pcsx2`], as they must arrive.
const THE_LAUNCHERS: [&str; 4] = [
    "launcher-kept_madden09deluxe-0-6--v1/pack folder/k.png",
    "madden09deluxe-0-7/MODS/Field/b.png",
    "madden09deluxe-0-7/MODS/Field/replacements/user-customs/field.png",
    "replacements/madden09deluxe-0-7--v20261214-d30a1d5-main/a.png",
];

fn names_of(dir: &Path) -> Vec<String> {
    contents(dir).into_iter().map(|(n, _)| n.replace('\\', "/")).collect()
}

#[test]
fn a_folder_that_holds_only_a_pcsx2_layout_pack_has_nothing_to_move() {
    let f = folders();
    // The player's PenguinScreen2 textures folder is also PCSX2's.
    let pcsx2 = f.own.join("textures").join(SERIAL);
    pcsx2_layout_pack(&pcsx2);
    let before = contents(&pcsx2);
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    let note = crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    assert!(!note.contains("next time"), "nothing of the launcher's is there to move: {note}");
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), mine, "the choice takes effect at once");
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), None);
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None, "Play moves nothing");
    assert_eq!(contents(&pcsx2), before, "PCSX2's pack is where it was, every file");
    assert!(!mine.join(SERIAL).exists());
    // Back, and to a folder that already holds a pack: used at once too, never stuck on the PCSX2 folder.
    crate::player_ps2::choose_textures(&f.emu, None, SERIAL).unwrap();
    let t2 = tempfile::tempdir().unwrap();
    let other = new_textures_folder(&t2);
    install_pack(&other.join(SERIAL));
    crate::player_ps2::choose_textures(&f.emu, Some(&other), SERIAL).unwrap();
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), other);
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
    assert_eq!(pack::textures_root_in_use(&f.emu, SERIAL), other, "still the folder chosen after Play");
    assert_eq!(contents(&pcsx2), before);
}

#[test]
fn changing_the_penguinscreen2_folder_leaves_a_pcsx2_layout_pack_alone() {
    let f = folders();
    let pcsx2 = f.own.join("textures").join(SERIAL);
    pcsx2_layout_pack(&pcsx2);
    let before = contents(&pcsx2);
    let t = tempfile::tempdir().unwrap();
    let portable = portable_folder(t.path());
    let real = std::fs::canonicalize(&portable).unwrap();
    let note = crate::player_ps2::choose(&f.emu, Some(&portable), SERIAL).unwrap();
    assert!(!note.contains("next time"), "{note}");
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
    assert_eq!(contents(&pcsx2), before, "PCSX2's pack is where it was");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), real.join("textures").join(SERIAL));
}

#[test]
fn from_a_folder_shared_with_pcsx2_only_the_launchers_pack_moves() {
    let f = folders();
    let (shared, others) = shared_with_pcsx2(&f);
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    let note = crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    assert!(note.contains("next time you press Play"), "{note}");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), shared, "used where it is until the next Play");
    let moved = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert_eq!(contents(&shared), others, "PCSX2's pack, the player's own pack and file: where they were, every file ({moved})");
    assert_eq!(names_of(&mine.join(SERIAL)), THE_LAUNCHERS, "the launcher's pack, its mods and the set-aside folder ({moved})");
    assert!(moved.contains("moved") && moved.contains("Everything else in that folder was left where it is"), "{moved}");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), mine.join(SERIAL));
    assert_eq!(crate::player_ps2::read_chosen(&f.emu).previous_textures, None, "forgotten once moved");
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None, "nothing more to do");
}

#[test]
fn across_drives_only_the_launchers_pack_is_copied_and_the_rest_stays() {
    let f = folders();
    let (shared, others) = shared_with_pcsx2(&f);
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    pack::set_across_for_test(true, None);
    let moved = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert_eq!(contents(&shared), others, "the rest stays, every file ({moved})");
    assert_eq!(names_of(&mine.join(SERIAL)), THE_LAUNCHERS, "every file of the pack, and no copy folder left ({moved})");
    assert!(moved.contains("copied to the other drive"), "{moved}");
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn the_pack_goes_in_beside_loose_textures_in_the_folder_chosen() {
    let f = folders();
    let theirs = f.own.join("textures").join(SERIAL);
    install_pack(&theirs);
    // The folder chosen is PCSX2's: its pack is there, loose.
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    pcsx2_layout_pack(&mine.join(SERIAL));
    let loose = contents(&mine.join(SERIAL));
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    let moved = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(moved.contains("moved") && !moved.contains("stays"), "{moved}");
    assert!(mine.join(SERIAL).join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main").join("a.png").is_file());
    assert!(mine.join(SERIAL).join("madden09deluxe-0-7").join("MODS").is_dir());
    for (name, bytes) in &loose {
        assert_eq!(&std::fs::read(mine.join(SERIAL).join(name)).unwrap(), bytes, "{name} untouched");
    }
    assert!(!theirs.exists(), "the folder the pack left held nothing else, so it went");
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), mine.join(SERIAL));
}

#[test]
fn a_move_that_was_interrupted_goes_on_at_the_next_play() {
    let f = folders();
    let (shared, others) = shared_with_pcsx2(&f);
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
    // As a move stopped half way leaves it: the side folder is in the new folder, the pack folder is not yet.
    std::fs::create_dir_all(mine.join(SERIAL)).unwrap();
    std::fs::rename(shared.join("madden09deluxe-0-7"), mine.join(SERIAL).join("madden09deluxe-0-7")).unwrap();
    let moved = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
    assert!(moved.contains("moved") && !moved.contains("stays"), "{moved}");
    assert_eq!(names_of(&mine.join(SERIAL)), THE_LAUNCHERS);
    assert_eq!(contents(&shared), others);
    assert_eq!(pack::move_to_own_folder(&f.emu, SERIAL), None);
}

#[test]
fn loose_textures_of_the_players_own_are_no_pack_and_stay_when_the_pack_moves() {
    let f = folders();
    // Loose textures in the player's PenguinScreen2 textures folder, with no JSGME program beside them.
    let own = f.own.join("textures").join(SERIAL);
    put(&own.join("replacements").join("- gear").join("g.png"), b"gear");
    put(&own.join("replacements").join("12fdd92a098faa5e-11dda8fbf4807215-00001593.png"), b"loose");
    let before = contents(&own);
    assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), own, "the pack is installed here, beside them");
    assert_eq!(crate::player_ps2::pack_waiting(&f.emu, SERIAL), None);
    install_pack(&own);
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    assert!(crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap().contains("next time"));
    assert!(pack::move_to_own_folder(&f.emu, SERIAL).unwrap().contains("moved"));
    assert_eq!(contents(&own), before, "the player's loose textures are where they were");
    assert!(mine.join(SERIAL).join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main").join("a.png").is_file());
}

// end: tests that fail without the change

#[test]
fn what_counts_as_the_launchers_pack() {
    let dir = tempfile::tempdir().unwrap();
    let s = dir.path().join(SERIAL);
    assert!(pack::pack_entries(&s).is_empty(), "no folder");
    pcsx2_layout_pack(&s);
    put(&s.join("replacements").join("their-pack--v1").join("t.png"), b"theirs");
    put(&s.join("alternates").join("x.png"), b"x");
    put(&s.join("madden09deluxe-notes.txt"), b"a file, not a folder");
    assert_eq!(pack::pack_entries(&s), Vec::<PathBuf>::new(), "a PCSX2-layout pack and a pack of the player's own are not the launcher's");
    assert!(!pack::holds_pack(&s));
    install_pack(&s);
    put(&s.join("launcher-kept_x").join("k.png"), b"k");
    // A pack under another name counts when the downloader's record shows it installed it.
    put(&s.join("replacements").join("custom-base--v2").join("c.png"), b"c");
    put(&s.join("custom-base").join(crate::kept_versions::PACK_INSTALL_RECORD), b"{}");
    // A pack folder that is a link is never the launcher's to move.
    std::os::unix::fs::symlink(s.join("alternates"), s.join("replacements").join("madden09deluxe-9-9--v1")).unwrap();
    let got: Vec<String> = pack::pack_entries(&s).iter().map(|p| p.to_string_lossy().into_owned()).collect();
    assert_eq!(
        got,
        [
            "custom-base",
            "launcher-kept_x",
            "madden09deluxe-0-7",
            "replacements/custom-base--v2",
            "replacements/madden09deluxe-0-7--v20261214-d30a1d5-main",
        ],
        "the side and set-aside folders first, the pack folders last"
    );
    assert!(pack::holds_pack(&s));
}

#[test]
fn another_version_of_the_same_pack_or_a_pack_of_the_players_own_in_the_folder_chosen_is_never_mixed() {
    for in_the_way in ["madden09deluxe-0-7--v20260101-aaaaaaa-main", "their-pack--v1"] {
        let f = folders();
        let theirs = f.own.join("textures").join(SERIAL);
        install_pack(&theirs);
        let t = tempfile::tempdir().unwrap();
        let mine = new_textures_folder(&t);
        let there = mine.join(SERIAL).join("replacements").join(in_the_way).join("x.png");
        put(&there, b"there");
        crate::player_ps2::choose_textures(&f.emu, Some(&mine), SERIAL).unwrap();
        let note = pack::move_to_own_folder(&f.emu, SERIAL).expect("a sentence");
        assert!(note.contains("stays") && note.contains("already holds"), "{in_the_way}: {note}");
        assert!(theirs.join("replacements").join("madden09deluxe-0-7--v20261214-d30a1d5-main").is_dir(), "{in_the_way}: nothing moved");
        assert_eq!(std::fs::read(&there).unwrap(), b"there");
        assert_eq!(pack::serial_textures_dir(&f.emu, SERIAL), theirs, "{in_the_way}: used where it is");
    }
}

#[test]
fn the_short_sentence_leaves_the_standing_reminder_to_the_window() {
    let f = folders();
    let t = tempfile::tempdir().unwrap();
    let mine = new_textures_folder(&t);
    let choice = crate::player_ps2::choose_textures_with(&f.emu, Some(&mine), SERIAL).unwrap();
    assert!(choice.sentence().contains("not your PenguinScreen2's own textures folder"));
    assert!(!choice.short().contains("not your PenguinScreen2's own"), "{}", choice.short());
    assert!(choice.sentence().starts_with(&choice.short()));
    let back = crate::player_ps2::choose_textures_with(&f.emu, None, SERIAL).unwrap();
    assert_eq!(back.short(), back.sentence());
}
