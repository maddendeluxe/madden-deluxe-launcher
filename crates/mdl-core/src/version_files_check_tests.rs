//! The findings of an independent review of the M5 build, one test each: synthetic files only. Each test
//! failed on the first M5 build and states the safe result.

use super::*;

const CRC: &str = "3293EB6A";
const SERIAL: &str = "SLUS-21770";
const ROSTER: &str = "M09Deluxe-September.ps2";

struct F {
    _t: tempfile::TempDir,
    emu: PathBuf,
    src: PathBuf,
}

fn f(settings: &str) -> F {
    let t = tempfile::tempdir().unwrap();
    let emu = t.path().join("data").join("PenguinScreen2");
    let src = t.path().join("release");
    std::fs::create_dir_all(emu.join("inis")).unwrap();
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(emu.join("inis").join("PenguinScreen2.ini"), settings).unwrap();
    F { _t: t, emu, src }
}

fn put(p: &Path, b: &[u8]) -> PathBuf {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b).unwrap();
    p.to_path_buf()
}

fn card(seed: u8) -> Vec<u8> {
    (0..4096u32).map(|i| (i as u8) ^ seed).collect()
}

fn rq(x: &F, pnach: Vec<PathBuf>, card: Option<(PathBuf, Option<String>)>) -> Request {
    Request { emu_root: x.emu.clone(), serial: SERIAL.into(), crc: Some(CRC.into()), version: "0.6.1".into(), pnach, card, use_ejected_slot: false }
}

fn ini(x: &F) -> String {
    std::fs::read_to_string(x.emu.join("inis/PenguinScreen2.ini")).unwrap()
}

fn gs_path(x: &F) -> PathBuf {
    x.emu.join(format!("gamesettings/{SERIAL}_{CRC}.ini"))
}

fn gs(x: &F) -> String {
    std::fs::read_to_string(gs_path(x)).unwrap_or_default()
}

fn enables(x: &F) -> Vec<String> {
    enable_list(&IniDocument::parse(&gs(x)))
}

fn message(r: &Result<Report>) -> String {
    match r {
        Ok(rep) => rep.explain().join(" "),
        Err(e) => e.player_message().to_string(),
    }
}

fn slot(text: &str, n: u8) -> String {
    let doc = IniDocument::parse(text);
    doc.get("MemoryCards", &format!("Slot{n}_Filename")).map(|v| v.trim().to_string()).unwrap_or(format!("Mcd{n:03}.ps2"))
}

const PN: &str = "gametitle=t\n[Deluxe FP]\npatch=1,EE,00100000,word,00000001\n[Other]\npatch=1,EE,00100004,word,00000002\n";

/// P18: the library itself refuses the player's own profile, as a launch does.
#[test]
fn p18_the_players_own_profile_is_refused_by_the_library() {
    let t = tempfile::tempdir().unwrap();
    let live = t.path().join("config").join("PenguinScreen2");
    std::fs::create_dir_all(live.join("inis")).unwrap();
    std::fs::write(live.join("inis/PenguinScreen2.ini"), "[UI]\nSettingsVersion = 1\n").unwrap();
    let src = t.path().join("release");
    let c = put(&src.join(ROSTER), &card(1));
    let p = put(&src.join("d.pnach"), PN.as_bytes());
    crate::session::set_live_profiles_for_test(Some(vec![live.clone()]));
    let r = install_in(&Request {
        emu_root: live.clone(),
        serial: SERIAL.into(),
        crc: Some(CRC.into()),
        version: "0.6.1".into(),
        pnach: vec![p],
        card: Some((c, None)),
        use_ejected_slot: false,
    });
    crate::session::set_live_profiles_for_test(None);
    assert_eq!(r.err().map(|e| e.player_message().to_string()).as_deref(), Some(crate::session::USER_DIR_IS_YOUR_OWN_PROFILE));
    assert_eq!(std::fs::read_to_string(live.join("inis/PenguinScreen2.ini")).unwrap(), "[UI]\nSettingsVersion = 1\n");
    for d in ["cheats", "gamesettings", "memcards"] {
        assert!(!live.join(d).exists(), "{d} was created in the player's own profile");
    }
    assert!(!live.join("inis").join(RECORD_FILE).exists());
}

