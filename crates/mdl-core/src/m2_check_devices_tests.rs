//! The findings of an independent review of the M2 build about device listings, one
//! test or more each.
//!
//! Every test here failed on the M2 build and passes after its fix. The
//! expected values come from the source of SDL 3.4.12 (the release the
//! PenguinScreen2 builds pin), never from the launcher. The inputs are
//! crafted kernel device listings.

use crate::devices::sdl::{view_from, Source, View};

// ---------------------------------------------------------------------------
// Device listings
// ---------------------------------------------------------------------------

/// One gamepad block as `/proc/bus/input/devices` prints it.
fn pad_block(name: &str, vid: &str, pid: &str, sysfs: &str, handlers: &str) -> String {
    format!(
        "I: Bus=0003 Vendor={vid} Product={pid} Version=0114\n\
N: Name=\"{name}\"\n\
P: Phys=usb-x/input0\n\
S: Sysfs={sysfs}\n\
U: Uniq=\n\
H: Handlers={handlers}\n\
B: PROP=0\n\
B: EV=20000b\n\
B: KEY=7cdb000000000000 0 0 0 0\n\
B: ABS=3003f\n\
B: FF=107030000 0\n\n"
    )
}

/// A flight stick: joystick buttons, no `BTN_GAMEPAD`.
fn stick_block(sysfs: &str, handlers: &str) -> String {
    format!(
        "I: Bus=0003 Vendor=044f Product=b10a Version=0100\n\
N: Name=\"Thrustmaster T.16000M\"\n\
S: Sysfs={sysfs}\n\
H: Handlers={handlers}\n\
B: PROP=0\n\
B: EV=1b\n\
B: KEY=ffff00000000 0 0 0 0\n\
B: ABS=30027\n\n"
    )
}

fn none(_: &str) -> Option<String> {
    None
}

fn view_env(text: &str, env: &dyn Fn(&str) -> Option<String>) -> View {
    view_from(text, &|_| true, env, Source::Kernel)
}

fn names(v: &View) -> Vec<(String, u32)> {
    v.pads.iter().map(|p| (p.name.clone(), p.number)).collect()
}

fn usb(port: &str, input: u32) -> String {
    format!("/devices/pci0000:00/0000:00:14.0/usb1/1-{port}/1-{port}:1.0/input/input{input}")
}

/// F1. SDL_sysjoystick.c `LINUX_JoystickInit` scans `/dev/input` itself before
/// it turns to udev ("Manually scan first, since we sort by device number and
/// udev doesn't"), and `sort_entries` orders the event nodes by their `jsN`
/// index when both have one. Pad B is js0 but has the later `/sys` path.
#[test]
fn f1_order_follows_the_js_index_not_the_sys_path() {
    let a = pad_block("Pad A", "045e", "028e", &usb("1", 20), "event20 js1");
    let b = pad_block("Pad B", "045e", "028e", &usb("2", 10), "event10 js0");
    let v = view_env(&format!("{a}{b}"), &none);
    assert_eq!(names(&v), vec![("Pad B".into(), 0), ("Pad A".into(), 1)]);
}

/// F1. Without `jsN` nodes (joydev not loaded) `sort_entries` compares the
/// event numbers as numbers: event9 before event10 before event11.
#[test]
fn f1_without_js_nodes_event_numbers_compare_as_numbers() {
    let p11 = pad_block("P-ev11", "045e", "028e", &usb("1", 1), "event11");
    let p9 = pad_block("P-ev9", "045e", "028e", &usb("3", 2), "event9");
    let p10 = pad_block("P-ev10", "045e", "028e", &usb("2", 3), "event10");
    let v = view_env(&format!("{p11}{p9}{p10}"), &none);
    let got: Vec<&str> = v.pads.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(got, vec!["P-ev9", "P-ev10", "P-ev11"]);
}

/// F1. `sort_entries`: a node with a `jsN` index sorts before one without,
/// whatever their event numbers.
#[test]
fn f1_a_node_with_a_js_index_comes_before_one_without() {
    let plain = pad_block("No js", "045e", "028e", &usb("1", 1), "event3");
    let js = pad_block("With js", "045e", "028e", &usb("2", 2), "event30 js4");
    let v = view_env(&format!("{plain}{js}"), &none);
    let got: Vec<&str> = v.pads.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(got, vec!["With js", "No js"]);
}

