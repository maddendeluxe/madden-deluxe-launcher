//! Tests for `version_files`: synthetic pnach files and memory cards only.

use super::*;

const CRC: &str = "3293EB6A";
const SERIAL: &str = "SLUS-21770";

/// A synthetic pnach: one command before any group (the emulator runs it by
/// itself), two named groups, a comment, a repeated header.
const PNACH: &str = "gametitle=synthetic test\n\
                     patch=1,EE,00100000,word,00000001\n\
                     // a comment line\n\
                     [Group A]\n\
                     author=nobody\n\
                     patch=1,EE,00100004,word,00000002 // trailing comment\n\
                     [Group B]   \n\
                     patch=1,EE,00100008,word,00000003\n\
                     [Group A]\n\
                     patch=1,EE,0010000C,word,00000004\n";

struct Folder {
    _tmp: tempfile::TempDir,
    emu: PathBuf,
    src: PathBuf,
}

fn folder() -> Folder {
    let tmp = tempfile::tempdir().unwrap();
    let emu = tmp.path().join("data").join("PenguinScreen2");
    let src = tmp.path().join("release");
    std::fs::create_dir_all(emu.join("inis")).unwrap();
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(emu.join("inis").join("PenguinScreen2.ini"), "[UI]\nSettingsVersion = 1\n").unwrap();
    Folder { _tmp: tmp, emu, src }
}