/// P1: a pnach installed by hand with a group off: the launcher's install of
/// the same bytes turns nothing on.
#[test]
fn p1_a_hand_installed_set_keeps_its_groups_as_the_player_left_them() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    put(&x.emu.join(format!("cheats/{SERIAL}_{CRC}.pnach")), PN.as_bytes());
    put(&gs_path(&x), b"[EmuCore]\nEnableCheats = true\n\n[Cheats]\nEnable = Other\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    let r = install_in(&rq(&x, vec![p], None));
    assert!(!enables(&x).contains(&"Deluxe FP".to_string()), "P1: {}", message(&r));
    assert_eq!(gs(&x), "[EmuCore]\nEnableCheats = true\n\n[Cheats]\nEnable = Other\n");
}

/// P2: an unreadable record is never taken for a first install, and never
/// replaced.
#[test]
fn p2_a_corrupt_record_never_reseeds_and_is_kept() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    install_in(&rq(&x, vec![p.clone()], None)).unwrap();
    std::fs::write(gs_path(&x), gs(&x).replace("Enable = Deluxe FP\n", "")).unwrap();
    let rec = x.emu.join("inis").join(RECORD_FILE);
    std::fs::write(&rec, b"{\"pnach\": [ {\"file\": ").unwrap();
    let r = install_in(&rq(&x, vec![p], None));
    assert!(!enables(&x).contains(&"Deluxe FP".to_string()), "P2: {}", message(&r));
    assert_eq!(std::fs::read(&rec).unwrap(), b"{\"pnach\": [ {\"file\": ");
}

/// P2b: a deleted record with the files still there is not a first install.
#[test]
fn p2b_a_deleted_record_never_reseeds() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    install_in(&rq(&x, vec![p.clone()], None)).unwrap();
    std::fs::write(gs_path(&x), gs(&x).replace("Enable = Deluxe FP\n", "")).unwrap();
    std::fs::remove_file(x.emu.join("inis").join(RECORD_FILE)).unwrap();
    let r = install_in(&rq(&x, vec![p], None));
    assert!(!enables(&x).contains(&"Deluxe FP".to_string()), "P2b: {}", message(&r));
}

/// P2 control: the record intact, the group stays off.
#[test]
fn p2_control_an_intact_record_keeps_a_group_off() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    install_in(&rq(&x, vec![p.clone()], None)).unwrap();
    std::fs::write(gs_path(&x), gs(&x).replace("Enable = Deluxe FP\n", "")).unwrap();
    install_in(&rq(&x, vec![p], None)).unwrap();
    assert_eq!(enables(&x), ["Other"]);
}

/// P3: the player set this game's cheats back to "use global": a second
/// install does not turn them on again.
#[test]
fn p3_enablecheats_is_seeded_only_on_the_first_install() {
    let x = f("[UI]\nSettingsVersion = 1\n\n[EmuCore]\nEnableCheats = false\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    install_in(&rq(&x, vec![p.clone()], None)).unwrap();
    assert!(gs(&x).contains("EnableCheats = true"), "the first install seeds it");
    std::fs::write(gs_path(&x), gs(&x).replace("EnableCheats = true\n", "")).unwrap();
    let r = install_in(&rq(&x, vec![p], None));
    assert!(!gs(&x).contains("EnableCheats"), "P3: {}", message(&r));
}

/// P4: `[name] // note`: the emulator keeps the space before the comment, so
/// the header is malformed to it. The launcher reads it the same way and
/// refuses the set, with nothing written.
#[test]
fn p4_a_header_with_a_trailing_comment_is_read_as_the_emulator_reads_it() {
    let t = "gametitle=t\n[Deluxe FP] // first person\npatch=1,EE,00100000,word,00000001\n";
    assert!(has_unlabelled_patch(t), "the emulator runs these commands by themselves");
    assert!(group_names(t).is_empty(), "the emulator sees no group here");
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("d.pnach"), t.as_bytes());
    let r = install_in(&rq(&x, vec![p], None));
    assert!(r.is_err(), "P4: {}", message(&r));
    assert!(!x.emu.join("cheats").exists() && !gs_path(&x).exists());
}

