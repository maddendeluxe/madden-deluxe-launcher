//! The findings of an independent review of the M2 build that need the record of what the launcher
//! wrote (S7, and the probes S3, S12 and S13 that assumed the launcher could
//! tell its own ports without one) or the `[SDLHints]` section (F6). These use
//! calls the M2 build did not have, so they cannot run against it; the same
//! findings' tests that can are in `m2_check_tests.rs`.
//!
//! Expected values come from PenguinScreen2's own code: its settings reader
//! (`INISettingsInterface`: CSimpleIniA, case-insensitive, repeated keys
//! kept), `SDLInputSource::SetHints` (every `[SDLHints]` pair goes to
//! `SDL_SetHint`) and SDL 3.4.12's `SDL_GetHint` (the environment wins over a
//! hint set at normal priority).

use std::path::{Path, PathBuf};

use crate::controller::ps2::{
    apply, bindings, owner, plan_with_record, sdl_hints, Owner, Plan, Port, PortRecord, Record, RECORD_FILE,
};
use crate::devices::sdl::{view_from_hints, Hints, Pad, Source, View};
use crate::ini::IniDocument;

fn pad(number: u32, name: &str) -> Pad {
    Pad { number, name: name.into(), vendor: 0x045e, product: 0x028e, recognised: true, uniq: String::new(), event_node: None }
}

fn view(pads: Vec<Pad>) -> View {
    View { pads, source: Source::Kernel }
}

fn run(v: &View, text: &str, record: &Record) -> (IniDocument, Plan) {
    let mut doc = IniDocument::parse(text);
    let p = plan_with_record(v, &doc, record);
    apply(&mut doc, &p);
    (doc, p)
}

/// What PenguinScreen2's Automatic Mapping writes for `SDL-<n>`.
fn auto_map(section: &str, n: u32) -> String {
    let mut s = format!("[{section}]\nType = DualShock2\n");
    for (k, v) in bindings(n) {
        s.push_str(&format!("{k} = {v}\n"));
    }
    s
}

/// `text` with `line` added as a line of its own at the end.
fn add_line(text: &str, line: &str) -> String {
    let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    format!("{text}{sep}{line}\n")
}

const OTHER: &str = "; PenguinScreen2 settings\n[UI]\nSettingsVersion = 1\n\n";

