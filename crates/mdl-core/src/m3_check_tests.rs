//! The findings of an independent review of the M3 build, one test each (F1 to F10, F4 excepted).
//!
//! Each test was run against the M3 tree before its fix and failed there
//! (RED), then passes with the fix (GREEN). They only use what the M3 tree
//! already had, plus two modules that change no behaviour by themselves:
//! [`crate::appimage`] (reads an AppImage's file list) and [`crate::ps2_bios`]
//! (the emulator's BIOS test), which supply the stand-in files.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::net::fake::FakeHttp;
use crate::texture_downloader as td;

const ASSET: &str = "linux-madden09.texturedownloader.zip";

fn zip_with(program: &[u8]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file("appimage/Madden 09 Deluxe Downloader_9.9.9_amd64.AppImage", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(program).unwrap();
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn release_json(tag: &str, bytes: &[u8], url: &str) -> String {
    format!(
        r#"{{"tag_name": {tag:?}, "assets": [{{"name": "{ASSET}", "size": {size}, "digest": "sha256:{d}", "browser_download_url": {url:?}}}]}}"#,
        size = bytes.len(),
        d = sha(bytes)
    )
}

/// The API answering `tag`, with the asset at an ordinary address.
fn http(tag: &str, bytes: &[u8]) -> FakeHttp {
    let url = format!("{}v9/{ASSET}", td::DOWNLOAD_PREFIX);
    FakeHttp::default().reply(td::LATEST_RELEASE_URL, 200, release_json(tag, bytes, &url)).reply(&url, 200, bytes)
}

/// A launcher data folder with the downloader's root and a file beside it.
fn data_with_v205() -> (tempfile::TempDir, PathBuf, PathBuf, td::Installed) {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("data").join("tools");
    let root = tools.join("texture-downloader");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(tools.join("keep-sibling.txt"), b"a launcher file beside the downloader").unwrap();
    let first = td::ensure_latest(&http("v2.0.5", &zip_with(b"old program")), &root, ASSET).unwrap().installed;
    (dir, tools, root, first)
}

/// F1: a tag that is not a plain name is refused before any folder is named
/// by it, and the installed version and its neighbours stay.
#[test]
fn f1_a_release_tag_that_is_not_a_plain_name_is_refused() {
    let bytes = zip_with(b"p");
    let url = format!("{}v9/{ASSET}", td::DOWNLOAD_PREFIX);
    for tag in ["", ".", "..", "...", ".hidden", "a/b", "a\\b", "v1\n"] {
        let r = td::parse_release(&release_json(tag, &bytes, &url), ASSET);
        assert!(r.is_err(), "tag {tag:?} was accepted: {r:?}");
    }
    assert_eq!(td::parse_release(&release_json("v2.0.6", &bytes, &url), ASSET).unwrap().tag, "v2.0.6");

    for tag in [".", ".."] {
        let (_d, tools, root, first) = data_with_v205();
        // The newest release cannot be used, so the installed one is (the
        // same as with no network), and the player is told.
        match td::ensure_latest(&http(tag, &zip_with(b"new program")), &root, ASSET) {
            Ok(ready) => {
                assert_eq!(ready.installed.tag, "v2.0.5", "tag {tag:?}");
                assert!(ready.note.is_some(), "tag {tag:?}: the player is told the check failed");
            }
            Err(_) => {}
        }
        assert!(tools.join("keep-sibling.txt").is_file(), "tag {tag:?}: the file beside the downloader was removed");
        assert_eq!(std::fs::read(&first.program).unwrap(), b"old program", "tag {tag:?}: the verified program was removed");
        assert_eq!(td::installed(&root).map(|i| i.tag), Some("v2.0.5".into()), "tag {tag:?}");
    }
}

/// F1b: retiring the replaced version removes only a folder directly inside
/// the downloader's root, whatever the record names.
#[test]
fn f1b_only_a_folder_inside_the_downloader_root_is_retired() {
    for recorded in ["..", ".", "../..", "/"] {
        let (_d, tools, root, first) = data_with_v205();
        // A record whose tag is not a folder of the root (written by hand,
        // or by an older launcher that took such a tag).
        let mut rec = first.clone();
        rec.tag = recorded.to_string();
        std::fs::write(root.join(td::RECORD_FILE), serde_json::to_string(&rec).unwrap()).unwrap();
        let now = td::ensure_latest(&http("v2.0.6", &zip_with(b"new program")), &root, ASSET);
        assert!(tools.join("keep-sibling.txt").is_file(), "record {recorded:?}: the file beside the downloader was removed");
        let now = now.unwrap_or_else(|e| panic!("record {recorded:?}: {e}"));
        assert_eq!(std::fs::read(&now.installed.program).unwrap(), b"new program", "record {recorded:?}");
        td::verify(&now.installed).unwrap();
    }
}

/// F1c: the same tag re-released with new bytes, and the update failing after
/// the new program was taken out: the verified old program is still there
/// and still verifies.
#[test]
fn f1c_a_failed_update_never_removes_the_verified_program() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("td");
    let first = td::ensure_latest(&http("v2.0.6", &zip_with(b"good program")), &root, ASSET).unwrap().installed;
    // The record cannot be rewritten: its temporary file's name is taken by a folder.
    std::fs::create_dir_all(root.join(format!("{}.tmp", td::RECORD_FILE))).unwrap();
    let r = td::ensure_latest(&http("v2.0.6", &zip_with(b"re-uploaded program")), &root, ASSET);
    assert!(r.is_err(), "{r:?}");
    let still = td::installed(&root).expect("the record is still there");
    assert_eq!(still, first);
    td::verify(&still).expect("the verified program still verifies");
    assert_eq!(std::fs::read(&first.program).unwrap(), b"good program");
}

/// F2: the asset address is read as a URL; percent-encoded dot segments that
/// a client resolves outside the downloader's releases are refused.
#[test]
fn f2_the_asset_address_is_checked_as_a_url() {
    let bytes = zip_with(b"p");
    for tail in [
        "%2e%2e/%2e%2e/%2e%2e/%2e%2e/someone-else/other-repo/releases/download/v1/x.zip",
        "%2E%2E/%2E%2E/%2E%2E/%2E%2E/someone-else/other-repo/releases/download/v1/x.zip",
        "v1/%2e%2e/%2e%2e/%2e%2e/%2e%2e/%2e%2e/someone-else/x.zip",
        ".%2e/.%2e/.%2e/.%2e/someone-else/other-repo/releases/download/v1/x.zip",
    ] {
        let url = format!("{}{tail}", td::DOWNLOAD_PREFIX);
        assert!(td::parse_release(&release_json("v1", &bytes, &url), ASSET).is_err(), "{url} was accepted");
    }
    for elsewhere in [
        "http://github.com/maddendeluxe/maddendeluxe-textures-downloader-v2/releases/download/v1/x.zip",
        "https://github.com:8443/maddendeluxe/maddendeluxe-textures-downloader-v2/releases/download/v1/x.zip",
        "https://someone@github.com/maddendeluxe/maddendeluxe-textures-downloader-v2/releases/download/v1/x.zip",
    ] {
        assert!(td::parse_release(&release_json("v1", &bytes, elsewhere), ASSET).is_err(), "{elsewhere} was accepted");
    }
    let ok = format!("{}v1/{ASSET}", td::DOWNLOAD_PREFIX);
    assert_eq!(td::parse_release(&release_json("v1", &bytes, &ok), ASSET).unwrap().url, ok);
}

/// F3: a folder with no file PenguinScreen2 would take as a BIOS is refused
/// at the BIOS step.
#[test]
fn f3_a_bios_folder_with_no_bios_is_refused() {
    use crate::first_run_ps2::check_bios_folder;
    let dir = tempfile::tempdir().unwrap();
    let readme = dir.path().join("readme-only");
    std::fs::create_dir_all(&readme).unwrap();
    std::fs::write(readme.join("README.txt"), b"put your bios here").unwrap();
    assert!(check_bios_folder(&readme).is_err(), "a folder holding only a text file was accepted");
    let tiny = dir.path().join("tiny");
    std::fs::create_dir_all(&tiny).unwrap();
    std::fs::write(tiny.join("SCPH-70012.bin"), vec![0u8; 16]).unwrap();
    assert!(check_bios_folder(&tiny).is_err(), "a 16-byte file was taken for a BIOS");
    let sized = dir.path().join("sized");
    std::fs::create_dir_all(&sized).unwrap();
    std::fs::write(sized.join("SCPH-70012.bin"), vec![0u8; 4 << 20]).unwrap();
    assert!(check_bios_folder(&sized).is_err(), "4 MiB of zeros was taken for a BIOS");
    let good = dir.path().join("good");
    std::fs::create_dir_all(&good).unwrap();
    std::fs::write(good.join("SCPH-70012.bin"), crate::ps2_bios::stand_in_image()).unwrap();
    std::fs::write(good.join("SCPH-70012.bin.nvm"), vec![0u8; 1024]).unwrap();
    assert!(check_bios_folder(&good).is_ok());
}

fn executable(path: &Path, bytes: &[u8]) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, bytes).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn ps2_launch(dir: &Path) -> crate::runtime::PenguinScreen2Launch {
    crate::runtime::PenguinScreen2Launch {
        data_dir: dir.join("data"),
        log_file: dir.join("data").join("session.log"),
        fullscreen: false,
        image: dir.join("g.iso"),
        pack_args: Vec::new(),
    }
}