/// P4b: a non-breaking space after the bracket is not whitespace to the emulator.
#[test]
fn p4b_a_header_padded_with_a_non_breaking_space_is_refused() {
    let t = "gametitle=t\n[Deluxe FP]\u{a0}\npatch=1,EE,00100000,word,00000001\n";
    assert!(has_unlabelled_patch(t));
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("d.pnach"), t.as_bytes());
    let r = install_in(&rq(&x, vec![p], None));
    assert!(r.is_err(), "P4b: {}", message(&r));
    assert!(!x.emu.join("cheats").exists());
}

/// P4c: `[ name ]`: the emulator's group name keeps the spaces, the settings
/// reader trims the Enable value, so no Enable line can name it.
#[test]
fn p4c_a_header_with_spaces_inside_the_brackets_is_refused() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let p = put(&x.src.join("d.pnach"), b"[ Deluxe FP ]\npatch=1,EE,00100000,word,00000001\n");
    let r = install_in(&rq(&x, vec![p], None));
    assert!(r.is_err(), "P4c: {}", message(&r));
    assert!(!x.emu.join("cheats").exists() && !gs_path(&x).exists());
}

/// P5: a slot the player turned off is not free.
#[test]
fn p5_a_slot_turned_off_is_not_free() {
    let x = f("[UI]\nSettingsVersion = 1\n\n[MemoryCards]\nSlot1_Enable = false\nSlot1_Filename = Mcd001.ps2\nSlot2_Enable = true\nSlot2_Filename = Mcd002.ps2\n");
    put(&x.emu.join("memcards/Mcd002.ps2"), &card(9));
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    let s = ini(&x);
    assert!(s.contains("Slot1_Enable = false"), "P5: {}", message(&r));
    assert!(r.is_err());
    assert_eq!(message(&r), SLOT_1_TURNED_OFF, "the refusal names the slot");
    assert!(!x.emu.join("memcards").join(ROSTER).exists());
}

/// P5b: a slot naming the player's own card that is missing now (a folder not
/// mounted) is not free.
#[test]
fn p5b_a_slot_naming_a_missing_card_is_not_free() {
    let x = f("[UI]\nSettingsVersion = 1\n\n[MemoryCards]\nSlot1_Enable = true\nSlot1_Filename = MyFranchise.ps2\nSlot2_Enable = true\nSlot2_Filename = Mcd002.ps2\n");
    put(&x.emu.join("memcards/Mcd002.ps2"), &card(9));
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    assert!(ini(&x).contains("Slot1_Filename = MyFranchise.ps2"), "P5b: {}", message(&r));
    assert!(r.is_err());
    assert_eq!(message(&r), SLOT_1_CARD_MISSING, "the refusal names the slot");
}

/// P6: the other slot already names the card's file: the card goes there,
/// and the two slots never name one file.
#[test]
fn p6_the_card_goes_into_the_slot_already_naming_it() {
    let x = f(&format!("[UI]\nSettingsVersion = 1\n\n[MemoryCards]\nSlot1_Enable = true\nSlot1_Filename = Mcd001.ps2\nSlot2_Enable = true\nSlot2_Filename = {ROSTER}\n"));
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    let s = ini(&x);
    assert_ne!(slot(&s, 1), slot(&s, 2), "P6: {}", message(&r));
    assert!(matches!(r.as_ref().map(|rep| rep.card.clone()), Ok(Some(CardOutcome::Installed { slot: 2, .. }))), "{}", message(&r));
    assert_eq!(std::fs::read(x.emu.join("memcards").join(ROSTER)).unwrap(), card(1));
}

