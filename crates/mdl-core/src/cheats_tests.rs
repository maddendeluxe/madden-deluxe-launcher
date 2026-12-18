//! Tests for [`super`]: the cheats list, with files shaped like the team's
//! v0.7 zip (synthetic text, the same layout: one file per cheat, named for
//! the CRC, some with named groups, three cameras that write the same words).

use super::*;
use std::io::Write as _;

const CRC: &str = "0647B0F8";
const SERIAL: &str = "SLUS-21770";

const FIRST_PERSON: &str = "gametitle=Madden NFL 09 (first-person camera Test A)\ncomment=Test A: first-person pullback.\npatch=1,EE,008F6BF8,word,BF4CCCCD\npatch=1,EE,008F6C08,word,BF4CCCCD\n";
const FANTASY: &str = "// Favorite Team missing-map fallback\npatch=1,EE,002A1000,word,24020001\n";
const CAM_15: &str = "gametitle=Madden NFL 09\ncomment=Superstar camera zoom out 1.5x - Test B\npatch=1,EE,00500000,word,3FC00000\npatch=1,EE,00500004,word,3FC00000\n";
const CAM_20: &str = "gametitle=Madden NFL 09\ncomment=Superstar camera - Test C\npatch=1,EE,00500000,word,40000000\npatch=1,EE,00500008,word,40000000\n";
const SPECIAL: &str = "gametitle=Madden NFL 09\n\n[Multi-Stadium Special Game Profiles v9]\ndescription=Stadium profiles.\npatch=1,EE,00600000,word,00000001\n";
const SEEDS: &str = "gametitle=Madden NFL 09\n\n[Scorebug - Test N]\npatch=1,EE,00700000,word,1\n\n[Scorebug - Optional Playoff Seeds Test M4]\npatch=1,EE,00700004,word,2\n";

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in files {
            z.start_file(*name, opts).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn release_zip() -> Vec<u8> {
    zip_of(&[
        ("0647B0F8_first-person.pnach", FIRST_PERSON),
        ("0647B0F8_fix_FantasyChallenge.pnach", FANTASY),
        ("0647B0F8_Madden09_Superstar_1_5x_Cam.pnach", CAM_15),
        ("0647B0F8_Madden09_Superstar_2_0x_Cam.pnach", CAM_20),
        ("0647B0F8_SpecialGames.pnach", SPECIAL),
        ("0647B0F8_Scorebug_PlayoffSeeds.pnach", SEEDS),
        ("3293EB6A_for-another-build.pnach", FANTASY),
        ("readme.txt", "not a cheat"),
        ("sub/0647B0F8_in-a-folder.pnach", FANTASY),
    ])
}

fn ids(cheats: &[Cheat]) -> Vec<String> {
    let mut v: Vec<String> = cheats.iter().map(|c| c.id.clone()).collect();
    v.sort();
    v
}

#[test]
fn only_this_versions_files_are_offered_with_plain_names_groups_and_addresses() {
    let cheats = read_zip(&release_zip(), "0647b0f8").unwrap();
    assert_eq!(
        ids(&cheats),
        vec![
            "Madden09_Superstar_1_5x_Cam",
            "Madden09_Superstar_2_0x_Cam",
            "Scorebug_PlayoffSeeds",
            "SpecialGames",
            "first-person",
            "fix_FantasyChallenge"
        ]
    );
    let special = cheats.iter().find(|c| c.id == "SpecialGames").unwrap();
    assert_eq!(special.title, "Special game stadiums (Super Bowl, Mexico, London)");
    assert_eq!(special.groups, vec!["Multi-Stadium Special Game Profiles v9"]);
    assert_eq!(special.about, "Stadium profiles.");
    assert!(!special.test);
    let fp = cheats.iter().find(|c| c.id == "first-person").unwrap();
    assert!(fp.test, "its own text calls it a test");
    assert!(fp.groups.is_empty());
    assert_eq!(fp.writes.len(), 2);
    assert!(fp.writes.contains("EE:008F6BF8"));
    let seeds = cheats.iter().find(|c| c.id == "Scorebug_PlayoffSeeds").unwrap();
    assert_eq!(seeds.groups.len(), 2);
    assert!(read_zip(&release_zip(), "3293EB6A").unwrap().len() == 1, "another build's file is for that build only");
}

#[test]
fn a_zip_with_too_many_files_or_that_is_no_zip_is_refused() {
    let many: Vec<(String, String)> = (0..65).map(|i| (format!("0647B0F8_c{i}.pnach"), FANTASY.to_string())).collect();
    let refs: Vec<(&str, &str)> = many.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(read_zip(&zip_of(&refs), CRC).unwrap_err().to_string(), ZIP_REFUSED);
    assert_eq!(read_zip(b"not a zip", CRC).unwrap_err().to_string(), ZIP_REFUSED);
    let big = "patch=1,EE,00100000,word,00000000\n".repeat(40_000);
    assert_eq!(read_zip(&zip_of(&[("0647B0F8_big.pnach", &big)]), CRC).unwrap_err().to_string(), ZIP_REFUSED);
}

#[test]
fn two_cameras_that_write_the_same_word_clash() {
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    let on = vec!["Madden09_Superstar_1_5x_Cam".to_string(), "Madden09_Superstar_2_0x_Cam".to_string()];
    assert_eq!(clashes(&cheats, &on).len(), 1);
    assert!(clashes(&cheats, &["first-person".into(), "SpecialGames".into(), "Madden09_Superstar_1_5x_Cam".into()]).is_empty());
}

struct Folder {
    _dir: tempfile::TempDir,
    emu: PathBuf,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let emu = dir.path().join("PenguinScreen2");
    std::fs::create_dir_all(emu.join("inis")).unwrap();
    Folder { _dir: dir, emu }
}

fn on_ids(v: &View) -> Vec<String> {
    let mut out: Vec<String> = v.cheats.iter().filter(|c| c.on).map(|c| c.cheat.id.clone()).collect();
    out.sort();
    out
}

fn game_settings(emu: &Path) -> String {
    std::fs::read_to_string(emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"))).unwrap_or_default()
}

#[test]
fn every_cheat_starts_off_and_a_switch_puts_exactly_that_cheat_on_and_off_again() {
    let f = folder();
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    assert!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()).is_empty(), "every cheat starts off");

    let done = apply(&f.emu, SERIAL, CRC, &cheats, &["SpecialGames".into(), "fix_FantasyChallenge".into()]).unwrap();
    assert_eq!(done.turned_on.len(), 2);
    assert_eq!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()), vec!["SpecialGames", "fix_FantasyChallenge"]);
    let file = f.emu.join("cheats").join(format!("{SERIAL}_{CRC}-SpecialGames.pnach"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SPECIAL, "installed exactly as the release ships it");
    let gs = game_settings(&f.emu);
    assert!(gs.contains("Enable = Multi-Stadium Special Game Profiles v9"), "{gs}");
    assert!(gs.contains("EnableCheats = true"), "{gs}");

    // Off: the file and the launcher's Enable line go.
    let done = apply(&f.emu, SERIAL, CRC, &cheats, &["fix_FantasyChallenge".into()]).unwrap();
    assert_eq!(done.turned_off, vec!["Special game stadiums (Super Bowl, Mexico, London)".to_string()]);
    assert!(!file.exists());
    assert!(!game_settings(&f.emu).contains("Multi-Stadium"));
    assert_eq!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()), vec!["fix_FantasyChallenge"]);

    // On again: its group is listed again (a switch is never left half on).
    apply(&f.emu, SERIAL, CRC, &cheats, &["SpecialGames".into()]).unwrap();
    assert_eq!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()), vec!["SpecialGames"]);
    assert!(game_settings(&f.emu).contains("Enable = Multi-Stadium Special Game Profiles v9"));

    // All off, the last one included.
    apply(&f.emu, SERIAL, CRC, &cheats, &[]).unwrap();
    assert!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()).is_empty());
    assert!(std::fs::read_dir(f.emu.join("cheats")).unwrap().next().is_none(), "no launcher file left behind");
}