fn put(path: &Path, bytes: &[u8]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

fn card_bytes(seed: u8) -> Vec<u8> {
    (0..4096u32).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

fn req(f: &Folder, pnach: Vec<PathBuf>, card: Option<(PathBuf, Option<String>)>) -> Request {
    Request {
        emu_root: f.emu.clone(),
        serial: SERIAL.into(),
        crc: Some(CRC.to_ascii_lowercase()),
        version: "0.6.1".into(),
        pnach,
        card,
        use_ejected_slot: false,
    }
}

fn settings(f: &Folder) -> IniDocument {
    IniDocument::parse(&std::fs::read_to_string(f.emu.join("inis").join("PenguinScreen2.ini")).unwrap())
}

fn game_settings(f: &Folder) -> String {
    std::fs::read_to_string(f.emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"))).unwrap()
}

#[test]
fn group_names_follow_the_emulators_header_rule() {
    assert_eq!(group_names(PNACH), ["Group A", "Group B"]);
    assert_eq!(group_names("[]\n[ok]\n// [commented]\n"), ["ok"], "an empty name is malformed; a comment is not a header");
    assert!(has_unlabelled_patch(PNACH));
    assert!(!has_unlabelled_patch("[Only]\npatch=1,EE,0,word,0\n"));
    // A command after a label is labelled; one before any label is not.
    assert!(!has_unlabelled_patch("gametitle=x\n[Only]\npatch=1,EE,0,word,0\n"));
}

#[test]
fn a_set_is_named_by_the_serial_and_the_versions_crc() {
    let one = pnach_names(SERIAL, "3293eb6a", &[PathBuf::from("Widescreen.pnach")]).unwrap();
    assert_eq!(one, ["SLUS-21770_3293EB6A.pnach"]);
    let two = pnach_names(SERIAL, CRC, &[PathBuf::from("Wide screen.pnach"), PathBuf::from("Camera.pnach")]).unwrap();
    assert_eq!(two, ["SLUS-21770_3293EB6A-Wide_screen.pnach", "SLUS-21770_3293EB6A-Camera.pnach"]);
    // The emulator finds `<serial>_<CRC>*.pnach`: every name must match it.
    for n in one.iter().chain(&two) {
        assert!(n.starts_with("SLUS-21770_3293EB6A") && n.ends_with(".pnach"), "{n}");
    }
    assert_eq!(pnach_names(SERIAL, "3293EB6", &[PathBuf::from("a.pnach")]).unwrap_err().to_string(), CRC_IS_NOT_A_CRC);
    assert_eq!(
        pnach_names(SERIAL, CRC, &[PathBuf::from("x/a.pnach"), PathBuf::from("y/a.pnach")]).unwrap_err().to_string(),
        PNACH_NAMES_CLASH
    );
}

#[test]
fn a_pnach_set_is_installed_unedited_and_its_named_groups_are_enabled_for_that_version() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    let report = install_in(&req(&f, vec![src.clone()], None)).unwrap();
    let target = f.emu.join("cheats").join("SLUS-21770_3293EB6A.pnach");
    assert_eq!(report.pnach_installed, [target.clone()]);
    assert_eq!(std::fs::read(&target).unwrap(), PNACH.as_bytes(), "installed byte for byte");
    assert_eq!(report.enabled, ["Group A", "Group B"]);
    assert_eq!(report.unlabelled, [target.clone()]);
    let gs = IniDocument::parse(&game_settings(&f));
    assert_eq!(gs.get("EmuCore", "EnableCheats"), Some("true"));
    assert_eq!(enable_list(&gs), ["Group A", "Group B"]);
    // Nothing goes into the global settings for cheats.
    assert!(settings(&f).get("EmuCore", "EnableCheats").is_none());
    assert!(!f.emu.join("patches").exists(), "cheats, not patches");
}

#[test]
fn a_second_install_changes_nothing_and_never_turns_back_on_what_the_player_turned_off() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    install_in(&req(&f, vec![src.clone()], None)).unwrap();
    let gs_path = f.emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"));
    // The player turns cheats off for this game, turns Group B off and adds
    // a group of their own.
    std::fs::write(&gs_path, "[EmuCore]\nEnableCheats = false\n\n[Cheats]\nEnable = Group A\nEnable = Mine\n").unwrap();
    let before = std::fs::read(&gs_path).unwrap();
    let report = install_in(&req(&f, vec![src], None)).unwrap();
    assert!(report.pnach_installed.is_empty());
    assert_eq!(report.pnach_unchanged.len(), 1);
    assert!(report.enabled.is_empty(), "{:?}", report.enabled);
    assert_eq!(report.not_reenabled, ["Group A", "Group B"]);
    assert_eq!(std::fs::read(&gs_path).unwrap(), before, "the player's per-game file is left exactly as it was");
}

#[test]
fn a_cheat_file_the_launcher_did_not_put_there_is_never_replaced_and_nothing_else_happens() {
    let f = folder();
    let theirs = put(&f.emu.join("cheats").join("SLUS-21770_3293EB6A.pnach"), b"[Mine]\npatch=1,EE,0,word,0\n");
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let err = install_in(&req(&f, vec![src], Some((card, None)))).unwrap_err();
    assert_eq!(err.to_string(), PNACH_NAME_TAKEN);
    assert_eq!(std::fs::read(&theirs).unwrap(), b"[Mine]\npatch=1,EE,0,word,0\n");
    assert!(!f.emu.join("gamesettings").exists());
    assert!(!f.emu.join("memcards").exists(), "a refusal writes nothing at all");
    assert!(!f.emu.join("inis").join(RECORD_FILE).exists());
}

#[test]
fn the_roster_card_goes_into_slot_one_of_a_folder_with_no_card() {
    let f = folder();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let sha = file_sha256(&card).unwrap();
    let report = install_in(&req(&f, vec![], Some((card, Some(sha.to_ascii_uppercase()))))).unwrap();
    let target = f.emu.join("memcards").join("M09Deluxe-September.ps2");
    assert_eq!(report.card, Some(CardOutcome::Installed { slot: 1, file: target.clone(), renamed_from: None }));
    assert_eq!(std::fs::read(&target).unwrap(), card_bytes(1));
    let doc = settings(&f);
    assert_eq!(doc.get("MemoryCards", "Slot1_Enable"), Some("true"));
    assert_eq!(doc.get("MemoryCards", "Slot1_Filename"), Some("M09Deluxe-September.ps2"));
    assert!(doc.get("MemoryCards", "Slot2_Filename").is_none(), "slot 2 untouched");
    assert!(report.game_settings.is_none(), "no pnach set, no game settings file");
}

#[test]
fn an_existing_mcd001_is_never_overwritten_and_the_card_takes_slot_two() {
    let f = folder();
    let mine = put(&f.emu.join("memcards").join("Mcd001.ps2"), &card_bytes(9));
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let report = install_in(&req(&f, vec![], Some((card, None)))).unwrap();
    assert!(matches!(report.card, Some(CardOutcome::Installed { slot: 2, .. })), "{:?}", report.card);
    assert_eq!(std::fs::read(&mine).unwrap(), card_bytes(9), "the player's card is byte-identical");
    let doc = settings(&f);
    assert!(doc.get("MemoryCards", "Slot1_Filename").is_none(), "slot 1 still names the player's card by default");
    assert_eq!(doc.get("MemoryCards", "Slot2_Filename"), Some("M09Deluxe-September.ps2"));
}

#[test]
fn with_no_free_slot_the_launcher_refuses_and_changes_nothing() {
    let f = folder();
    let ini = f.emu.join("inis").join("PenguinScreen2.ini");
    std::fs::write(&ini, "[MemoryCards]\nSlot1_Enable = false\nSlot1_Filename = Mine.ps2\n").unwrap();
    let a = put(&f.emu.join("memcards").join("Mine.ps2"), &card_bytes(7));
    // Slot 2's card is a folder card: still a card.
    std::fs::create_dir_all(f.emu.join("memcards").join("Mcd002.ps2")).unwrap();
    let before = std::fs::read(&ini).unwrap();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let err = install_in(&req(&f, vec![], Some((card, None)))).unwrap_err();
    assert_eq!(err.to_string(), SLOT_1_TURNED_OFF);
    assert_eq!(std::fs::read(&a).unwrap(), card_bytes(7));
    assert_eq!(std::fs::read(&ini).unwrap(), before);
    assert!(!f.emu.join("memcards").join("M09Deluxe-September.ps2").exists());
    // Both slots holding a card: the plain sentence.
    std::fs::write(&ini, "[MemoryCards]\nSlot1_Filename = Mine.ps2\n").unwrap();
    let card = f.src.join("M09Deluxe-September.ps2");
    assert_eq!(install_in(&req(&f, vec![], Some((card.clone(), None)))).unwrap_err().to_string(), NO_FREE_CARD_SLOT);
    // Negative control: slot 1 back on its own default name, with no card
    // there, is free, though another card (Mine.ps2) is in the folder.
    std::fs::write(&ini, "[MemoryCards]\nSlot1_Enable = true\nSlot1_Filename = Mcd001.ps2\n").unwrap();
    let report = install_in(&req(&f, vec![], Some((card, None)))).unwrap();
    assert!(matches!(report.card, Some(CardOutcome::Installed { slot: 1, .. })), "{:?}", report.card);
    assert_eq!(std::fs::read(&a).unwrap(), card_bytes(7));
}

#[test]
fn an_installed_card_holds_the_players_saves_and_is_never_installed_again() {
    let f = folder();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    install_in(&req(&f, vec![], Some((card.clone(), None)))).unwrap();
    let target = f.emu.join("memcards").join("M09Deluxe-September.ps2");
    std::fs::write(&target, card_bytes(5)).unwrap(); // the player saved a franchise
    let report = install_in(&req(&f, vec![], Some((card, None)))).unwrap();
    assert_eq!(report.card, Some(CardOutcome::AlreadyInstalled { slot: Some(1), file: target.clone() }));
    assert_eq!(std::fs::read(&target).unwrap(), card_bytes(5));
}

#[test]
fn a_card_of_the_same_name_that_is_not_the_releases_is_left_and_refused() {
    let f = folder();
    let theirs = put(&f.emu.join("memcards").join("M09Deluxe-September.ps2"), &card_bytes(8));
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    assert_eq!(install_in(&req(&f, vec![], Some((card, None)))).unwrap_err().to_string(), CARD_NAME_TAKEN);
    assert_eq!(std::fs::read(&theirs).unwrap(), card_bytes(8));
}

#[test]
fn a_card_that_is_not_the_releases_or_not_a_card_is_refused() {
    let f = folder();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let wrong = Some("0".repeat(64));
    assert_eq!(install_in(&req(&f, vec![], Some((card, wrong)))).unwrap_err().to_string(), CARD_IS_NOT_THE_RELEASES);
    let max = put(&f.src.join("Roster.max"), b"not a card");
    assert_eq!(install_in(&req(&f, vec![], Some((max, None)))).unwrap_err().to_string(), CARD_IS_NOT_A_CARD);
    assert!(!f.emu.join("memcards").exists());
}

#[test]
fn the_emulators_own_folder_keys_are_followed() {
    let f = folder();
    let elsewhere = f.src.parent().unwrap().join("cards-elsewhere");
    std::fs::write(
        f.emu.join("inis").join("PenguinScreen2.ini"),
        format!("[Folders]\nMemoryCards = {}\nCheats = mycheats\n", elsewhere.display()),
    )
    .unwrap();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    install_in(&req(&f, vec![src], Some((card, None)))).unwrap();
    assert!(elsewhere.join("M09Deluxe-September.ps2").is_file());
    assert!(f.emu.join("mycheats").join("SLUS-21770_3293EB6A.pnach").is_file());
}

#[test]
fn a_pnach_set_needs_the_versions_crc() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    let mut r = req(&f, vec![src], None);
    r.crc = None;
    assert_eq!(install_in(&r).unwrap_err().to_string(), NO_CRC_FOR_VERSION);
}

