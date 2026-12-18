//! The findings of an independent review of the M2 build about settings files, one
//! test or more each.
//!
//! Every test here failed on the M2 build and passes after its fix. The
//! expected values come from PenguinScreen2's own code (its settings reader,
//! CSimpleIniA: case-insensitive, repeated sections merged, repeated keys
//! kept, a byte-order mark skipped; `Pad::MapController` for what Automatic
//! Mapping writes), never from the launcher. The inputs are crafted settings
//! files.
//!
//! The tests that need the record of what the launcher wrote, or the
//! `[SDLHints]` section, are in `m2_check_record_tests.rs`: they use calls the
//! M2 build did not have.

use crate::controller::ps2::{apply, bindings, plan};
use crate::devices::sdl::{Pad, Source, View};
use crate::ini::IniDocument;

// ---------------------------------------------------------------------------
// Settings files
// ---------------------------------------------------------------------------

fn pad(number: u32, name: &str) -> Pad {
    Pad { number, name: name.into(), vendor: 0x045e, product: 0x028e, recognised: true, uniq: String::new(), event_node: None }
}

fn view(pads: Vec<Pad>) -> View {
    View { pads, source: Source::Kernel }
}

fn run(v: &View, text: &str) -> IniDocument {
    let mut doc = IniDocument::parse(text);
    let p = plan(v, &doc);
    apply(&mut doc, &p);
    doc
}

/// What PenguinScreen2's Automatic Mapping writes for `SDL-<n>`
/// (`Pad::MapController` with `SDLInputSource::GetGenericBindingMapping`; the
/// VR build maps nothing to Analog).
fn auto_map(section: &str, n: u32) -> String {
    let mut s = format!("[{section}]\nType = DualShock2\n");
    for (k, v) in bindings(n) {
        s.push_str(&format!("{k} = {v}\n"));
    }
    s
}

const OTHER: &str = "; PenguinScreen2 settings\n[UI]\nSettingsVersion = 1\n\n";

/// S7. The player swapped the pads with PenguinScreen2's Automatic Mapping
/// (port 1 <- SDL-1, port 2 <- SDL-0), the remedy the launcher's own note
/// gives. With no record that the launcher wrote these ports, they are the
/// player's, and the swap survives the next launch.
#[test]
fn s7_a_swap_made_with_automatic_mapping_survives() {
    let text = format!("{OTHER}{}\n{}", auto_map("Pad1", 1), auto_map("Pad2", 0));
    let doc = run(&view(vec![pad(0, "A"), pad(1, "B")]), &text);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-1/FaceSouth"), "the swap was undone");
    assert_eq!(doc.get("Pad2", "Cross"), Some("SDL-0/FaceSouth"), "the swap was undone");
}

/// S8. The player bound port 1 by hand to the second pad. Port 2 must not
/// also take SDL-1; it takes the pad nobody uses.
#[test]
fn s8_port_2_never_takes_the_pad_port_1_uses() {
    let p1 = auto_map("Pad1", 1).replace("Select = SDL-1/Back", "Select = SDL-1/Guide");
    let doc = run(&view(vec![pad(0, "A"), pad(1, "B")]), &format!("{OTHER}{p1}"));
    assert_ne!(doc.get("Pad2", "Cross"), Some("SDL-1/FaceSouth"), "both ports bound to SDL-1");
    assert_eq!(doc.get("Pad2", "Cross"), Some("SDL-0/FaceSouth"));
}

/// S8, the other way round: port 2 is the player's on SDL-0, so port 1 takes
/// SDL-1.
#[test]
fn s8_port_1_never_takes_the_pad_port_2_uses() {
    let p2 = auto_map("Pad2", 0).replace("Select = SDL-0/Back", "Select = SDL-0/Guide");
    let doc = run(&view(vec![pad(0, "A"), pad(1, "B")]), &format!("{OTHER}{p2}"));
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-1/FaceSouth"));
}

/// S9. The player set port 1 to a Guitar with its own bindings. The type and
/// the bindings stay, and no DualShock 2 key is added beside them.
#[test]
fn s9_another_controller_type_is_left_alone() {
    let text = format!("{OTHER}[Pad1]\nType = Guitar\nGreen = SDL-0/FaceSouth\nRed = SDL-0/FaceEast\nStrumUp = SDL-0/DPadUp\n");
    let doc = run(&view(vec![pad(0, "X")]), &text);
    assert_eq!(doc.get("Pad1", "Type"), Some("Guitar"));
    assert_eq!(doc.get("Pad1", "Cross"), None);
    assert_eq!(doc.render(), text);
}

/// S10. The player switched port 2 off. With two pads attached it stays off.
#[test]
fn s10_a_port_the_player_switched_off_stays_off() {
    let text = format!("{OTHER}[Pad2]\nType = None\n");
    let doc = run(&view(vec![pad(0, "A"), pad(1, "B")]), &text);
    assert_eq!(doc.get("Pad2", "Type"), Some("None"));
    assert_eq!(doc.get("Pad2", "Cross"), None);
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
}

/// S6. Two `[Pad1]` sections: PenguinScreen2's reader (CSimpleIniA, multi
/// key) merges them, so the player's bindings in the second count. They
/// must not be overwritten.
#[test]
fn s6_a_split_pad1_section_is_read_whole() {
    let text = "[Pad1]\nType = DualShock2\n\n[UI]\nSettingsVersion = 1\n\n[Pad1]\nCross = Keyboard/X\nCircle = Keyboard/C\n";
    let doc = run(&view(vec![pad(0, "X")]), text);
    assert_eq!(doc.render(), text);
}

/// S11. CSimpleIniA ignores case, so `[pad1]` is port 1. The launcher must not
/// add a second `[Pad1]` beside it.
#[test]
fn s11_a_lower_case_section_name_is_the_same_port() {
    let text = format!("{OTHER}[pad1]\ntype = DualShock2\ncross = Keyboard/X\n");
    let doc = run(&view(vec![pad(0, "X")]), &text);
    assert!(!doc.render().contains("[Pad1]"), "a second Pad1 section was added beside [pad1]");
}

/// S14. CSimpleIniA skips a UTF-8 byte-order mark, so a file starting with
/// one still begins with port 1's section.
#[test]
fn s14_a_byte_order_mark_does_not_hide_the_first_section() {
    let text = "\u{feff}[Pad1]\nType = DualShock2\nCross = Keyboard/X\n\n[UI]\nSettingsVersion = 1\n";
    let doc = run(&view(vec![pad(0, "X")]), text);
    let out = doc.render();
    assert!(out.contains("Cross = Keyboard/X"));
    assert_eq!(out.matches("Pad1]").count(), 1, "a second [Pad1] was added");
}