#[test]
fn a_clash_or_an_unknown_cheat_changes_nothing() {
    let f = folder();
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    let both = ["Madden09_Superstar_1_5x_Cam".to_string(), "Madden09_Superstar_2_0x_Cam".to_string()];
    let e = apply(&f.emu, SERIAL, CRC, &cheats, &both).unwrap_err().to_string();
    assert!(e.contains("only one of them can be on"), "{e}");
    assert!(apply(&f.emu, SERIAL, CRC, &cheats, &["nope".into()]).is_err());
    assert!(!f.emu.join("cheats").exists(), "nothing was written");
}

#[test]
fn a_cheat_file_the_player_changed_or_put_there_is_theirs_and_left_alone() {
    let f = folder();
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    apply(&f.emu, SERIAL, CRC, &cheats, &["first-person".into()]).unwrap();
    let file = f.emu.join("cheats").join(format!("{SERIAL}_{CRC}-first-person.pnach"));
    std::fs::write(&file, "// my own edit\npatch=1,EE,008F6BF8,word,00000000\n").unwrap();
    let v = view(&f.emu, SERIAL, CRC, &cheats).unwrap();
    let fp = v.cheats.iter().find(|c| c.cheat.id == "first-person").unwrap();
    assert!(fp.yours && !fp.on);
    apply(&f.emu, SERIAL, CRC, &cheats, &[]).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("my own edit"), "the player's file stays");

    // A file of a cheat's name the launcher never wrote: the same.
    let other = f.emu.join("cheats").join(format!("{SERIAL}_{CRC}-SpecialGames.pnach"));
    std::fs::write(&other, SPECIAL).unwrap();
    let done = apply(&f.emu, SERIAL, CRC, &cheats, &["SpecialGames".into()]).unwrap();
    assert_eq!(done.left.len(), 1);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), SPECIAL);
}