#[cfg(target_os = "linux")]
#[test]
fn nothing_is_installed_while_the_emulator_runs() {
    struct Child(std::process::Child);
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let f = folder();
    let emu_exe = f.src.parent().unwrap().join("stand-in-emulator");
    std::fs::copy("/bin/sh", &emu_exe).unwrap();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let child = Child(crate::runtime::spawn_just_written(
        std::process::Command::new(&emu_exe).args(["-c", "read line"]).stdin(std::process::Stdio::piped()),
    ));
    for _ in 0..50 {
        if crate::runtime::runtime_is_running(&emu_exe).unwrap() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let err = install(&emu_exe, &req(&f, vec![], Some((card.clone(), None)))).unwrap_err();
    assert_eq!(err.to_string(), crate::runtime::CLOSE_PENGUINSCREEN2_FIRST);
    assert!(!f.emu.join("memcards").exists());
    drop(child);
    for _ in 0..50 {
        if !crate::runtime::runtime_is_running(&emu_exe).unwrap() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(matches!(install(&emu_exe, &req(&f, vec![], Some((card, None)))).unwrap().card, Some(CardOutcome::Installed { slot: 1, .. })));
}

#[test]
fn a_release_lists_its_pnach_files_and_cards_with_their_checksums() {
    let json = br#"{"tag_name":"v9","assets":[
        {"name":"M09Deluxe-September.ps2","size":4096,"digest":"sha256:B4C113FA45B610871B647EA852A2FFCA3BE80190BA1E890932022F1CDAB415BE","browser_download_url":"https://example.invalid/card"},
        {"name":"Widescreen.pnach","size":10,"digest":"sha256:0000000000000000000000000000000000000000000000000000000000000001","browser_download_url":"https://example.invalid/p"},
        {"name":"M09Deluxe-v0_6_1_beta.xdelta","size":1,"digest":"sha256:0000000000000000000000000000000000000000000000000000000000000002","browser_download_url":"https://example.invalid/x"},
        {"name":"Rost.max","size":1,"browser_download_url":"https://example.invalid/m"}]}"#;
    let files = release_files(json).unwrap();
    assert_eq!(files.len(), 2, "{files:?}");
    assert_eq!(files[0].kind, ReleaseKind::RosterCard);
    assert_eq!(files[0].sha256, "b4c113fa45b610871b647ea852a2ffca3be80190ba1e890932022f1cdab415be");
    assert_eq!(files[1].kind, ReleaseKind::Pnach);
    // A card with no published checksum is refused, not trusted.
    let bare = br#"{"assets":[{"name":"Card.ps2","size":1,"browser_download_url":"https://example.invalid/c"}]}"#;
    assert_eq!(release_files(bare).unwrap_err().to_string(), RELEASE_FILE_HAS_NO_CHECKSUM);
}