/// P6b: a card named like the other slot's default takes that slot.
#[test]
fn p6b_a_card_named_like_the_other_slots_default_never_doubles_a_slot() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let c = put(&x.src.join("Mcd002.ps2"), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    let s = ini(&x);
    assert_ne!(slot(&s, 1), slot(&s, 2), "P6b: {}", message(&r));
    assert!(matches!(r.as_ref().map(|rep| rep.card.clone()), Ok(Some(CardOutcome::Installed { slot: 2, .. }))), "{}", message(&r));
}

/// P7: section and key names in another case are the same keys to the
/// emulator's settings reader.
#[test]
fn p7_keys_are_matched_without_regard_to_case() {
    let original = "[UI]\nSettingsVersion = 1\n\n[memorycards]\nslot1_filename = Mine.ps2\nslot2_filename = Mine2.ps2\n";
    let x = f(original);
    put(&x.emu.join("memcards/Mine.ps2"), &card(7));
    put(&x.emu.join("memcards/Mine2.ps2"), &card(8));
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    assert!(r.is_err(), "P7: {}", message(&r));
    assert_eq!(ini(&x), original);
}

/// P10: this version's own settings choose the card in slot 1: the launcher
/// never reports the roster card in a slot the game does not read it from.
#[test]
fn p10_a_per_game_card_is_taken_into_account() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    put(&x.emu.join("memcards/Mcd002.ps2"), &card(9));
    put(&x.emu.join("memcards/MyFranchise.ps2"), &card(5));
    put(&gs_path(&x), b"[MemoryCards]\nSlot1_Filename = MyFranchise.ps2\n");
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    let game_slot1 = IniDocument::parse(&gs(&x)).get("MemoryCards", "Slot1_Filename").map(|v| v.trim().to_string());
    assert!(
        !(r.as_ref().map(|rep| matches!(rep.card, Some(CardOutcome::Installed { slot: 1, .. }))).unwrap_or(false)
            && game_slot1.as_deref() != Some(ROSTER)),
        "P10: {}",
        message(&r)
    );
    assert!(r.is_err(), "both slots hold a card for this game: {}", message(&r));
    assert_eq!(ini(&x), "[UI]\nSettingsVersion = 1\n");
}

/// P11: a new set for the same CRC: the launcher's own earlier file it no
/// longer ships goes, with the Enable name it added.
#[test]
fn p11_a_reinstall_removes_the_launchers_own_earlier_files_of_that_crc() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    let a = put(&x.src.join("v1/deluxe.pnach"), b"[Old FP]\npatch=1,EE,00100000,word,00000001\n");
    install_in(&rq(&x, vec![a], None)).unwrap();
    let b1 = put(&x.src.join("v2/fp.pnach"), b"[New FP]\npatch=1,EE,00100000,word,00000002\n");
    let b2 = put(&x.src.join("v2/hud.pnach"), b"[HUD]\npatch=1,EE,00100008,word,00000003\n");
    let r = install_in(&rq(&x, vec![b1, b2], None));
    let mut listing: Vec<String> =
        std::fs::read_dir(x.emu.join("cheats")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    listing.sort();
    let pattern = format!("{SERIAL}_{CRC}");
    let loaded: Vec<&String> = listing.iter().filter(|n| n.starts_with(&pattern) && n.ends_with(".pnach")).collect();
    assert_eq!(loaded.len(), 2, "P11: {listing:?} {}", message(&r));
    assert!(!enables(&x).contains(&"Old FP".to_string()), "P11: {:?}", enables(&x));
}

