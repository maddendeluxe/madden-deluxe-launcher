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
