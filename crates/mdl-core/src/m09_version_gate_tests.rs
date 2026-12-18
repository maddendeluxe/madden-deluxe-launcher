//! What the PenguinScreen2 build's release version decides at launch: on 1.0
//! or later, `-texturepack <the installed pack folder>` before `--` and the
//! launcher's conversion file; on an older build or one whose version is
//! unknown, neither, and the launcher's own conversion file for the disc's
//! CRC removed (that build rejects it: "invalid VR profile"), while a file
//! the launcher did not write stays.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::m09_version_check_tests::{appimage, metainfo};
use crate::mods::penguinscreen2 as pack;
use crate::mods::ps2_conversion as conv;
use crate::session::{conversion_gate_line, gate_conversion, ConversionGate};

const SERIAL: &str = "SLUS-21770";
const CRC: u32 = 0x3293_EB6A;
const OTHER_CRC: u32 = 0x0845_62FF;

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// The pack folder installed for 0.6.1, found the way the launch finds it.
fn installed_pack(emu: &Path) -> String {
    put(&pack::replacements_dir(emu, SERIAL).join("madden09deluxe-0-6-1--v1").join("x.png"), b"x");
    let found = pack::find_pack_folder(&pack::replacements_dir(emu, SERIAL), "madden09deluxe-0-6-1").unwrap().unwrap();
    found.file_name().unwrap().to_string_lossy().into_owned()
}

/// The arguments the launch would start the emulator with, for `runtime`.
fn launch_args(runtime: &Path, folder: &str) -> Vec<OsString> {
    let pack_args = pack::launch_pack_args_for(Some(folder), crate::ps2_version::runtime_version(runtime).is_1_0_or_later());
    crate::runtime::penguinscreen2_args(&crate::runtime::PenguinScreen2Launch {
        data_dir: PathBuf::from("/data"),
        log_file: PathBuf::from("/data/session.log"),
        fullscreen: true,
        image: PathBuf::from("/games/m.iso"),
        pack_args: pack_args.into_iter().map(OsString::from).collect(),
    })
}

#[test]
fn a_1_0_build_gets_texturepack_before_the_separator_and_the_conversion_file() {
    for stamp in ["1.0", "1.0rc3", "1.0-dev.g0123456789ab"] {
        let t = tempfile::tempdir().unwrap();
        let emu = t.path().join("PenguinScreen2");
        let app = appimage(t.path(), "PenguinScreen2.AppImage", Some(metainfo(stamp).as_bytes()));
        let folder = installed_pack(&emu);
        assert_eq!(folder, "madden09deluxe-0-6-1--v1");
        assert!(pack::accepts_texture_pack_option(&app), "{stamp}");
        let args = launch_args(&app, &folder);
        let sep = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args[sep - 2], OsString::from("-texturepack"), "{stamp}: {args:?}");
        assert_eq!(args[sep - 1], OsString::from(&folder), "{stamp}: the exact installed folder");
        assert_eq!(args.last().unwrap(), &OsString::from("/games/m.iso"));
        let version = crate::ps2_version::runtime_version(&app);
        let gate = gate_conversion(&emu, &app, &version, SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1");
        let line = conversion_gate_line(&version, "3293EB6A", &gate);
        let Ok(ConversionGate::Provided(conv::ConversionOutcome::Written(path))) = &gate else {
            panic!("{stamp}: no conversion file written: {gate:?}");
        };
        assert_eq!(path, &conv::user_tier_dir(&emu, SERIAL).join(conv::conversion_file_name("0.6.1")));
        assert!(conv::is_ours(&std::fs::read_to_string(path).unwrap()));
        assert!(line.contains("the conversion file is provided") && line.contains(stamp.split("-dev").next().unwrap()), "{line}");
    }
}

#[test]
fn an_older_or_unknown_build_gets_neither_and_only_the_launchers_own_file_goes() {
    for (i, stamp) in ["0.9", "0.9-dev.g0123456789ab", "1.0-dev.g", "1.0rc3-dev.g0123456789ab", "v1.0-3513-gd8099a835", ""].iter().enumerate() {
        let t = tempfile::tempdir().unwrap();
        let emu = t.path().join("PenguinScreen2");
        let app = if stamp.is_empty() {
            appimage(t.path(), &format!("p{i}.AppImage"), None)
        } else {
            appimage(t.path(), &format!("p{i}.AppImage"), Some(metainfo(stamp).as_bytes()))
        };
        let folder = installed_pack(&emu);
        let args = launch_args(&app, &folder);
        assert!(!args.iter().any(|a| a == "-texturepack" || *a == OsString::from(&folder)), "{stamp:?}: {args:?}");
        // The launcher's own earlier file for this CRC (written for 0.6, which
        // shares it), its own file for another CRC, and the player's own file.
        let user = conv::user_tier_dir(&emu, SERIAL);
        let own = user.join(conv::conversion_file_name("0.6"));
        put(&own, conv::conversion_text(SERIAL, "0.6", CRC, "madden09deluxe-0-6").as_bytes());
        let own_other = user.join(conv::conversion_file_name("0.5.1"));
        put(&own_other, conv::conversion_text(SERIAL, "0.5.1", OTHER_CRC, "madden09deluxe-0-5-1").as_bytes());
        let players = user.join("deep").join("my-deluxe--v1.yaml");
        let players_text = format!("{SERIAL}:\n  kind: conversion\n  crcs: [0x{CRC:08X}]\n");
        put(&players, players_text.as_bytes());
        let version = crate::ps2_version::runtime_version(&app);
        assert!(!version.is_1_0_or_later(), "{stamp:?}");
        let gate = gate_conversion(&emu, &app, &version, SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1");
        let line = conversion_gate_line(&version, "3293EB6A", &gate);
        let Ok(ConversionGate::Withheld(removed)) = &gate else { panic!("{stamp:?}: {gate:?}") };
        assert_eq!(removed, &vec![own.clone()], "{stamp:?}");
        assert!(!own.exists(), "{stamp:?}: the launcher's own file for the CRC stays");
        assert!(!user.join(conv::conversion_file_name("0.6.1")).exists(), "{stamp:?}: a conversion file was written");
        assert!(own_other.exists(), "{stamp:?}: its own file for another CRC is not this disc's");
        assert_eq!(std::fs::read_to_string(&players).unwrap(), players_text, "{stamp:?}: the player's file was touched");
        assert!(line.contains("no conversion file and no -texturepack") && line.contains("removed: 1"), "{line}");
    }
}

/// The launch itself passes what the gate chose: `prepare_textures`'s
/// arguments reach the emulator's command line.
#[test]
fn the_launch_passes_the_texture_pack_arguments() {
    let src = include_str!("session.rs");
    let start = src.find("fn run_penguinscreen2(").expect("the PenguinScreen2 start");
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    let chosen = body.find("let pack_args = prepare_textures(").expect("the textures step returns the arguments");
    let launch = body.find("launch_penguinscreen2(").expect("the launch");
    assert!(chosen < launch);
    assert!(body[launch..].contains("pack_args,"), "the launch is not given the arguments");
}
