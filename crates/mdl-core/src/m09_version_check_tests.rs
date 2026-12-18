//! The PenguinScreen2 release-version reader, through the one question the
//! launcher asks it: does this build take `-texturepack`? Only a release or
//! release candidate numbered 1.0 or later does. These use only what the launcher had before the reader
//! (`accepts_texture_pack_option` and the stand-in AppImage), so they run on
//! the code before it too: there the 1.0-or-later cases fail.

use std::path::{Path, PathBuf};

use crate::appimage::stand_in_appimage_with;
use crate::mods::penguinscreen2::accepts_texture_pack_option;

/// The metainfo PenguinScreen2's template makes (PenguinScreen2's source,
/// `.github/workflows/scripts/linux/pscreen2-qt.metainfo.xml.in`), trimmed,
/// with `stamp` as its `<release version>`.
pub(crate) fn metainfo(stamp: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<component type=\"desktop\">\n  <id>net.pcsx2.PCSX2</id>\n  \
         <name>PCSX2</name>\n  <summary>PlayStation 2 emulator</summary>\n  <releases>\n    <release version=\"{stamp}\" \
         date=\"2026-11-19\" />\n  </releases>\n</component>\n"
    )
}

/// A stand-in PenguinScreen2 AppImage holding its program and, when given,
/// `usr/share/metainfo/net.pcsx2.PCSX2.appdata.xml` (the name the AppImage
/// recipe gives it).
pub(crate) fn appimage(dir: &Path, name: &str, metainfo: Option<&[u8]>) -> PathBuf {
    let mut files: Vec<(&str, &[u8])> = vec![("AppRun", b"#!/bin/sh\n"), ("usr/bin/pscreen2-qt", b"\x7fELF")];
    if let Some(m) = metainfo {
        files.push(("usr/share/metainfo/net.pcsx2.PCSX2.appdata.xml", m));
    }
    let path = dir.join(name);
    std::fs::write(&path, stand_in_appimage_with(&files, b"", false)).unwrap();
    path
}

/// An extracted AppImage folder (`AppRun` at its root) with its metainfo;
/// the program inside it.
fn folder_build(dir: &Path, name: &str, metainfo: Option<&[u8]>) -> PathBuf {
    let root = dir.join(name);
    std::fs::create_dir_all(root.join("usr/bin")).unwrap();
    std::fs::write(root.join("AppRun"), b"#!/bin/sh\n").unwrap();
    std::fs::write(root.join("usr/bin/pscreen2-qt"), b"\x7fELF").unwrap();
    if let Some(m) = metainfo {
        std::fs::create_dir_all(root.join("usr/share/metainfo")).unwrap();
        std::fs::write(root.join("usr/share/metainfo/net.pcsx2.PCSX2.metainfo.xml"), m).unwrap();
    }
    root.join("usr/bin/pscreen2-qt")
}

const LATER: [&str; 9] = ["1.0", "1.0.1", "1.1", "1.0rc3", "1.0-rc4", "2.0", "1.0-dev.g0123456789ab", "1.0-dev.g0123456789ab-dirty", "1.0.1-dev.gabcdef012345"];
const OLDER_OR_UNKNOWN: [&str; 10] = ["0.9", "0.9rc1", "0.9-rc1", "0.9-dev.g0123456789ab", "1.0rc3-dev.g0123456789ab", "1.0-dev", "1.0-dev.g", "1.0-dev.g0123456789a", "1.0--rc3", "v1.0-1234-gabc"];

#[test]
fn an_appimage_of_1_0_or_later_takes_the_texture_pack_option() {
    let t = tempfile::tempdir().unwrap();
    for (i, stamp) in LATER.iter().enumerate() {
        let app = appimage(t.path(), &format!("ps2-{i}.AppImage"), Some(metainfo(stamp).as_bytes()));
        assert!(accepts_texture_pack_option(&app), "an AppImage stamped {stamp} is 1.0 or later");
    }
}

#[test]
fn a_folder_build_of_1_0_or_later_takes_the_texture_pack_option() {
    let t = tempfile::tempdir().unwrap();
    for (i, stamp) in LATER.iter().enumerate() {
        let exe = folder_build(t.path(), &format!("root-{i}"), Some(metainfo(stamp).as_bytes()));
        assert!(accepts_texture_pack_option(&exe), "a folder build stamped {stamp} is 1.0 or later");
        let apprun = exe.parent().unwrap().parent().unwrap().parent().unwrap().join("AppRun");
        assert!(accepts_texture_pack_option(&apprun), "the same build started by its AppRun ({stamp})");
    }
}

/// Holds on the code before the reader as well (it said no to every build):
/// what it guards is that the reader never says yes to these.
#[test]
fn older_dev_and_unreadable_builds_do_not() {
    let t = tempfile::tempdir().unwrap();
    for (i, stamp) in OLDER_OR_UNKNOWN.iter().enumerate() {
        let app = appimage(t.path(), &format!("old-{i}.AppImage"), Some(metainfo(stamp).as_bytes()));
        assert!(!accepts_texture_pack_option(&app), "an AppImage stamped {stamp}");
        let exe = folder_build(t.path(), &format!("old-root-{i}"), Some(metainfo(stamp).as_bytes()));
        assert!(!accepts_texture_pack_option(&exe), "a folder build stamped {stamp}");
    }
    // No metainfo, or a broken one.
    let none = appimage(t.path(), "none.AppImage", None);
    assert!(!accepts_texture_pack_option(&none), "an AppImage with no metainfo");
    assert!(!accepts_texture_pack_option(&folder_build(t.path(), "none-root", None)), "a folder build with no metainfo");
    let text = metainfo("1.0");
    let broken = &text.as_bytes()[..text.find("</releases>").unwrap()];
    assert!(!accepts_texture_pack_option(&appimage(t.path(), "broken.AppImage", Some(broken))), "a broken metainfo");
    assert!(!accepts_texture_pack_option(&folder_build(t.path(), "broken-root", Some(broken))), "a broken metainfo in a folder");
    let no_release = text.replace("<release version=\"1.0\" date=\"2026-11-19\" />", "");
    assert!(!accepts_texture_pack_option(&appimage(t.path(), "norel.AppImage", Some(no_release.as_bytes()))), "no <release>");
    // A damaged AppImage: its files cannot be read.
    let good = appimage(t.path(), "cut.AppImage", Some(metainfo("1.0").as_bytes()));
    let mut bytes = std::fs::read(&good).unwrap();
    bytes.truncate(bytes.len() - 12);
    std::fs::write(&good, bytes).unwrap();
    assert!(!accepts_texture_pack_option(&good), "a damaged AppImage");
    // A program installed beside other programs (no AppRun at the root): the
    // metainfo there is not this build's own.
    let system = t.path().join("sys");
    std::fs::create_dir_all(system.join("usr/bin")).unwrap();
    std::fs::create_dir_all(system.join("usr/share/metainfo")).unwrap();
    std::fs::write(system.join("usr/bin/pcsx2-qt"), b"\x7fELF").unwrap();
    std::fs::write(system.join("usr/share/metainfo/net.pcsx2.PCSX2.metainfo.xml"), metainfo("2.0")).unwrap();
    assert!(!accepts_texture_pack_option(&system.join("usr/bin/pcsx2-qt")), "a system install's metainfo is not read");
    // A program that is not there.
    assert!(!accepts_texture_pack_option(&t.path().join("missing.AppImage")));
}