#[test]
fn the_players_own_enable_lines_and_their_cheats_off_setting_stay() {
    let f = folder();
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    let gs = f.emu.join("gamesettings");
    std::fs::create_dir_all(&gs).unwrap();
    std::fs::write(gs.join(format!("{SERIAL}_{CRC}.ini")), "[EmuCore]\nEnableCheats = false\n\n[Cheats]\nEnable = Mine\n").unwrap();
    apply(&f.emu, SERIAL, CRC, &cheats, &["SpecialGames".into()]).unwrap();
    let text = game_settings(&f.emu);
    assert!(text.contains("EnableCheats = false"), "the player's off stays: {text}");
    assert!(text.contains("Enable = Mine"));
    assert!(view(&f.emu, SERIAL, CRC, &cheats).unwrap().off_for_this_game);
    apply(&f.emu, SERIAL, CRC, &cheats, &[]).unwrap();
    assert!(game_settings(&f.emu).contains("Enable = Mine"), "a line the launcher did not add stays");
}

#[test]
fn the_release_zip_is_found_by_its_name_and_needs_a_checksum() {
    let json = br#"{"assets":[{"name":"v0.7.xdelta","size":1,"digest":"sha256:00","browser_download_url":"https://x/a"},
        {"name":"v0.7.cheats.zip","size":14594,"digest":"sha256:c9d1c47c66baac0d17af743a894c1bf1712eaf53b7155997367cacb3138a6aad","browser_download_url":"https://x/v0.7.cheats.zip"}]}"#;
    let (name, size, sha, _) = zip_asset(json).unwrap().unwrap();
    assert_eq!((name.as_str(), size), ("v0.7.cheats.zip", 14594));
    assert!(sha.starts_with("c9d1c47c"));
    assert_eq!(zip_asset(br#"{"assets":[]}"#).unwrap(), None);
    let no_sum = br#"{"assets":[{"name":"v0.7.cheats.zip","size":5,"browser_download_url":"https://x/z"}]}"#;
    assert_eq!(zip_asset(no_sum).unwrap_err().to_string(), ZIP_HAS_NO_CHECKSUM);
}

/// The team's real v0.7 zip, when `MDL_REAL_CHEATS_ZIP` names it (it is not
/// in this repository): its 8 cheats are offered for CRC 0647B0F8, and the
/// only clashes are among the three Superstar cameras.
#[test]
fn the_real_v0_7_zip_when_given() {
    let Some(path) = std::env::var_os("MDL_REAL_CHEATS_ZIP") else { return };
    let bytes = std::fs::read(path).unwrap();
    let cheats = read_zip(&bytes, CRC).unwrap();
    assert_eq!(cheats.len(), 8, "{:?}", ids(&cheats));
    let all: Vec<String> = cheats.iter().map(|c| c.id.clone()).collect();
    for (a, b) in clashes(&cheats, &all) {
        assert!(a.starts_with("Superstar camera") && b.starts_with("Superstar camera"), "{a} / {b}");
    }
    assert!(!clashes(&cheats, &all).is_empty(), "the cameras clash");
    let f = folder();
    let defaults: Vec<String> = cheats.iter().filter(|c| !c.title.starts_with("Superstar")).map(|c| c.id.clone()).collect();
    apply(&f.emu, SERIAL, CRC, &cheats, &defaults).unwrap();
    assert_eq!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()).len(), defaults.len());
    apply(&f.emu, SERIAL, CRC, &cheats, &[]).unwrap();
    assert!(on_ids(&view(&f.emu, SERIAL, CRC, &cheats).unwrap()).is_empty());
    // The team's own marks: the four cameras and the scorebug's "Test N" /
    // "Test M4" groups; SpecialGames' "// Test G" notes are not a mark.
    let mut tests: Vec<String> = cheats.iter().filter(|c| c.test).map(|c| c.id.clone()).collect();
    tests.sort();
    assert_eq!(
        tests,
        vec!["Madden09_Superstar_1_5x_Cam", "Madden09_Superstar_2_0x_Cam", "Madden09_Superstar_RegularCam", "Scorebug_PlayoffSeeds", "first-person"]
    );
}