/// F1. Probe D10: a flight stick that is js0 with a later `/sys` path, and a
/// gamepad that is js1. SDL announces the stick first, PenguinScreen2 gives it
/// SDL-0, and the gamepad is SDL-1.
#[test]
fn f1_a_joystick_first_by_js_index_takes_sdl_0() {
    let stick = stick_block("/devices/pci0000:00/x/usb1/1-9/1-9:1.0/0003:044F:B10A.0001/input/input2", "event2 js0");
    let pad = pad_block("Real Pad", "045e", "028e", &usb("2", 5), "event5 js1");
    let v = view_env(&format!("{pad}{stick}"), &none);
    let gamepad = v.pads.iter().find(|p| p.recognised).unwrap();
    assert_eq!(gamepad.number, 1);
}

fn steam(name: &str, ev: u32, js: u32) -> String {
    pad_block(name, "28de", "11ff", &format!("/devices/virtual/input/input{ev}"), &format!("event{ev} js{js}"))
}

fn allow(value: &'static str) -> impl Fn(&str) -> Option<String> {
    move |k: &str| (k == "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD").then(|| value.to_string())
}

/// F2. When Steam's virtual pads are allowed, `LINUX_ScanSteamVirtualGamepads`
/// adds them first, sorted by the slot in their name ("... pad N",
/// `GetSteamVirtualGamepadSlot`), and `SDL_PrivateJoystickAdded` gives each
/// the slot as its player index. The real pad gets the lowest index left.
#[test]
fn f2_steam_pads_come_first_by_slot_and_keep_their_slot_number() {
    let real = pad_block("Real Pad", "045e", "028e", &usb("1", 5), "event5 js0");
    let text = format!("{real}{}{}", steam("Microsoft X-Box 360 pad 1", 41, 2), steam("Microsoft X-Box 360 pad 0", 40, 1));
    let v = view_env(&text, &allow("1"));
    assert_eq!(
        names(&v),
        vec![
            ("Microsoft X-Box 360 pad 0".into(), 0),
            ("Microsoft X-Box 360 pad 1".into(), 1),
            ("Real Pad".into(), 2),
        ]
    );
}

/// F2. A Steam pad in slot 1 alone holds player index 1, so the real pad
/// announced after it takes 0 (`SDL_FindFreePlayerIndex`).
#[test]
fn f2_a_steam_slot_leaves_the_lower_numbers_to_the_others() {
    // A virtual pad whose /sys path sorts after the Steam pad's, so neither
    // the path order nor the js order gives the Steam pad its slot.
    let real = pad_block("Real Pad", "045e", "028e", "/devices/virtual/input/input50", "event50 js0");
    let v = view_env(&format!("{real}{}", steam("Microsoft X-Box 360 pad 1", 40, 1)), &allow("1"));
    let mut got = names(&v);
    got.sort_by_key(|(_, n)| *n);
    assert_eq!(got, vec![("Real Pad".into(), 0), ("Microsoft X-Box 360 pad 1".into(), 1)]);
}

/// F3. SDL_gamepad.c reads the allow setting with `SDL_GetStringBoolean`
/// (SDL_hints.c): unset or empty is false, a value starting with '0' or equal
/// to "false" in any case is false, and anything else is true, "no" and "off"
/// included. There is no trimming.
#[test]
fn f3_the_allow_setting_is_read_as_sdl_reads_a_boolean() {
    let pad = steam("Microsoft X-Box 360 pad 0", 40, 1);
    let opened = |value: &'static str| view_env(&pad, &allow(value)).pads.len() == 1;
    for value in ["1", "yes", "no", "off", "true", " 0", "x"] {
        assert!(opened(value), "SDL opens the Steam pad when the setting is {value:?}");
    }
    for value in ["", "0", "00", "0yes", "false", "FALSE", "False"] {
        assert!(!opened(value), "SDL ignores the Steam pad when the setting is {value:?}");
    }
}

/// F4. SDL_joystick.c `initial_blacklist_devices`: the PDP REALMz Switch pad
/// (0e6f:018a) is never opened, so the real pad behind it is SDL-0.
#[test]
fn f4_sdls_built_in_blacklist_is_applied() {
    let pdp = pad_block("PDP REALMz Wireless Controller", "0e6f", "018a", &usb("1", 4), "event4 js0");
    let real = pad_block("Real Pad", "045e", "028e", &usb("2", 5), "event5 js1");
    let v = view_env(&format!("{pdp}{real}"), &none);
    assert_eq!(names(&v), vec![("Real Pad".into(), 0)]);
    // ..._EXCLUDED takes an entry off the list (SDL_VIDPIDInList checks the
    // excluded entries first).
    let exclude = |k: &str| (k == "SDL_JOYSTICK_BLACKLIST_DEVICES_EXCLUDED").then(|| "0x0e6f/0x018a".to_string());
    assert_eq!(view_env(&format!("{pdp}{real}"), &exclude).pads.len(), 2);
}

