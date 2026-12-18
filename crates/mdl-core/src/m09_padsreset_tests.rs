//! `mdlctl pads reset --port N`: a port the player cleared
//! in PenguinScreen2 goes back to the launcher, so the next launch fills it;
//! a port the player bound, and every other port, is left as it is.

use std::path::Path;

use crate::controller::ps2::{apply, plan_with_record, reset_in, Record, Reset, RECORD_FILE};
use crate::devices::sdl::{Pad, Source, View};
use crate::ini::IniDocument;

fn pad(number: u32, name: &str) -> Pad {
    Pad { number, name: name.into(), vendor: 0x045e, product: 0x028e, recognised: true, uniq: String::new(), event_node: None }
}

fn two_pads() -> View {
    View { pads: vec![pad(0, "Xbox 360 pad"), pad(1, "Second pad")], source: Source::Kernel }
}

/// An inis folder where one launch has written both ports and the record.
fn launched(dir: &Path) -> std::path::PathBuf {
    let inis = dir.join("inis");
    std::fs::create_dir_all(&inis).unwrap();
    let mut doc = IniDocument::parse("[UI]\nSettingsVersion = 1\n");
    let plan = plan_with_record(&two_pads(), &doc, &Record::default());
    apply(&mut doc, &plan);
    std::fs::write(inis.join("PenguinScreen2.ini"), doc.render()).unwrap();
    plan.record.save(&inis.join(RECORD_FILE)).unwrap();
    inis
}

/// Replace `[Pad<n>]`'s body with `body`, as the player does in PenguinScreen2.
fn edit_port(inis: &Path, n: u8, body: &str) {
    let path = inis.join("PenguinScreen2.ini");
    let text = std::fs::read_to_string(&path).unwrap();
    let head = format!("[Pad{n}]");
    let start = text.find(&head).unwrap();
    let end = text[start + 1..].find("\n[").map(|e| start + 1 + e + 1).unwrap_or(text.len());
    std::fs::write(&path, format!("{}{head}\n{body}\n{}", &text[..start], &text[end..])).unwrap();
}

fn next_plan(inis: &Path) -> crate::controller::ps2::Plan {
    let doc = IniDocument::parse(&std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap());
    plan_with_record(&two_pads(), &doc, &Record::load(&inis.join(RECORD_FILE)))
}

fn bytes(inis: &Path) -> (Vec<u8>, Vec<u8>) {
    (std::fs::read(inis.join("PenguinScreen2.ini")).unwrap(), std::fs::read(inis.join(RECORD_FILE)).unwrap())
}

/// A cleared port stays empty until it is reset; after the reset the next
/// plan fills it from the table, and port 2's record is untouched.
#[test]
fn reset_after_a_clear_lets_the_next_launch_fill_the_port() {
    let dir = tempfile::tempdir().unwrap();
    let inis = launched(dir.path());
    let before = Record::load(&inis.join(RECORD_FILE));
    edit_port(&inis, 1, "Type = DualShock2\nCross = ");
    assert!(!next_plan(&inis).pads.iter().any(|(n, _)| *n == 1), "cleared port is left empty");

    assert_eq!(reset_in(&inis, 1), Ok(Reset::Forgotten));
    let after = Record::load(&inis.join(RECORD_FILE));
    assert!(!after.ports.contains_key(&1));
    assert_eq!(after.ports.get(&2), before.ports.get(&2), "port 2's record is untouched");
    let plan = next_plan(&inis);
    assert!(plan.pads.iter().any(|(n, d)| *n == 1 && d.contains("SDL-0")), "{:?}", plan.pads);
    // And the launch writes the bindings back.
    let mut doc = IniDocument::parse(&std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap());
    apply(&mut doc, &plan);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
}

/// A port with controls the player set in PenguinScreen2 is refused with a
/// sentence naming PenguinScreen2's controller settings, and nothing changes.
#[test]
fn reset_on_a_player_bound_port_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let inis = launched(dir.path());
    edit_port(&inis, 2, "Type = DualShock2\nCross = Keyboard/Space");
    let before = bytes(&inis);
    let why = reset_in(&inis, 2).unwrap_err();
    assert!(why.contains("PenguinScreen2's controller settings"), "{why}");
    crate::player_sentence::assert_player_safe(&why);
    assert_eq!(bytes(&inis), before);
}

/// Resetting one port leaves a player-bound other port, and the files for it,
/// exactly as they were.
#[test]
fn reset_touches_only_the_named_port() {
    let dir = tempfile::tempdir().unwrap();
    let inis = launched(dir.path());
    edit_port(&inis, 1, "Type = DualShock2\nCross = ");
    edit_port(&inis, 2, "Type = DualShock2\nCross = Keyboard/Space");
    let ini_before = std::fs::read(inis.join("PenguinScreen2.ini")).unwrap();
    assert_eq!(reset_in(&inis, 1), Ok(Reset::Forgotten));
    assert_eq!(std::fs::read(inis.join("PenguinScreen2.ini")).unwrap(), ini_before, "the settings file is never written");
    assert!(Record::load(&inis.join(RECORD_FILE)).ports.contains_key(&2));
}

/// A port the launcher still owns, and a port never recorded, change nothing.
#[test]
fn reset_on_a_launcher_port_or_an_empty_one_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let inis = launched(dir.path());
    let before = bytes(&inis);
    assert_eq!(reset_in(&inis, 1), Ok(Reset::AlreadyLauncher));
    assert_eq!(bytes(&inis), before);

    let fresh = tempfile::tempdir().unwrap();
    let empty = fresh.path().join("inis");
    std::fs::create_dir_all(&empty).unwrap();
    assert_eq!(reset_in(&empty, 1), Ok(Reset::NothingToReset));
    assert!(!empty.join(RECORD_FILE).exists(), "no record is created");
}

/// An unknown port is refused and nothing changes.
#[test]
fn reset_refuses_an_unknown_port() {
    let dir = tempfile::tempdir().unwrap();
    let inis = launched(dir.path());
    let before = bytes(&inis);
    for port in [0u8, 3, 9] {
        let why = reset_in(&inis, port).unwrap_err();
        assert!(why.contains("does not exist"), "{why}");
        crate::player_sentence::assert_player_safe(&why);
    }
    assert_eq!(bytes(&inis), before);
}