/// P12: a game settings file that cannot be read is found before anything
/// is written.
#[test]
fn p12_every_decision_comes_before_the_first_write() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    put(&gs_path(&x), b"[Cheats]\nEnable = Caf\xe9\n");
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![p], Some((c, None))));
    let pn = x.emu.join(format!("cheats/{SERIAL}_{CRC}.pnach")).exists();
    assert!(!(r.is_err() && pn), "P12: a failed install left a cheat file written");
    assert!(r.is_err());
    assert!(!x.emu.join("memcards").join(ROSTER).exists());
    assert!(!x.emu.join("inis").join(RECORD_FILE).exists());
}

/// P13: an install that failed half way recorded what it wrote, so the retry
/// does not turn back on what the player turned off in between.
///
/// Unix only: it makes the failure with a read-only folder mode
/// (`PermissionsExt::from_mode`), which Windows does not have. A Windows
/// version would need another way to make the write fail.
#[cfg(unix)]
#[test]
fn p13_a_failed_install_records_what_it_wrote() {
    use std::os::unix::fs::PermissionsExt;
    let x = f("[UI]\nSettingsVersion = 1\n");
    let mc = x.emu.join("memcards");
    std::fs::create_dir_all(&mc).unwrap();
    std::fs::set_permissions(&mc, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(mc.join("probe"), b"x").is_ok() {
        // Run as a user who may write anywhere: the failure cannot be made.
        let _ = std::fs::remove_file(mc.join("probe"));
        std::fs::set_permissions(&mc, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("P13 skipped: this user can write a read-only folder");
        return;
    }
    let p = put(&x.src.join("deluxe.pnach"), PN.as_bytes());
    let c = put(&x.src.join(ROSTER), &card(1));
    let r1 = install_in(&rq(&x, vec![p.clone()], Some((c.clone(), None))));
    if gs_path(&x).exists() {
        std::fs::write(gs_path(&x), gs(&x).replace("Enable = Deluxe FP\n", "")).unwrap();
    }
    std::fs::set_permissions(&mc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r2 = install_in(&rq(&x, vec![p], Some((c, None))));
    assert!(
        !(r1.is_err() && enables(&x).contains(&"Deluxe FP".to_string())),
        "P13: {} / {}",
        message(&r1),
        message(&r2)
    );
}

/// P15: the release's card already there, same bytes, in no slot: the
/// sentence never calls it someone else's card.
#[test]
fn p15_the_releases_own_card_unmounted_gets_a_true_sentence() {
    let x = f("[UI]\nSettingsVersion = 1\n");
    put(&x.emu.join("memcards").join(ROSTER), &card(1));
    let c = put(&x.src.join(ROSTER), &card(1));
    let r = install_in(&rq(&x, vec![], Some((c, None))));
    assert_eq!(std::fs::read(x.emu.join("memcards").join(ROSTER)).unwrap(), card(1));
    assert!(!message(&r).contains("it is not the release's card"), "P15: {}", message(&r));
    assert_eq!(ini(&x), "[UI]\nSettingsVersion = 1\n");
}

/// P16: a `.ps2` asset with no name before the extension is not a card, and a
/// file with no published SHA-256 is not called a changed file.
#[test]
fn p16_release_files_with_no_name_or_no_checksum() {
    let good = "\"digest\":\"sha256:b4c113fa45b610871b647ea852a2ffca3be80190ba1e890932022f1cdab415be\"";
    let only_ext = format!("{{\"assets\":[{{\"name\":\".ps2\",\"size\":1,{good},\"browser_download_url\":\"u\"}}]}}");
    assert_eq!(release_files(only_ext.as_bytes()).unwrap(), Vec::new(), "P16: a .ps2 with an empty name was kept");
    let no_digest = "{\"assets\":[{\"name\":\"c.ps2\",\"size\":1,\"digest\":null,\"browser_download_url\":\"u\"}]}";
    let e = release_files(no_digest.as_bytes()).unwrap_err();
    assert_ne!(e.player_message(), RELEASE_FILE_CHANGED, "P16: a missing checksum is not a changed file");
}
