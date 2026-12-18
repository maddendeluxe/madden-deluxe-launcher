//! Press-to-bind: a launch uses the table the player saved
//! for a device, under that device's identity and today's SDL number, and
//! never writes it over a port the player set in PenguinScreen2.
//!
//! These go through `Session::prepare` with a device listing and a
//! `launcher-bindings.json` written by hand, so they run unchanged against a
//! build without press-to-bind: there the saved table is ignored and they
//! fail. The unit rules (SDL's numbering, the gamepad names, the release
//! rule, the identity) are in `controller/bind.rs`.

use std::path::{Path, PathBuf};

use crate::controller::ps2::{Record, RECORD_FILE};
use crate::ini::IniDocument;

const SAVED: &str = "launcher-bindings.json";

struct Listing;
impl Listing {
    fn set(text: String) -> Listing {
        crate::devices::sdl::set_listing_for_test(Some(text));
        Listing
    }
}
impl Drop for Listing {
    fn drop(&mut self) {
        crate::devices::sdl::set_listing_for_test(None);
    }
}

/// A stick with joystick buttons (BTN_TRIGGER..) and no BTN_GAMEPAD: SDL
/// opens it as a plain joystick, and the launcher has no layout for it.
fn stick(uniq: &str, handlers: &str) -> String {
    format!(
        "I: Bus=0003 Vendor=1234 Product=5678 Version=0001\n\
N: Name=\"Lane Test Stick\"\n\
S: Sysfs=/devices/virtual/input/input90\n\
U: Uniq={uniq}\n\
H: Handlers={handlers}\n\
B: PROP=0\n\
B: EV=b\n\
B: KEY=ff00000000 0 0 0 0\n\
B: ABS=3\n\n"
    )
}

fn xbox(handlers: &str) -> String {
    format!(
        "I: Bus=0003 Vendor=045e Product=028e Version=0114\n\
N: Name=\"Xbox Pad\"\n\
S: Sysfs=/devices/pci0000:00/x/usb1/1-1/1-1:1.0/input/input1\n\
U: Uniq=\n\
H: Handlers={handlers}\n\
B: PROP=0\n\
B: EV=20000b\n\
B: KEY=7cdb000000000000 0 0 0 0\n\
B: ABS=3003f\n\n"
    )
}

/// A saved file with one table, as the launcher writes it.
fn saved_json(identity: &str, gamepad: bool, keys: &[(&str, &str)]) -> String {
    let keys: Vec<String> = keys.iter().map(|(k, v)| format!("[\"{k}\", \"{v}\"]")).collect();
    format!(
        "{{\"devices\": {{\"{identity}\": {{\"name\": \"x\", \"gamepad\": {gamepad}, \"keys\": [{}]}}}}}}\n",
        keys.join(", ")
    )
}

const STICK_ID: &str = "1234:5678:Lane Test Stick:";