/// F6: the PenguinScreen2 steps refuse a program that is not PenguinScreen2:
/// a disc image, another AppImage, a program whose name says something else.
#[test]
fn f6_a_penguinscreen2_step_refuses_a_program_that_is_not_penguinscreen2() {
    use crate::first_run_ps2::check_emulator;
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("Madden NFL 09 (USA).iso");
    let mut disc = vec![0u8; 0x8000];
    disc.extend_from_slice(b"\x01CD001");
    executable(&iso, &disc);
    let launcher = dir.path().join("Madden Deluxe Launcher.AppImage");
    executable(&launcher, &crate::appimage::stand_in_appimage(&["AppRun", "usr/bin/mdl-launcher"], b""));
    let dolphin_named_ps2 = dir.path().join("PenguinScreen2-dolphin.AppImage");
    executable(&dolphin_named_ps2, &crate::appimage::stand_in_appimage(&["AppRun", "usr/bin/dolphin-emu"], b""));
    let started = dir.path().join("started");
    let dolphin = dir.path().join("dolphin-emu");
    executable(&dolphin, format!("#!/bin/sh\ntouch '{}'\n", started.display()).as_bytes());
    for p in [&iso, &launcher, &dolphin_named_ps2, &dolphin] {
        assert!(check_emulator(p).is_err(), "{} was accepted as PenguinScreen2", p.display());
        let r = crate::runtime::launch_penguinscreen2(&crate::platform::Platform::detect(), p, &ps2_launch(dir.path()));
        assert!(r.is_err(), "{} was started as PenguinScreen2", p.display());
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!started.exists(), "a program that is not PenguinScreen2 was started");

    // PenguinScreen2 itself, under any name, and the name backstop for a
    // program whose contents cannot say (a wrapper script).
    let real = dir.path().join("Madden09.AppImage");
    executable(&real, &crate::appimage::stand_in_appimage(&["AppRun", "usr/bin/pscreen2-qt"], b""));
    assert!(check_emulator(&real).is_ok());
    let wrapper = dir.path().join("PenguinScreen2-wrapper.AppImage");
    executable(&wrapper, b"#!/bin/sh\nexit 0\n");
    assert!(check_emulator(&wrapper).is_ok());
}