/// S7, the way it happens: the launcher bound two pads and recorded it; the
/// player then swapped them with Automatic Mapping. Both ports now hold the
/// launcher's table for the other number, which is not what the record says,
/// so both are the player's, the swap survives, and the record lets them go.
#[test]
fn s7_a_swap_after_the_launcher_bound_both_ports_survives() {
    let two = view(vec![pad(0, "A"), pad(1, "B")]);
    let (first, wrote) = run(&two, OTHER, &Record::default());
    assert_eq!(first.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    assert_eq!(wrote.record.ports.len(), 2);
    let swapped = format!("{OTHER}{}\n{}", auto_map("Pad1", 1), auto_map("Pad2", 0));
    let doc = IniDocument::parse(&swapped);
    assert_eq!(owner(&Port::read(&doc, 1), wrote.record.ports.get(&1)), Owner::Player);
    let (after, p) = run(&two, &swapped, &wrote.record);
    assert_eq!(after.render(), swapped, "the swap was undone");
    assert!(p.record.ports.is_empty(), "{:?}", p.record);
    // The next launch with the new record leaves it too.
    let (again, _) = run(&two, &after.render(), &p.record);
    assert_eq!(again.render(), swapped);
}

/// Probe S3 with the record: ports the launcher wrote, pads now gone. Its
/// bindings go, port 2 is unplugged, port 1 stays a DualShock 2.
#[test]
fn s3_the_launchers_ports_are_cleared_when_their_pads_are_gone() {
    let (bound, wrote) = run(&view(vec![pad(0, "A"), pad(1, "B")]), OTHER, &Record::default());
    let (doc, p) = run(&view(vec![]), &bound.render(), &wrote.record);
    assert!(doc.render().starts_with(OTHER));
    assert_eq!(doc.get("Pad1", "Cross"), None);
    assert_eq!(doc.get("Pad2", "Cross"), None);
    assert_eq!(doc.get("Pad1", "Type"), Some("DualShock2"));
    assert_eq!(doc.get("Pad2", "Type"), Some("None"));
    assert!(p.notes.iter().any(|n| n.starts_with("Port 1 has no controller")));
    // Without the record those same ports are the player's and stay.
    let (kept, _) = run(&view(vec![]), &bound.render(), &Record::default());
    assert_eq!(kept.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
}

/// Probe S12 with the record: a launch that changes nothing writes nothing,
/// keeps the player's tuning keys, and keeps the same record.
#[test]
fn s12_a_launch_that_changes_nothing_writes_nothing() {
    let one = view(vec![pad(0, "X")]);
    let (bound, wrote) = run(&one, OTHER, &Record::default());
    let text = format!("{}Deadzone = 0.2\nLargeMotorScale = 0.5\n", bound.render());
    let mut doc = IniDocument::parse(&text);
    let p = plan_with_record(&one, &doc, &wrote.record);
    assert_eq!(apply(&mut doc, &p), 0);
    assert_eq!(doc.render(), text);
    assert_eq!(p.record, wrote.record);
}

/// Probe S13 with the record: the launcher's port 1 for SDL-0, and the only
/// pad is now SDL-1 (a joystick took SDL-0). Rebound to SDL-1; the player's
/// Deadzone stays.
#[test]
fn s13_a_launcher_port_follows_its_pads_new_number() {
    let (bound, wrote) = run(&view(vec![pad(0, "X")]), "", &Record::default());
    let text = add_line(&bound.render(), "Deadzone = 0.2");
    let v = View {
        pads: vec![Pad { number: 0, name: "stick".into(), vendor: 1, product: 2, recognised: false, uniq: String::new(), event_node: None }, pad(1, "X")],
        source: Source::Kernel,
    };
    let (doc, p) = run(&v, &text, &wrote.record);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-1/FaceSouth"));
    assert_eq!(doc.get("Pad1", "Deadzone"), Some("0.2"));
    assert_eq!(p.record.ports[&1].device, "SDL-1");
}

/// S10 with the record: a `Type = None` the launcher wrote is the launcher's,
/// so port 2 is bound again when its pad comes back; one the player wrote is
/// not (the M2-check test of the same finding).
#[test]
fn s10_only_the_launchers_own_none_is_rebound() {
    let (two, w2) = run(&view(vec![pad(0, "A"), pad(1, "B")]), OTHER, &Record::default());
    let (one, w1) = run(&view(vec![pad(0, "A")]), &two.render(), &w2.record);
    assert_eq!(one.get("Pad2", "Type"), Some("None"));
    let (back, _) = run(&view(vec![pad(0, "A"), pad(1, "B")]), &one.render(), &w1.record);
    assert_eq!(back.get("Pad2", "Cross"), Some("SDL-1/FaceSouth"));
    let (player, _) = run(&view(vec![pad(0, "A"), pad(1, "B")]), &one.render(), &Record::default());
    assert_eq!(player.get("Pad2", "Type"), Some("None"));
    assert_eq!(player.get("Pad2", "Cross"), None);
}

/// The record names the device and holds the exact keys, and a port that
/// differs from it by one key is the player's.
#[test]
fn the_record_holds_the_exact_keys_and_one_changed_key_is_the_players() {
    let (bound, wrote) = run(&view(vec![pad(0, "Pad Zero")]), "", &Record::default());
    let r = &wrote.record.ports[&1];
    assert_eq!((r.device.as_str(), r.name.as_str()), ("SDL-0", "Pad Zero"));
    assert_eq!(r.keys.len(), 27);
    assert_eq!(r.keys[0], ("Type".to_string(), "DualShock2".to_string()));
    let edited = bound.render().replace("L2 = SDL-0/+LeftTrigger", "L2 = SDL-0/LeftShoulder");
    assert_eq!(owner(&Port::read(&IniDocument::parse(&edited), 1), Some(r)), Owner::Player);
    // A key added beside them counts as a change too: two Cross bindings.
    let doubled = add_line(&bound.render(), "Cross = Keyboard/Space");
    assert_eq!(owner(&Port::read(&IniDocument::parse(&doubled), 1), Some(r)), Owner::Player);
    // A key the launcher does not manage (tuning) does not.
    let tuned = add_line(&bound.render(), "Deadzone = 0.3");
    assert_eq!(owner(&Port::read(&IniDocument::parse(&tuned), 1), Some(r)), Owner::Launcher);
}

/// The record file: written once, read back equal, not rewritten when equal;
/// a missing or broken file is an empty record.
#[test]
fn the_record_file_round_trips_and_a_broken_one_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(RECORD_FILE);
    assert_eq!(Record::load(&path), Record::default());
    let mut r = Record::default();
    r.ports.insert(1, PortRecord { device: "SDL-0".into(), name: "X".into(), keys: vec![("Type".into(), "DualShock2".into())] });
    assert!(r.save(&path).unwrap());
    assert_eq!(Record::load(&path), r);
    assert!(!r.save(&path).unwrap(), "an equal record is not written again");
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(Record::load(&path), Record::default());
}

// ---------------------------------------------------------------------------
// F6: [SDLHints]
// ---------------------------------------------------------------------------

fn pad_block(name: &str, vid: &str, pid: &str, input: u32, handlers: &str) -> String {
    format!(
        "I: Bus=0003 Vendor={vid} Product={pid} Version=0114\n\
N: Name=\"{name}\"\n\
S: Sysfs=/devices/pci0000:00/x/usb1/1-{input}/1-{input}:1.0/input/input{input}\n\
H: Handlers={handlers}\n\
B: PROP=0\n\
B: EV=20000b\n\
B: KEY=7cdb000000000000 0 0 0 0\n\
B: ABS=3003f\n\n"
    )
}

fn listing() -> String {
    format!(
        "{}{}",
        pad_block("Xbox Pad", "045e", "028e", 1, "event1 js0"),
        pad_block("Sony Pad", "054c", "0ce6", 2, "event2 js1")
    )
}

fn names_with(settings_text: &str, env: &dyn Fn(&str) -> Option<String>) -> Vec<(String, u32)> {
    let hints = sdl_hints(&IniDocument::parse(settings_text));
    view_from_hints(&listing(), &|_| true, &Hints::new(env, &hints), Source::Kernel)
        .pads
        .into_iter()
        .map(|p| (p.name, p.number))
        .collect()
}

fn no_env(_: &str) -> Option<String> {
    None
}

/// F6. An ignore list in `[SDLHints]` reaches SDL through PenguinScreen2's
/// `SDL_SetHint`, so the launcher applies it: the Sony pad becomes SDL-0.
#[test]
fn f6_an_ignore_list_in_sdlhints_applies() {
    let text = "[SDLHints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x045e/0x028e\n";
    assert_eq!(names_with(text, &no_env), vec![("Sony Pad".to_string(), 0)]);
    // Negative control: without the section both pads are seen.
    assert_eq!(names_with("", &no_env).len(), 2);
}

/// F6. The section name in any case, and a repeated section, as
/// PenguinScreen2's reader takes them; a repeated key's later value wins, as
/// the later `SDL_SetHint` call does.
#[test]
fn f6_sdlhints_is_read_as_penguinscreen2_reads_it() {
    let lower = "[sdlhints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x045e/0x028e\n";
    assert_eq!(names_with(lower, &no_env).len(), 1);
    let split = "[SDLHints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x1234/0x5678\n[UI]\nA = 1\n[SDLHints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x054c/0x0ce6\n";
    assert_eq!(names_with(split, &no_env), vec![("Xbox Pad".to_string(), 0)]);
}

/// F6. The environment wins over `[SDLHints]` (`SDL_GetHint`: an environment
/// variable beats a hint set at normal priority).
#[test]
fn f6_the_environment_wins_over_sdlhints() {
    let text = "[SDLHints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x045e/0x028e\n";
    let env = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| "0x054c/0x0ce6".to_string());
    assert_eq!(names_with(text, &env), vec![("Xbox Pad".to_string(), 0)]);
}