#[test]
fn a_fetched_release_is_checked_again_before_install() {
    let f = folder();
    let dir = f.src.join("v9");
    let card = put(&dir.join("Card.ps2"), &card_bytes(2));
    let p = put(&dir.join("W.pnach"), PNACH.as_bytes());
    let list = vec![
        ReleaseFile { name: "Card.ps2".into(), kind: ReleaseKind::RosterCard, size: 4096, sha256: file_sha256(&card).unwrap(), url: String::new() },
        ReleaseFile { name: "W.pnach".into(), kind: ReleaseKind::Pnach, size: 0, sha256: file_sha256(&p).unwrap(), url: String::new() },
    ];
    // Already present with the right checksum: kept, nothing downloaded.
    assert_eq!(download(&list, &dir).unwrap().len(), 2);
    let (pnach, c) = fetched(&dir).unwrap();
    assert_eq!(pnach, [p.clone()]);
    assert_eq!(c.unwrap().0, card);
    std::fs::write(&p, b"changed").unwrap();
    assert_eq!(fetched(&dir).unwrap_err().to_string(), RELEASE_FILE_CHANGED);
}

#[test]
fn every_refusal_is_a_sentence_a_player_can_read() {
    for m in [
        NO_FREE_CARD_SLOT,
        CARD_NAME_TAKEN,
        CARD_IS_NOT_THE_RELEASES,
        PNACH_NAME_TAKEN,
        PNACH_NAMES_CLASH,
        NO_CRC_FOR_VERSION,
        CRC_IS_NOT_A_CRC,
        RELEASE_FILE_CHANGED,
        CARD_IS_NOT_A_CARD,
        CARD_THERE_BUT_NOT_MOUNTED,
        RELEASE_FILE_HAS_NO_CHECKSUM,
        PNACH_HEADER_MISREAD,
        RECORD_UNREADABLE,
        RELEASE_TAG_AMBIGUOUS,
        SLOT_1_TURNED_OFF,
        SLOT_2_TURNED_OFF,
        SLOT_1_SET_BY_THIS_VERSION,
        SLOT_2_SET_BY_THIS_VERSION,
        EJECTED_SLOT_1_QUESTION,
        EJECTED_SLOT_2_QUESTION,
        SLOT_1_CARD_MISSING,
        SLOT_2_CARD_MISSING,
        SLOT_1_NAMES_THE_CARD_BUT_IS_OFF,
        SLOT_2_NAMES_THE_CARD_BUT_IS_OFF,
        BOTH_SLOTS_NAME_THE_CARD,
    ] {
        crate::player_sentence::assert_player_safe(m);
    }
}

#[test]
fn a_header_is_read_exactly_as_the_emulator_reads_it() {
    // Clean headers, the emulator's whitespace around them.
    assert_eq!(misread_header("[A]\n\t[B]  \r\npatch=1,EE,0,word,0 // [not a header]\n// [comment]\n"), None);
    assert_eq!(group_names("[A]\n\t[B]  \r\n"), ["A", "B"]);
    // Each of these reads otherwise to the emulator, on line 2.
    for bad in ["[A] // note", "[A]\u{a0}", "\u{a0}[A]", "[ A ]", "[]", "[A"] {
        assert_eq!(misread_header(&format!("gametitle=x\n{bad}\n")), Some(2), "{bad:?}");
    }
    // A command with no `=` is not a patch command to the emulator.
    assert!(!has_unlabelled_patch("patch\n[A]\npatch=1,EE,0,word,0\n"));
}