/// F7: a PenguinScreen2 beside a `portable.txt` (or `portable.ini`) would
/// ignore `-datapath` and use the player's own folder: refused, with a
/// sentence, at the emulator step and at launch.
#[test]
fn f7_a_portable_penguinscreen2_is_refused() {
    for marker in ["portable.txt", "portable.ini"] {
        let dir = tempfile::tempdir().unwrap();
        let started = dir.path().join("started");
        let exe = dir.path().join("pscreen2-qt");
        executable(&exe, format!("#!/bin/sh\ntouch '{}'\n", started.display()).as_bytes());
        std::fs::write(dir.path().join(marker), b"").unwrap();
        let e = crate::first_run_ps2::check_emulator(&exe).map(|_| ()).unwrap_err().to_string();
        assert!(e.contains(marker), "{marker}: {e}");
        let r = crate::runtime::launch_penguinscreen2(&crate::platform::Platform::detect(), &exe, &ps2_launch(dir.path()));
        let e = r.map(|_| ()).unwrap_err().to_string();
        assert!(e.contains(marker), "{marker}: {e}");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!started.exists(), "{marker}: a portable PenguinScreen2 was started");
    }
}

/// F8: a card that is a link is copied (its file's bytes) or named, never
/// skipped in silence; a link already in the launcher's folder under a card's
/// name is not called a kept card.
#[test]
fn f8_cards_are_never_skipped_or_kept_in_silence() {
    use crate::first_run_ps2::copy_cards;
    let dir = tempfile::tempdir().unwrap();
    let theirs = dir.path().join("theirs");
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::write(theirs.join("Mcd001.ps2"), b"slot one").unwrap();
    std::fs::write(dir.path().join("elsewhere.ps2"), b"linked card").unwrap();
    std::os::unix::fs::symlink(dir.path().join("elsewhere.ps2"), theirs.join("Linked.ps2")).unwrap();
    let managed = dir.path().join("managed");
    std::fs::create_dir_all(&managed).unwrap();
    std::os::unix::fs::symlink(dir.path().join("nowhere.ps2"), managed.join("Mcd001.ps2")).unwrap();
    let done = copy_cards(&theirs, &managed).unwrap();
    assert!(!done.kept.contains(&"Mcd001.ps2".to_string()), "a dangling link was reported as a kept card: {done:?}");
    assert!(!dir.path().join("nowhere.ps2").exists(), "a card was written through a link");
    assert!(done.copied.contains(&"Linked.ps2".to_string()), "a linked card was skipped: {done:?}");
    assert_eq!(std::fs::read(managed.join("Linked.ps2")).unwrap(), b"linked card");
    assert!(!std::fs::symlink_metadata(managed.join("Linked.ps2")).unwrap().file_type().is_symlink(), "a copy, not a link");
    assert_eq!(std::fs::read(theirs.join("Mcd001.ps2")).unwrap(), b"slot one");
}

