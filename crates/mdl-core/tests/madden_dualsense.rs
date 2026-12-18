//! The DualSense on PenguinScreen2: the same pad, seen the way SDL sees it on Linux.
//!
//! The Madden window's controller step (`m09_controller`) reaches `devices::sdl`
//! and `controller::ps2`; these two tests hold the pad it is most often given.
//!
//! `fixtures/proc-input-dualsense.txt` is a Linux `/proc/bus/input/devices`
//! listing for a DualSense over USB. It is constructed, not captured: the
//! three devices the kernel's `hid-playstation` driver creates (the pad, its
//! motion sensors and its touchpad), with capability bits worked out from the
//! kernel's event codes, beside a keyboard. Replace it with a captured listing
//! when one is taken.

use mdl_core::controller::ps2;
use mdl_core::devices::sdl::{parse_proc_devices, view_from, Kind, Source};
use mdl_core::ini::IniDocument;

const PROC_DUALSENSE: &str = include_str!("fixtures/proc-input-dualsense.txt");

#[test]
fn the_dualsense_is_one_sdl_gamepad_not_three_devices() {
    let kinds: Vec<Kind> = parse_proc_devices(PROC_DUALSENSE).iter().map(|d| d.kind()).collect();
    assert_eq!(kinds, vec![Kind::Other, Kind::Gamepad, Kind::Other, Kind::Other]);

    let view = view_from(PROC_DUALSENSE, &|_| true, &|_| None, Source::Kernel);
    assert_eq!(view.pads.len(), 1, "{:?}", view.pads);
    assert_eq!(view.pads[0].device(), "SDL-0");
    assert_eq!((view.pads[0].vendor, view.pads[0].product), (0x054c, 0x0ce6));
}

#[test]
fn the_dualsense_gets_cross_on_cross() {
    let view = view_from(PROC_DUALSENSE, &|_| true, &|_| None, Source::Kernel);
    let mut doc = IniDocument::parse("");
    let plan = ps2::plan(&view, &doc);
    ps2::apply(&mut doc, &plan);
    assert_eq!(doc.get("Pad1", "Type"), Some("DualShock2"));
    assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
    assert_eq!(doc.get("Pad1", "Triangle"), Some("SDL-0/FaceNorth"));
    assert_eq!(doc.get("Pad1", "Select"), Some("SDL-0/Back"));
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
}