#[test]
fn settings_are_read_and_written_without_regard_to_case() {
    let f = folder();
    let ini = f.emu.join("inis").join("PenguinScreen2.ini");
    std::fs::write(&ini, "[folders]\nmemorycards = MyCards\n\n[memorycards]\nslot1_filename = Mine.ps2\n").unwrap();
    put(&f.emu.join("MyCards").join("Mine.ps2"), &card_bytes(7));
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let report = install_in(&req(&f, vec![], Some((card, None)))).unwrap();
    assert!(matches!(report.card, Some(CardOutcome::Installed { slot: 2, .. })), "{:?}", report.card);
    assert!(f.emu.join("MyCards").join("M09Deluxe-September.ps2").is_file());
    assert_eq!(
        std::fs::read_to_string(&ini).unwrap(),
        "[folders]\nmemorycards = MyCards\n\n[memorycards]\nslot1_filename = Mine.ps2\nSlot2_Enable = true\nSlot2_Filename = M09Deluxe-September.ps2\n"
    );
    let doc = IniDocument::parse("[CHEATS]\nenable = A\n[x]\nEnable = no\n[cheats]\nENABLE = B\n");
    assert_eq!(enable_list(&doc), ["A", "B"]);
    assert_eq!(settings_value(&doc, "Cheats", "Enable").as_deref(), Some("A"));
}

#[test]
fn a_versions_release_tag_is_the_one_that_names_it() {
    // The real tags of the team's releases (2026-11-28).
    let list = br#"[{"tag_name":"v0.6.1-beta"},{"tag_name":"v0.6-beta"},{"tag_name":"v0.5.1-beta"},{"tag_name":"v0.5-beta"},
        {"tag_name":"v0.4-beta"},{"tag_name":"v0.3-beta"},{"tag_name":"v0.2-beta"},{"tag_name":"v0.1-beta"},{"tag_name":"releases"}]"#;
    assert_eq!(release_tag_for(list, "0.6.1").unwrap().as_deref(), Some("v0.6.1-beta"));
    assert_eq!(release_tag_for(list, "0.6").unwrap().as_deref(), Some("v0.6-beta"), "never v0.6.1-beta for 0.6");
    assert_eq!(release_tag_for(list, "0.4 online-fix").unwrap(), None);
    assert_eq!(release_tag_for(list, "original").unwrap(), None);
    let two = br#"[{"tag_name":"v1"},{"tag_name":"v1-beta"}]"#;
    assert_eq!(release_tag_for(two, "1").unwrap_err().to_string(), RELEASE_TAG_AMBIGUOUS);
}

#[test]
fn each_slot_that_is_not_free_is_named_in_the_refusal() {
    let cases: [(&str, &str); 4] = [
        ("Slot2_Enable = false\n", SLOT_2_TURNED_OFF),
        ("Slot2_Filename = \n", EJECTED_SLOT_2_QUESTION),
        ("Slot2_Filename = Away.ps2\n", SLOT_2_CARD_MISSING),
        ("Slot2_Enable = false\nSlot2_Filename = M09Deluxe-September.ps2\n", SLOT_2_NAMES_THE_CARD_BUT_IS_OFF),
    ];
    for (keys, sentence) in cases {
        let f = folder();
        std::fs::write(f.emu.join("inis").join("PenguinScreen2.ini"), format!("[MemoryCards]\n{keys}")).unwrap();
        put(&f.emu.join("memcards").join("Mcd001.ps2"), &card_bytes(4));
        let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
        let err = install_in(&req(&f, vec![], Some((card, None)))).unwrap_err();
        assert_eq!(err.to_string(), sentence, "{keys:?}");
        assert!(!f.emu.join("memcards").join("M09Deluxe-September.ps2").exists());
    }
    let f = folder();
    std::fs::write(
        f.emu.join("inis").join("PenguinScreen2.ini"),
        "[MemoryCards]\nSlot1_Filename = M09Deluxe-September.ps2\nSlot2_Filename = M09Deluxe-September.ps2\n",
    )
    .unwrap();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    assert_eq!(install_in(&req(&f, vec![], Some((card, None)))).unwrap_err().to_string(), BOTH_SLOTS_NAME_THE_CARD);
}

// The rules for new cheat groups in a
// re-release, a versioned name for a newer release's card, an ejected slot
// asked about.