/// F9: a BIOS folder whose name holds a control character is refused at the
/// BIOS step, not later at preparation.
#[test]
fn f9_a_bios_folder_name_with_a_control_character_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["bios\nline", "bios\rline", "bios\u{1b}line"] {
        let folder = dir.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("SCPH-70012.bin"), crate::ps2_bios::stand_in_image()).unwrap();
        let r = crate::first_run_ps2::check_bios_folder(&folder);
        assert!(r.is_err(), "{name:?} was accepted: {r:?}");
    }
}

/// F10: a download stops at the size GitHub declared for the asset; a server
/// that keeps sending is cut off, not written to disk to the end.
#[test]
fn f10_a_download_stops_at_the_declared_size() {
    const BODY: u64 = 64 << 20;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        // Waits a while for the one connection, so a client that never
        // connects ends the test instead of hanging it.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut s = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(_) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(_) => return None,
            }
        };
        s.set_nonblocking(false).unwrap();
        s.set_write_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        let mut req = [0u8; 4096];
        let _ = s.read(&mut req);
        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {BODY}\r\nConnection: close\r\n\r\n");
        let chunk = vec![b'x'; 1 << 16];
        let mut sent = 0u64;
        while sent < BODY {
            match s.write(&chunk) {
                Ok(n) => sent += n as u64,
                Err(_) => break,
            }
        }
        Some(sent)
    });
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("td");
    let release = td::Release {
        tag: "v9".into(),
        asset: ASSET.into(),
        size: 1000,
        sha256: "0".repeat(64),
        url: format!("http://127.0.0.1:{port}/{ASSET}"),
    };
    let http = crate::net::UreqHttp::new("m3-check");
    let r = td::install(&http, &root, &release);
    drop(http);
    assert!(r.is_err());
    let sent = server.join().unwrap().expect("the launcher never asked for the download");
    assert!(sent < BODY / 2, "the launcher took {sent} bytes of a download declared as {} bytes", release.size);
    let left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
}