/// F4. The ROG gamepad mice (SDL_joystick.c `initial_rog_gamepad_mice`) are
/// ignored unless `SDL_JOYSTICK_ROG_CHAKRAM` is true.
#[test]
fn f4_rog_gamepad_mice_are_ignored_unless_asked_for() {
    let rog = pad_block("ASUSTeK ROG CHAKRAM", "0b05", "18e3", &usb("1", 4), "event4 js0");
    assert!(view_env(&rog, &none).pads.is_empty());
    let on = |k: &str| (k == "SDL_JOYSTICK_ROG_CHAKRAM").then(|| "1".to_string());
    assert_eq!(view_env(&rog, &on).pads.len(), 1);
}

/// F4. Probe D8: the forms of the ignore settings that SDL reads
/// (`SDL_LoadVIDPIDListFromHint`): a list in a file named after '@', a
/// number wider than 16 bits truncated by `(Uint16)SDL_strtol`, and
/// `SDL_JOYSTICK_BLACKLIST_DEVICES`.
#[test]
fn f4_every_form_of_the_ignore_settings_is_read() {
    let pad = pad_block("Real Pad", "045e", "028e", &usb("1", 5), "event5 js0");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ignore.txt");
    std::fs::write(&file, "0x045e/0x028e\n").unwrap();
    let at = format!("@{}", file.display());
    let env_at = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| at.clone());
    assert_eq!(view_env(&pad, &env_at).pads.len(), 0, "@file");
    let env_big = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| "0x1045e/0x028e".to_string());
    assert_eq!(view_env(&pad, &env_big).pads.len(), 0, "a number wider than 16 bits");
    let env_bl = |k: &str| (k == "SDL_JOYSTICK_BLACKLIST_DEVICES").then(|| "0x045e/0x028e".to_string());
    assert_eq!(view_env(&pad, &env_bl).pads.len(), 0, "SDL_JOYSTICK_BLACKLIST_DEVICES");
    // The controls the M2 build already passed.
    let env_up = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| "0x1234/0x5678, 0x045E/0x028E".to_string());
    assert_eq!(view_env(&pad, &env_up).pads.len(), 0, "upper case");
    let env_e = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT").then(String::new);
    assert_eq!(view_env(&pad, &env_e).pads.len(), 1, "an empty except list");
    // A file that cannot be read is no list (SDL_LoadFile fails, nothing added).
    let missing = format!("@{}", dir.path().join("absent.txt").display());
    let env_missing = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| missing.clone());
    assert_eq!(view_env(&pad, &env_missing).pads.len(), 1, "@ a missing file");
}

/// F5. SDL_utils.c `SDL_CreateDeviceName` tidies the kernel's name before
/// `SDL_ShouldIgnoreJoystick` sees it: trailing spaces go, so
/// "Generic Touchpad " ends with " Touchpad" and is ignored.
#[test]
fn f5_trailing_spaces_are_trimmed_before_the_name_list() {
    let t = pad_block("Generic Touchpad ", "1111", "2222", &usb("1", 5), "event5 js0");
    assert!(view_env(&t, &none).pads.is_empty());
}

/// F5. The manufacturer replacements run before the name list too:
/// "Unknown " is dropped, so "Unknown Mouse Pad" begins with "Mouse ".
#[test]
fn f5_manufacturer_replacements_run_before_the_name_list() {
    let m = pad_block("Unknown Mouse Pad", "1111", "2222", &usb("1", 5), "event5 js0");
    assert!(view_env(&m, &none).pads.is_empty());
}

/// F5. The name the launcher reports is SDL's: double spaces collapsed, a
/// known manufacturer shortened, a repeated manufacturer dropped.
#[test]
fn f5_the_reported_name_is_sdls_tidied_name() {
    let text = format!(
        "{}{}{}",
        pad_block("HORI CO.,LTD.  Fighting  Commander", "0f0d", "0001", &usb("1", 1), "event1 js0"),
        pad_block("Razer Razer Raiju", "1532", "1000", &usb("2", 2), "event2 js1"),
        pad_block("  Leading Pad", "1111", "2223", &usb("3", 3), "event3 js2"),
    );
    let got: Vec<String> = view_env(&text, &none).pads.into_iter().map(|p| p.name).collect();
    assert_eq!(got, vec!["HORI Fighting Commander", "Razer Raiju", "Leading Pad"]);
}