/// The same set with a third group, as a re-release for the same CRC ships it.
const PNACH_RERELEASE: &str = "gametitle=synthetic test\n\
                               [Group A]\n\
                               patch=1,EE,00100004,word,00000002\n\
                               [Group B]\n\
                               patch=1,EE,00100008,word,00000003\n\
                               [Group C]\n\
                               patch=1,EE,00100010,word,00000005\n";

#[test]
fn a_re_release_turns_on_its_new_groups_and_keeps_the_players_offs() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    install_in(&req(&f, vec![src], None)).unwrap();
    let gs_path = f.emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"));
    // The player turns Group B off.
    std::fs::write(&gs_path, "[EmuCore]\nEnableCheats = true\n\n[Cheats]\nEnable = Group A\n").unwrap();
    let again = put(&f.src.join("again").join("Deluxe.pnach"), PNACH_RERELEASE.as_bytes());
    let report = install_in(&req(&f, vec![again.clone()], None)).unwrap();
    assert_eq!(report.enabled, ["Group C"], "only the group the launcher never offered before");
    assert!(report.not_reenabled.contains(&"Group B".to_string()), "{report:?}");
    let gs = IniDocument::parse(&game_settings(&f));
    assert_eq!(enable_list(&gs), ["Group A", "Group C"], "Group B stays off");
    // A third install of the same re-release turns nothing on.
    std::fs::write(&gs_path, "[EmuCore]\nEnableCheats = true\n\n[Cheats]\nEnable = Group A\n").unwrap();
    let third = install_in(&req(&f, vec![again], None)).unwrap();
    assert!(third.enabled.is_empty(), "Group C was offered before and the player turned it off: {third:?}");
    assert_eq!(enable_list(&IniDocument::parse(&game_settings(&f))), ["Group A"]);
}

/// Negative control: a set that was there before the launcher's record knew
/// it (put in by hand) keeps every group as the player has it, the new
/// group too, because the launcher never offered that game's groups.
#[test]
fn a_hand_installed_set_gets_no_group_turned_on_by_a_re_release() {
    let f = folder();
    put(&f.emu.join("cheats").join("SLUS-21770_3293EB6A.pnach"), PNACH.as_bytes());
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    let first = install_in(&req(&f, vec![src], None)).unwrap();
    assert!(first.enabled.is_empty(), "{first:?}");
    // The file is the player's, not the launcher's: a re-release refuses to
    // replace it, so nothing is turned on either.
    let again = put(&f.src.join("again").join("Deluxe.pnach"), PNACH_RERELEASE.as_bytes());
    assert_eq!(install_in(&req(&f, vec![again], None)).unwrap_err().to_string(), PNACH_NAME_TAKEN);
    let gs = std::fs::read_to_string(f.emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"))).unwrap_or_default();
    assert!(enable_list(&IniDocument::parse(&gs)).is_empty());
}

fn req_version(f: &Folder, card: PathBuf, version: &str) -> Request {
    Request { version: version.into(), ..req(f, vec![], Some((card, None))) }
}

#[test]
fn a_newer_releases_card_with_a_taken_name_gets_a_versioned_name_in_another_slot() {
    let f = folder();
    let old = put(&f.src.join("v0.6").join("M09Deluxe-September.ps2"), &card_bytes(1));
    install_in(&req_version(&f, old, "0.6")).unwrap();
    let first = f.emu.join("memcards").join("M09Deluxe-September.ps2");
    std::fs::write(&first, card_bytes(5)).unwrap(); // the player's saves
    let new = put(&f.src.join("v0.6.1").join("M09Deluxe-September.ps2"), &card_bytes(2));
    let report = install_in(&req_version(&f, new.clone(), "0.6.1")).unwrap();
    let versioned = f.emu.join("memcards").join("M09Deluxe-September-0.6.1.ps2");
    assert!(
        matches!(&report.card, Some(CardOutcome::Installed { slot: 2, file, .. }) if *file == versioned),
        "{:?}",
        report.card
    );
    assert_eq!(std::fs::read(&first).unwrap(), card_bytes(5), "the earlier card is never replaced");
    assert_eq!(std::fs::read(&versioned).unwrap(), card_bytes(2));
    let doc = settings(&f);
    assert_eq!(doc.get("MemoryCards", "Slot1_Filename"), Some("M09Deluxe-September.ps2"));
    assert_eq!(doc.get("MemoryCards", "Slot2_Filename"), Some("M09Deluxe-September-0.6.1.ps2"));
    // Installing 0.6.1 again finds its versioned card.
    let again = install_in(&req_version(&f, new, "0.6.1")).unwrap();
    assert_eq!(again.card, Some(CardOutcome::AlreadyInstalled { slot: Some(2), file: versioned }));
}

/// Negative controls: the same version again, or the same card bytes under
/// another version, is the card installed before, never a second copy.
#[test]
fn the_same_card_again_is_never_given_a_versioned_name() {
    let f = folder();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    install_in(&req_version(&f, card.clone(), "0.6")).unwrap();
    let target = f.emu.join("memcards").join("M09Deluxe-September.ps2");
    for version in ["0.6", "0.6.1"] {
        let r = install_in(&req_version(&f, card.clone(), version)).unwrap();
        assert_eq!(r.card, Some(CardOutcome::AlreadyInstalled { slot: Some(1), file: target.clone() }), "{version}");
    }
    assert!(!f.emu.join("memcards").join("M09Deluxe-September-0.6.1.ps2").exists());
}

#[test]
fn an_ejected_slot_is_asked_about_and_used_only_on_yes() {
    let f = folder();
    let ini = f.emu.join("inis").join("PenguinScreen2.ini");
    std::fs::write(&ini, "[MemoryCards]\nSlot2_Filename = \n").unwrap();
    put(&f.emu.join("memcards").join("Mcd001.ps2"), &card_bytes(4));
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let err = install_in(&req(&f, vec![], Some((card.clone(), None)))).unwrap_err();
    assert_eq!(err.to_string(), EJECTED_SLOT_2_QUESTION);
    assert_eq!(ejected_slot_question(&err), Some(2));
    assert!(!f.emu.join("memcards").join("M09Deluxe-September.ps2").exists(), "nothing before the answer");
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "[MemoryCards]\nSlot2_Filename = \n");
    let yes = Request { use_ejected_slot: true, ..req(&f, vec![], Some((card, None))) };
    let report = install_in(&yes).unwrap();
    assert!(matches!(report.card, Some(CardOutcome::Installed { slot: 2, .. })), "{:?}", report.card);
    assert_eq!(settings(&f).get("MemoryCards", "Slot2_Filename"), Some("M09Deluxe-September.ps2"));
    assert_eq!(std::fs::read(f.emu.join("memcards").join("Mcd001.ps2")).unwrap(), card_bytes(4));
}