/// F6. The Steam pad setting is read from the environment only
/// (SDL_gamepad.c: `SDL_getenv_unsafe`), so `[SDLHints]` does not allow it.
#[test]
fn f6_sdlhints_cannot_allow_the_steam_pad() {
    let steam = "I: Bus=0003 Vendor=28de Product=11ff Version=0001\n\
N: Name=\"Microsoft X-Box 360 pad 0\"\n\
S: Sysfs=/devices/virtual/input/input40\n\
H: Handlers=event40 js0\n\
B: PROP=0\n\
B: EV=20000b\n\
B: KEY=7cdb000000000000 0 0 0 0\n\
B: ABS=3003f\n\n";
    let hints = sdl_hints(&IniDocument::parse("[SDLHints]\nSDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD = 1\n"));
    assert!(view_from_hints(steam, &|_| true, &Hints::new(&no_env, &hints), Source::Kernel).pads.is_empty());
    let env = |k: &str| (k == "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD").then(|| "1".to_string());
    assert_eq!(view_from_hints(steam, &|_| true, &Hints::new(&env, &[]), Source::Kernel).pads.len(), 1);
}

// ---------------------------------------------------------------------------
// The launch itself
// ---------------------------------------------------------------------------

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

/// The launch keeps the record beside PenguinScreen2.ini, and a swap the
/// player makes in PenguinScreen2 after it survives the next launch.
#[test]
fn a_launch_keeps_its_record_and_the_next_keeps_the_players_swap() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("user");
    let inis = user.join("PenguinScreen2").join("inis");
    let _listing = Listing::set(listing());
    let w = prepare(dir.path(), &user);
    let ini = inis.join("PenguinScreen2.ini");
    let record = inis.join(RECORD_FILE);
    assert!(w.files.contains(&record), "{:?}", w.files);
    assert_eq!(Record::load(&record).ports.len(), 2);
    let text = std::fs::read_to_string(&ini).unwrap();
    let doc = IniDocument::parse(&text);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    assert_eq!(doc.get("Pad2", "Cross"), Some("SDL-1/FaceSouth"));
    // The player swaps them in PenguinScreen2 (Automatic Mapping per port).
    let swapped = text.replace("SDL-0/", "SDL-X/").replace("SDL-1/", "SDL-0/").replace("SDL-X/", "SDL-1/");
    std::fs::write(&ini, &swapped).unwrap();
    let w2 = prepare(dir.path(), &user);
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), swapped, "the swap was undone");
    assert!(Record::load(&record).ports.is_empty());
    assert!(w2.pad_notes.iter().any(|n| n.starts_with("Port 1 keeps")), "{:?}", w2.pad_notes);
}

/// F6 end to end: an ignore list in the settings file's own `[SDLHints]`
/// decides which pad port 1 gets.
#[test]
fn a_launch_reads_the_settings_files_sdlhints() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("user");
    let inis = user.join("PenguinScreen2").join("inis");
    std::fs::create_dir_all(&inis).unwrap();
    std::fs::write(inis.join("PenguinScreen2.ini"), "[SDLHints]\nSDL_GAMECONTROLLER_IGNORE_DEVICES = 0x045e/0x028e\n").unwrap();
    let _listing = Listing::set(listing());
    let w = prepare(dir.path(), &user);
    let doc = IniDocument::parse(&std::fs::read_to_string(inis.join("PenguinScreen2.ini")).unwrap());
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    assert_eq!(doc.get("Pad2", "Cross"), None);
    assert_eq!(w.pads, vec![(1, "SDL-0 (Sony Pad)".to_string())]);
}