#[test]
fn the_test_mark_is_a_label_in_the_cheats_own_name_lines() {
    assert!(marked_test("comment=Superstar normal camera - Test A\n"));
    assert!(marked_test("gametitle=x\n[Scorebug - Optional Playoff Seeds Test M4]\npatch=1,EE,0,word,0\n"));
    assert!(marked_test("[Scorebug - Test N - Team ID Correction]\n"));
    assert!(marked_test("// confirmation is still needed\n"));
    assert!(!marked_test("comment=the latest build\n"), "a word that ends in test");
    assert!(!marked_test("comment=Test the camera first\n"), "the word, not a label");
    assert!(!marked_test("comment=Tests A\n"));
    assert!(!marked_test("// Test G: loaded\npatch=1,EE,0,word,0 // Test G\n"), "a note in the body");
    let cheats = read_zip(&release_zip(), CRC).unwrap();
    assert!(cheats.iter().find(|c| c.id == "Scorebug_PlayoffSeeds").unwrap().test);
}

#[test]
fn a_tag_of_dots_is_refused_before_anything_is_fetched() {
    let dir = tempfile::tempdir().unwrap();
    for tag in ["..", ".", "", "a/b"] {
        assert_eq!(
            fetch_zip("http://127.0.0.1:9/", tag, dir.path()).unwrap_err().to_string(),
            vf::RELEASE_FILE_CHANGED,
            "{tag:?}"
        );
    }
}

/// A re-release whose zip no longer has a cheat the player had on: the
/// launcher's own unchanged file and its Enable line go at the next apply,
/// and the list says so; a changed one is the player's; a version's own
/// pnach files of the same CRC are not the cheats list's.
#[test]
fn a_cheat_that_left_the_list_is_removed_not_left_on() {
    let f = folder();
    let old = read_zip(&release_zip(), CRC).unwrap();
    apply(&f.emu, SERIAL, CRC, &old, &["SpecialGames".into(), "first-person".into(), "fix_FantasyChallenge".into()]).unwrap();
    let dir = f.emu.join("cheats");
    // The version's own set, recorded by the version install (not a cheat).
    let record_path = Emu::open(&f.emu).unwrap().record_path();
    let mut record = Record::load(&record_path).unwrap();
    let own = format!("{SERIAL}_{CRC}-TheVersionsOwn.pnach");
    std::fs::write(dir.join(&own), FANTASY).unwrap();
    record.pnach.push(RecordedFile { file: own.clone(), sha256: vf::file_sha256(&dir.join(&own)).unwrap(), cheat: false });
    record.save(&record_path).unwrap();
    // The player edits first-person; the re-release drops it and SpecialGames.
    let fp = dir.join(format!("{SERIAL}_{CRC}-first-person.pnach"));
    std::fs::write(&fp, "// mine\npatch=1,EE,008F6BF8,word,00000000\n").unwrap();
    let new: Vec<Cheat> = old.iter().filter(|c| c.id != "SpecialGames" && c.id != "first-person").cloned().collect();

    let v = view(&f.emu, SERIAL, CRC, &new).unwrap();
    assert_eq!(v.left_over, vec!["Special game stadiums (Super Bowl, Mexico, London)".to_string()]);
    assert_eq!(on_ids(&v), vec!["fix_FantasyChallenge"]);

    let done = apply(&f.emu, SERIAL, CRC, &new, &["fix_FantasyChallenge".into()]).unwrap();
    assert_eq!(done.removed, vec!["Special game stadiums (Super Bowl, Mexico, London)".to_string()]);
    assert!(done.explain().contains("no longer has them"), "{}", done.explain());
    assert!(done.turned_on.is_empty() && done.turned_off.is_empty());
    assert!(!dir.join(format!("{SERIAL}_{CRC}-SpecialGames.pnach")).exists());
    assert!(!game_settings(&f.emu).contains("Multi-Stadium"), "its Enable line went with it");
    assert!(std::fs::read_to_string(&fp).unwrap().contains("// mine"), "the player's changed file stays");
    assert!(dir.join(&own).exists(), "the version's own file is not the cheats list's");
    assert!(dir.join(format!("{SERIAL}_{CRC}-fix_FantasyChallenge.pnach")).exists());
    assert!(view(&f.emu, SERIAL, CRC, &new).unwrap().left_over.is_empty());
    // A second apply finds nothing more to remove.
    assert!(apply(&f.emu, SERIAL, CRC, &new, &["fix_FantasyChallenge".into()]).unwrap().removed.is_empty());
}