/// Negative control: a free slot is taken before an ejected one, with no
/// question.
#[test]
fn a_free_slot_is_taken_before_an_ejected_one() {
    let f = folder();
    std::fs::write(f.emu.join("inis").join("PenguinScreen2.ini"), "[MemoryCards]\nSlot1_Filename = \n").unwrap();
    let card = put(&f.src.join("M09Deluxe-September.ps2"), &card_bytes(1));
    let yes = Request { use_ejected_slot: true, ..req(&f, vec![], Some((card, None))) };
    let report = install_in(&yes).unwrap();
    assert!(matches!(report.card, Some(CardOutcome::Installed { slot: 2, .. })), "{:?}", report.card);
    assert_eq!(settings_value(&settings(&f), "MemoryCards", "Slot1_Filename").as_deref(), Some(""));
}

#[test]
fn the_ejected_slot_sentences_read_as_sentences() {
    for m in [EJECTED_SLOT_1_QUESTION, EJECTED_SLOT_2_QUESTION, EJECTED_SLOT_1_LEFT, EJECTED_SLOT_2_LEFT] {
        crate::player_sentence::assert_player_safe(m);
    }
    assert_eq!(ejected_slot_left(1), EJECTED_SLOT_1_LEFT);
    assert_eq!(ejected_slot_question(&Error::player(NO_FREE_CARD_SLOT)), None);
}

#[test]
fn a_versioned_card_name_puts_the_version_before_the_extension() {
    assert_eq!(versioned_card_name("M09Deluxe-September.ps2", "0.6.1"), "M09Deluxe-September-0.6.1.ps2");
    assert_eq!(versioned_card_name("Roster.PS2", "0.4 online-fix"), "Roster-0.4_online-fix.PS2");
    assert_eq!(versioned_card_name("Roster.ps2", "a/b"), "Roster-a_b.ps2", "never a folder in the name");
}

/// The releases list's address has no slash before its query: GitHub answers
/// `.../releases/?per_page=100` with 404 (seen from the window on the test
/// machine, 2026-11-29), so the roster card was never installed.
#[test]
fn the_release_list_address_has_no_slash_before_its_query() {
    let want = "https://api.github.com/repos/maddendeluxe/madden09deluxe/releases?per_page=100";
    for api in [
        "https://api.github.com/repos/maddendeluxe/madden09deluxe/releases/tags/",
        "https://api.github.com/repos/maddendeluxe/madden09deluxe/releases/",
        "https://api.github.com/repos/maddendeluxe/madden09deluxe/releases",
    ] {
        assert_eq!(release_list_url(api), want, "{api}");
    }
    let api = release_api(&crate::game_profile::MADDEN09).unwrap();
    assert_eq!(release_list_url(api), want, "the game's own feed");
}

// Pruning a version removes its cheat files and the Enable
// lines the launcher added for them, by the record.