fn prepare(root: &Path, user: &Path) -> crate::session::WrittenConfig {
    use crate::runtime::GameBuild;
    let runtime = root.join("PenguinScreen2-test.AppImage");
    std::fs::write(&runtime, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&runtime, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let bios = root.join("bios");
    std::fs::create_dir_all(&bios).unwrap();
    let req = crate::session::LaunchRequest {
        runtime_exe: runtime,
        game_path: PathBuf::from("/g/x.iso"),
        fullscreen: false,
        build: GameBuild::Offline,
        mods_disabled: false,
        user_dir: Some(user.to_path_buf()),
        profile: &crate::game_profile::MADDEN09,
        bios_dir: Some(bios),
    };
    crate::session::Session::prepare(&crate::platform::imp::platform(), &req).unwrap()
}

fn setup(ini: Option<&str>, saved: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("user");
    let inis = user.join("PenguinScreen2").join("inis");
    std::fs::create_dir_all(&inis).unwrap();
    if let Some(text) = ini {
        std::fs::write(inis.join("PenguinScreen2.ini"), text).unwrap();
    }
    std::fs::write(inis.join(SAVED), saved).unwrap();
    (dir, user, inis)
}

fn read(inis: &Path) -> IniDocument {
    IniDocument::parse(&std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap())
}

/// A joystick SDL has no layout for is bound from its saved table, with the
/// launcher's record of it, and is no longer named as unbindable.
#[test]
fn a_launch_binds_an_unrecognised_stick_from_its_saved_table() {
    let (dir, user, inis) = setup(None, &saved_json(STICK_ID, false, &[("Cross", "JoyButton2"), ("LUp", "-JoyAxis1")]));
    let _l = Listing::set(stick("", "event21 js0"));
    let w = prepare(dir.path(), &user);
    let doc = read(&inis);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/JoyButton2"));
    assert_eq!(doc.get("Pad1", "LUp"), Some("SDL-0/-JoyAxis1"));
    assert_eq!(doc.get("Pad1", "Circle"), Some(""), "a control not saved is written unbound");
    assert_eq!(Record::load(&inis.join(RECORD_FILE)).ports.get(&1).map(|r| r.device.as_str()), Some("SDL-0"));
    assert!(!w.no_controller);
    assert!(!w.pad_notes.iter().any(|n| n.contains("no layout")), "{:?}", w.pad_notes);
    for n in &w.pad_notes {
        crate::player_sentence::assert_player_safe(n);
    }
}

/// The same stick behind a gamepad has another SDL number today; its table
/// follows it with that number.
#[test]
fn a_saved_table_takes_the_pads_number_of_the_day() {
    let (dir, user, inis) = setup(None, &saved_json(STICK_ID, false, &[("Cross", "JoyButton2")]));
    let _l = Listing::set(format!("{}{}", xbox("event1 js0"), stick("", "event21 js1")));
    prepare(dir.path(), &user);
    let doc = read(&inis);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    assert_eq!(doc.get("Pad2", "Cross"), Some("SDL-1/JoyButton2"));
}

/// A port the player set in PenguinScreen2 is kept, and the saved table that
/// was not used is named.
#[test]
fn a_saved_table_never_overwrites_a_port_set_in_penguinscreen2() {
    let ini = "[Pad1]\nType = DualShock2\nCross = SDL-0/JoyButton5\n";
    let (dir, user, inis) = setup(Some(ini), &saved_json(STICK_ID, false, &[("Cross", "JoyButton2")]));
    let _l = Listing::set(stick("", "event21 js0"));
    let w = prepare(dir.path(), &user);
    let doc = read(&inis);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/JoyButton5"));
    assert!(w.pad_notes.iter().any(|n| n.starts_with("Port 1 keeps")), "{:?}", w.pad_notes);
    assert!(
        w.pad_notes.iter().any(|n| n.starts_with("Your controls saved for \"Lane Test Stick\" were not used")),
        "{:?}",
        w.pad_notes
    );
    // The launcher's own sentence (the "keeps" note quotes a binding, with
    // its slash, on purpose).
    for n in w.pad_notes.iter().filter(|n| n.starts_with("Your controls")) {
        crate::player_sentence::assert_player_safe(n);
    }
}

/// A port the launcher wrote last time (the automatic table) takes the
/// gamepad's newly saved table; after the player edits it in PenguinScreen2
/// it is the player's again.
#[test]
fn a_launcher_port_takes_a_new_saved_table_and_a_player_edit_after_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("user");
    let inis = user.join("PenguinScreen2").join("inis");
    let _l = Listing::set(xbox("event1 js0"));
    prepare(dir.path(), &user);
    assert_eq!(read(&inis).get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    std::fs::write(inis.join(SAVED), saved_json("045e:028e:Xbox Pad:", true, &[("Cross", "FaceEast"), ("Circle", "FaceSouth")]))
        .unwrap();
    prepare(dir.path(), &user);
    let doc = read(&inis);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceEast"));
    assert_eq!(doc.get("Pad1", "Circle"), Some("SDL-0/FaceSouth"));
    // The player changes Cross in PenguinScreen2: kept from now on.
    let text = std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap().replace("SDL-0/FaceEast", "SDL-0/FaceWest");
    std::fs::write(inis.join("PenguinScreen2.ini"), &text).unwrap();
    prepare(dir.path(), &user);
    assert_eq!(std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap(), text);
}

/// Negative control for the identity: an identical stick with another unique
/// id does not get the table, and is still named as unbindable.
#[test]
fn another_device_of_the_same_model_does_not_take_the_table() {
    let (dir, user, inis) = setup(None, &saved_json(STICK_ID, false, &[("Cross", "JoyButton2")]));
    let _l = Listing::set(stick("aa:bb:cc:dd:ee:ff", "event21 js0"));
    let w = prepare(dir.path(), &user);
    assert_eq!(read(&inis).get("Pad1", "Cross"), None);
    assert!(w.pad_notes.iter().any(|n| n.contains("no layout")), "{:?}", w.pad_notes);
}