#[test]
fn removing_a_version_takes_its_cheat_files_and_the_launchers_lines_and_nothing_else() {
    let f = folder();
    let a = put(&f.src.join("Wide.pnach"), PNACH.as_bytes());
    let b = put(&f.src.join("Other.pnach"), b"[Group C]\npatch=1,EE,00100010,word,00000005\n");
    install_in(&req(&f, vec![a, b], None)).unwrap();
    let gs_path = f.emu.join("gamesettings").join(format!("{SERIAL}_{CRC}.ini"));
    assert_eq!(enable_list(&IniDocument::parse(&game_settings(&f))), ["Group A", "Group B", "Group C"]);
    // The player adds a line of their own and a setting.
    std::fs::write(
        &gs_path,
        "[EmuCore]\nEnableCheats = true\n\n[Cheats]\nEnable = Group A\nEnable = Group B\nEnable = Group C\nEnable = Mine\n\n\
         [EmuCore/GS]\nUpscaleMultiplier = 3\n",
    )
    .unwrap();
    // A cheat file of another version, and one the player put there by hand.
    let other = put(&f.emu.join("cheats").join("SLUS-21770_084562FF.pnach"), b"[X]\n");
    let theirs = put(&f.emu.join("cheats").join("SLUS-21770_3293EB6A_mine.pnach"), b"[Mine]\n");

    let preview = plan_removal(&f.emu, SERIAL, CRC).unwrap();
    assert_eq!(preview.removed.len(), 2, "{preview:?}");
    assert!(preview.left.is_empty());
    assert!(f.emu.join("cheats").join("SLUS-21770_3293EB6A-Wide.pnach").is_file(), "the preview changes nothing");

    let done = remove_version_in(&f.emu, SERIAL, &CRC.to_ascii_lowercase()).unwrap();
    assert_eq!(done.removed.len(), 2);
    assert!(!f.emu.join("cheats").join("SLUS-21770_3293EB6A-Wide.pnach").exists());
    assert!(!f.emu.join("cheats").join("SLUS-21770_3293EB6A-Other.pnach").exists());
    assert!(other.is_file(), "another version's file stays");
    assert!(theirs.is_file(), "a file the launcher did not put there stays");
    let mut off = done.disabled.clone();
    off.sort();
    assert_eq!(off, ["Group A", "Group B", "Group C"]);
    let gs = IniDocument::parse(&game_settings(&f));
    assert_eq!(enable_list(&gs), ["Mine"], "the player's own line stays");
    assert_eq!(gs.get("EmuCore/GS", "UpscaleMultiplier"), Some("3"), "the rest of the file stays");
    let record = Record::load(&f.emu.join("inis").join(RECORD_FILE)).unwrap();
    assert!(record.pnach.is_empty() && record.enabled.is_empty() && record.groups.is_empty() && record.seeded.is_empty(), "{record:?}");
    // A second removal has nothing to do.
    assert!(plan_removal(&f.emu, SERIAL, CRC).unwrap().is_empty());
}

#[test]
fn a_cheat_file_the_player_changed_is_kept_with_its_groups() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    install_in(&req(&f, vec![src], None)).unwrap();
    let target = f.emu.join("cheats").join("SLUS-21770_3293EB6A.pnach");
    let mut changed = PNACH.as_bytes().to_vec();
    changed.extend_from_slice(b"// the player's note\n");
    std::fs::write(&target, &changed).unwrap();
    let done = remove_version_in(&f.emu, SERIAL, CRC).unwrap();
    assert!(done.removed.is_empty());
    assert_eq!(done.left, [target.clone()]);
    assert!(done.disabled.is_empty());
    assert_eq!(std::fs::read(&target).unwrap(), changed);
    assert_eq!(enable_list(&IniDocument::parse(&game_settings(&f))), ["Group A", "Group B"], "still loaded, still on");
    let record = Record::load(&f.emu.join("inis").join(RECORD_FILE)).unwrap();
    assert_eq!(record.pnach.len(), 1, "still the launcher's record of it");
}

#[test]
fn a_version_installed_again_after_a_prune_is_set_up_as_new() {
    let f = folder();
    let src = put(&f.src.join("Deluxe.pnach"), PNACH.as_bytes());
    install_in(&req(&f, vec![src.clone()], None)).unwrap();
    remove_version_in(&f.emu, SERIAL, CRC).unwrap();
    let report = install_in(&req(&f, vec![src], None)).unwrap();
    assert_eq!(report.pnach_installed.len(), 1);
    assert_eq!(report.enabled, ["Group A", "Group B"], "turned on again, as for a new version");
}

#[test]
fn a_version_with_no_cheat_files_has_nothing_to_remove() {
    let f = folder();
    let r = plan_removal(&f.emu, SERIAL, CRC).unwrap();
    assert!(r.is_empty());
    let done = remove_version_in(&f.emu, SERIAL, CRC).unwrap();
    assert!(done.is_empty());
    assert!(!f.emu.join("gamesettings").exists(), "no settings file is made");
}
