//! Tests for [`super`]: PenguinScreen2 releases found, checked and kept.
use super::*;
use crate::net::fake::FakeHttp;
use sha2::{Digest, Sha256};

const SRC: &str = "http://127.0.0.1:8765/repos/PenguinVRLab/PenguinScreen2/releases/latest";
const BASE: &str = "http://127.0.0.1:8765/dl";

fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

/// A stand-in PenguinScreen2 AppImage: holds `usr/bin/pscreen2-qt` and a
/// metainfo stamping `stamp`.
fn appimage(stamp: &str) -> Vec<u8> {
    let xml = format!("<component><releases><release version=\"{stamp}\"/></releases></component>");
    crate::appimage::stand_in_appimage_with(
        &[("usr/bin/pscreen2-qt", b"".as_slice()), ("usr/share/metainfo/net.pcsx2.PCSX2.metainfo.xml", xml.as_bytes())],
        b"#!/bin/sh\nexit 0\n",
        false,
    )
}

/// The smallest file `is_pe_program` reads as a Windows program.
fn pe(tag: &[u8]) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0] = b'M';
    b[1] = b'Z';
    b[0x3C] = 64;
    b.extend_from_slice(b"PE\0\0");
    b.extend_from_slice(tag);
    b
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut out);
        let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in files {
            z.start_file(*name, opts).unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }
    out.into_inner()
}

fn windows_zip(version: &str) -> Vec<u8> {
    let xml = format!("<component><releases><release version=\"{version}\"/></releases></component>");
    zip_of(&[
        ("PenguinScreen2/pscreen2-qt.exe", &pe(version.as_bytes())),
        ("PenguinScreen2/pscreen2-qt.metainfo.xml", xml.as_bytes()),
        ("PenguinScreen2/Qt6Core.dll", b"dll"),
        ("PenguinScreen2/resources/vr-mods/a.yaml", b"x: 1"),
    ])
}

/// A release JSON listing `files` (name, bytes) at the local origin.
fn release_json(tag: &str, files: &[(&str, &[u8])]) -> String {
    let assets: Vec<serde_json::Value> = files
        .iter()
        .map(|(n, b)| serde_json::json!({"name": n, "size": b.len(), "browser_download_url": format!("{BASE}/{tag}/{n}")}))
        .collect();
    serde_json::json!({"tag_name": tag, "assets": assets}).to_string()
}

struct Origin {
    http: FakeHttp,
}

/// An origin serving release `tag` with `program` under its asset name, a
/// `SHA256SUMS` built from `sums_of` (the bytes the list vouches for), and a
/// DEPENDENCIES.md stating `glibc`.
fn origin(tag: &str, os: Os, program: &[u8], sums_of: &[u8], glibc: &str) -> Origin {
    let name = asset_name(os, version_of_tag(tag));
    let sums = format!("{}  {name}\n{}  other.flatpak\n", sha(sums_of), "0".repeat(64));
    let deps = format!("# Dependencies\n\nRuns on {glibc} or newer.\n");
    let mut files: Vec<(&str, &[u8])> = vec![(&name, program), (SUMS_ASSET, sums.as_bytes())];
    if os == Os::Linux {
        files.push((DEPENDENCIES_ASSET, deps.as_bytes()));
    }
    let mut http = FakeHttp::default().reply(SRC, 200, release_json(tag, &files));
    for (n, b) in &files {
        http = http.reply(&format!("{BASE}/{tag}/{n}"), 200, b);
    }
    Origin { http }
}

/// The signature check of a Windows release, as a signed build passes it
/// (Wine has no PowerShell to ask).
fn signed(_: &Path) -> Result<()> {
    Ok(())
}

fn release_of(o: &Origin, os: Os) -> Release {
    latest(&o.http, SRC, os).unwrap()
}

/// One entry of a release list, with every file a system needs.
fn listed(tag: &str, os: Os, pre: bool, with_program: bool) -> serde_json::Value {
    let v = version_of_tag(tag).to_string();
    let mut names = vec![SUMS_ASSET.to_string(), DEPENDENCIES_ASSET.to_string(), format!("PenguinScreen2-{v}.flatpak")];
    if with_program {
        names.push(asset_name(os, &v));
    }
    let assets: Vec<serde_json::Value> =
        names.iter().map(|n| serde_json::json!({"name": n, "size": 1, "browser_download_url": format!("{BASE}/{tag}/{n}")})).collect();
    serde_json::json!({"tag_name": tag, "prerelease": pre, "draft": false, "assets": assets})
}

#[test]
fn a_pre_release_is_found_and_a_release_without_this_systems_file_is_passed_over() {
    for os in [Os::Linux, Os::Windows] {
        // Today's public state (2026-12-16): one pre-release holding only a Flatpak. Nothing to use, and it says which.
        let today = serde_json::json!([listed("v1.0-rc2", os, true, false)]).to_string();
        let e = parse_release(&today, SRC, os).unwrap_err().to_string();
        assert!(e.contains("v1.0-rc2") && e.contains("has no"), "{e}");
        // rc4 published as a pre-release beside it: found, although `releases/latest` would say there is none.
        let rc4 = serde_json::json!([listed("v1.0-rc4", os, true, true), listed("v1.0-rc2", os, true, false)]).to_string();
        assert_eq!(parse_release(&rc4, SRC, os).unwrap().version, "1.0-rc4");
        // A newer release that does not carry this system's file is passed over for the newest that does.
        let partial = serde_json::json!([listed("v1.0-rc5", os, true, false), listed("v1.0-rc4", os, true, true)]).to_string();
        assert_eq!(parse_release(&partial, SRC, os).unwrap().version, "1.0-rc4");
        // Once a full release carries the file, a later pre-release is not used.
        let full = serde_json::json!([listed("v1.1-rc1", os, true, true), listed("v1.0", os, false, true), listed("v1.0-rc4", os, true, true)]).to_string();
        assert_eq!(parse_release(&full, SRC, os).unwrap().version, "1.0");
    }
    assert!(parse_release("[]", SRC, Os::Linux).unwrap_err().to_string().contains("none is published"));
}

#[test]
fn m6_asset_names_are_exact_per_system() {
    assert_eq!(version_of_tag("v1.0-rc2"), "1.0-rc2");
    assert_eq!(asset_name(Os::Linux, "1.0"), "PenguinScreen2-1.0-x86_64.AppImage");
    assert_eq!(asset_name(Os::Windows, "1.0"), "PenguinScreen2-1.0-windows-x64.zip");
}

#[test]
fn m6_the_real_rc4_file_set_is_found_on_both_systems() {
    // The names PenguinScreen2's build wrote on 2026-12-14 (its SHA256SUMS lists
    // the first three), plus the DEPENDENCIES.md every release now carries.
    let files: &[(&str, &[u8])] = &[
        ("PenguinScreen2-1.0rc4.flatpak", b"f"),
        ("PenguinScreen2-1.0rc4-windows-x64.zip", b"z"),
        ("PenguinScreen2-1.0rc4-x86_64.AppImage", b"a"),
        (SUMS_ASSET, b"s"),
        (DEPENDENCIES_ASSET, b"glibc 2.35"),
    ];
    let body = release_json("v1.0rc4", files);
    let linux = parse_release(&body, SRC, Os::Linux).unwrap();
    assert_eq!(linux.version, "1.0rc4");
    assert_eq!(linux.program.name, "PenguinScreen2-1.0rc4-x86_64.AppImage");
    assert!(linux.dependencies.is_some());
    let windows = parse_release(&body, SRC, Os::Windows).unwrap();
    assert_eq!(windows.program.name, "PenguinScreen2-1.0rc4-windows-x64.zip");
    // Without DEPENDENCIES.md (as the rc4 files were built) Linux is refused.
    let no_deps = release_json("v1.0rc4", &files[..4]);
    let e = parse_release(&no_deps, SRC, Os::Linux).unwrap_err().to_string();
    assert!(e.contains("has no DEPENDENCIES.md"), "{e}");
}

#[test]
fn m6_a_release_without_this_systems_asset_or_its_checksums_is_refused() {
    // The real v1.0-rc2 shape: a flatpak and SHA256SUMS only.
    let body = release_json("v1.0-rc2", &[("PenguinScreen2-1.0-rc2.flatpak", b"f"), (SUMS_ASSET, b"s")]);
    let e = parse_release(&body, SRC, Os::Linux).unwrap_err().to_string();
    assert!(e.contains("has no PenguinScreen2-1.0-rc2-x86_64.AppImage"), "{e}");
    let e = parse_release(&body, SRC, Os::Windows).unwrap_err().to_string();
    assert!(e.contains("has no PenguinScreen2-1.0-rc2-windows-x64.zip"), "{e}");
    let no_sums = release_json("v1.0", &[("PenguinScreen2-1.0-windows-x64.zip", b"z")]);
    assert!(parse_release(&no_sums, SRC, Os::Windows).unwrap_err().to_string().contains("has no SHA256SUMS"));
    let no_deps = release_json("v1.0", &[("PenguinScreen2-1.0-x86_64.AppImage", b"a"), (SUMS_ASSET, b"s")]);
    assert!(parse_release(&no_deps, SRC, Os::Linux).unwrap_err().to_string().contains("DEPENDENCIES.md"));
    // Windows needs no DEPENDENCIES.md.
    let win = release_json("v1.0", &[("PenguinScreen2-1.0-windows-x64.zip", b"z"), (SUMS_ASSET, b"s")]);
    assert!(parse_release(&win, SRC, Os::Windows).unwrap().dependencies.is_none());
}

#[test]
fn m6_an_address_off_the_source_is_refused() {
    let mut v: serde_json::Value = serde_json::from_str(&release_json(
        "v1.0",
        &[("PenguinScreen2-1.0-windows-x64.zip", b"z"), (SUMS_ASSET, b"s")],
    ))
    .unwrap();
    v["assets"][0]["browser_download_url"] = "http://evil.example/PenguinScreen2-1.0-windows-x64.zip".into();
    assert!(parse_release(&v.to_string(), SRC, Os::Windows).unwrap_err().to_string().contains("not one of PenguinScreen2's own"));
    // From the default source, only PenguinScreen2's own GitHub downloads.
    let gh = |url: &str| {
        let mut v = v.clone();
        v["assets"][0]["browser_download_url"] = url.into();
        v["assets"][1]["browser_download_url"] = "https://github.com/PenguinVRLab/PenguinScreen2/releases/download/v1.0/SHA256SUMS".into();
        parse_release(&v.to_string(), DEFAULT_SOURCE, Os::Windows)
    };
    assert!(gh("https://github.com/PenguinVRLab/PenguinScreen2/releases/download/v1.0/PenguinScreen2-1.0-windows-x64.zip").is_ok());
    assert!(gh("https://github.com/someone/PenguinScreen2/releases/download/v1.0/PenguinScreen2-1.0-windows-x64.zip").is_err());
    assert!(gh("http://github.com/PenguinVRLab/PenguinScreen2/releases/download/v1.0/PenguinScreen2-1.0-windows-x64.zip").is_err());
}

#[test]
fn m6_sha256sums_lines_are_read_strictly() {
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    assert_eq!(sum_for(&format!("{a}  x.zip\n{b} *y.zip\n"), "y.zip").unwrap(), b);
    assert!(sum_for(&format!("{a}  x.zip\n"), "y.zip").is_err());
    assert!(sum_for(&format!("{a}  x.zip\n{b}  x.zip\n"), "x.zip").is_err());
    assert!(sum_for("abc  x.zip\n", "x.zip").is_err());
}

#[test]
fn m6_the_glibc_floor_is_read_and_an_older_machine_refused() {
    assert_eq!(glibc_floor("Needs glibc 2.35 or newer"), Some((2, 35)));
    assert_eq!(glibc_floor("- **glibc** >= 2.31\n"), Some((2, 31)));
    assert_eq!(glibc_floor("no floor here"), None);
    // The release's own file: the build machine's glibc comes first, the
    // measured floor ("or newer") second, and the measured floor wins.
    let real = "- Built against: ubuntu 22.04, glibc 2.35\n\n### Minimum C library\n\n\
                **glibc 2.34 or newer.** The highest version any bundled file requires is `GLIBC_2.34`\n";
    assert_eq!(glibc_floor(real), Some((2, 34)));
    assert!(check_glibc((2, 35), Some((2, 35))).is_ok());
    assert!(check_glibc((2, 35), Some((3, 0))).is_ok());
    assert!(check_glibc((2, 35), Some((2, 31))).unwrap_err().to_string().contains("needs glibc 2.35"));
    assert!(check_glibc((2, 35), None).is_err());
}

#[test]
fn m6_versions_order_with_release_candidates_before_their_release() {
    use std::cmp::Ordering::*;
    assert_eq!(compare_versions("1.0", "1.0-rc2"), Some(Greater));
    assert_eq!(compare_versions("1.0rc3", "1.0-rc2"), Some(Greater));
    assert_eq!(compare_versions("1.0.1", "1.0"), Some(Greater));
    assert_eq!(compare_versions("1.0", "1.0.0"), Some(Equal));
    assert_eq!(compare_versions("1.1", "1.10"), Some(Less));
    assert_eq!(compare_versions("1.0-dev.gabc", "1.0"), None);
}

#[test]
fn m6_a_dev_build_keeps_its_dev_stamp_as_written() {
    for stamp in ["1.0-dev.g0123456789ab", "1.0-dev.g0123456789ab-dirty"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("runtimes/penguinscreen2");
        let image = appimage(stamp);
        let o = origin("v1.0", Os::Linux, &image, &image, "glibc 2.17");
        let k = install_with(&o.http, &root, &release_of(&o, Os::Linux), Some((2, 35))).unwrap();
        assert_eq!(k.stamp.as_deref(), Some(stamp), "a dev build's stamp is recorded as its metainfo writes it");
    }
}

#[test]
fn m6_linux_a_release_is_kept_in_its_own_folder_offered_and_never_replaces_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("runtimes/penguinscreen2");
    let old = appimage("1.0");
    let o = origin("v1.0", Os::Linux, &old, &old, "glibc 2.17");
    // Offered before it is kept.
    let c = check(&o.http, SRC, &root, None, Os::Linux);
    assert!(c.offer && c.kept.is_empty() && c.latest.as_ref().unwrap().version == "1.0", "{c:?}");
    let k = install_with(&o.http, &root, &release_of(&o, Os::Linux), Some((2, 35))).unwrap();
    assert_eq!(k.program, root.join("1.0/PenguinScreen2-1.0-x86_64.AppImage"));
    assert_eq!(std::fs::read(&k.program).unwrap(), old);
    assert_eq!(k.asset_sha256, sha(&old));
    assert_eq!(k.stamp.as_deref(), Some("1.0"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&k.program).unwrap().permissions().mode() & 0o111, 0o111);
    }
    // Kept: no longer offered; asked again, the kept one is returned as is.
    assert!(!check(&o.http, SRC, &root, Some(&k.program), Os::Linux).offer);
    assert_eq!(install_with(&o.http, &root, &release_of(&o, Os::Linux), Some((2, 35))).unwrap(), k);
    // A newer release goes beside it; 1.0 is untouched and still the one in use.
    let new = appimage("1.1");
    let o2 = origin("v1.1", Os::Linux, &new, &new, "glibc 2.17");
    let c = check(&o2.http, SRC, &root, Some(&k.program), Os::Linux);
    assert!(c.offer && c.in_use.as_deref() == Some("1.0"), "{c:?}");
    let k2 = install_with(&o2.http, &root, &release_of(&o2, Os::Linux), Some((2, 35))).unwrap();
    assert_eq!(std::fs::read(&k.program).unwrap(), old);
    assert_eq!(kept(&root).iter().map(|k| k.version.as_str()).collect::<Vec<_>>(), ["1.0", "1.1"]);
    // The player picks; the one in use cannot be removed, the other can.
    assert_eq!(select(&root, "1.1").unwrap().program, k2.program);
    assert!(remove(&root, "1.1", Some(&k2.program)).unwrap_err().to_string().contains("the version you play with"));
    remove(&root, "1.0", Some(&k2.program)).unwrap();
    assert!(!root.join("1.0").exists() && k2.program.is_file());
    // A changed program is refused at selection.
    std::fs::write(&k2.program, b"changed").unwrap();
    assert!(select(&root, "1.1").unwrap_err().to_string().contains("sha256 changed"));
    // Nothing left behind but the kept folder.
    let names: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names, ["1.1"]);
}

/// The seeded faults the e2e also seeds: each refuses, and leaves no
/// version folder and nothing half-made.
#[test]
fn m6_linux_each_fault_refuses_and_keeps_nothing() {
    let good = appimage("1.0");
    let refuse = |o: &Origin, glibc: (u32, u32), why: &str| {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("rt");
        let e = install_with(&o.http, &root, &release_of(o, Os::Linux), Some(glibc)).unwrap_err().to_string();
        assert!(e.contains(why), "expected {why:?} in {e:?}");
        let left: Vec<_> = std::fs::read_dir(&root).map(|r| r.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
        assert!(left.is_empty(), "left behind: {left:?}");
    };
    // A wrong sha: SHA256SUMS vouches for other bytes.
    refuse(&origin("v1.0", Os::Linux, &good, b"other bytes", "glibc 2.17"), (2, 35), "does not match its SHA256SUMS line");
    // A truncated download: the origin sends fewer bytes than declared.
    let mut o = origin("v1.0", Os::Linux, &good, &good, "glibc 2.17");
    o.http = o.http.reply(&format!("{BASE}/v1.0/PenguinScreen2-1.0-x86_64.AppImage"), 200, &good[..good.len() / 2]);
    refuse(&o, (2, 35), "stopped at");
    // An older glibc: refused before the program is fetched (its address is
    // made unreachable to prove it).
    let mut o = origin("v1.0", Os::Linux, &good, &good, "glibc 2.39");
    o.http.replies.remove(&format!("{BASE}/v1.0/PenguinScreen2-1.0-x86_64.AppImage"));
    refuse(&o, (2, 35), "needs glibc 2.39");
    // Not PenguinScreen2: an AppImage that holds another program.
    let other = crate::appimage::stand_in_appimage(&["usr/bin/other-qt"], b"#!/bin/sh\n");
    if Os::this() == Some(Os::Linux) {
        refuse(&origin("v1.0", Os::Linux, &other, &other, "glibc 2.17"), (2, 35), "is not PenguinScreen2");
    }
    // A missing asset.
    let body = release_json("v1.0", &[(SUMS_ASSET, b"s"), (DEPENDENCIES_ASSET, b"glibc 2.17")]);
    assert!(parse_release(&body, SRC, Os::Linux).unwrap_err().to_string().contains("has no PenguinScreen2-1.0-x86_64.AppImage"));
}

#[test]
fn m6_a_folder_already_there_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rt");
    std::fs::create_dir_all(root.join("1.0")).unwrap();
    std::fs::write(root.join("1.0/mine.txt"), b"the player's").unwrap();
    let good = appimage("1.0");
    let o = origin("v1.0", Os::Linux, &good, &good, "glibc 2.17");
    let e = install_with(&o.http, &root, &release_of(&o, Os::Linux), Some((2, 35))).unwrap_err().to_string();
    assert!(e.contains("left untouched"), "{e}");
    assert_eq!(std::fs::read(root.join("1.0/mine.txt")).unwrap(), b"the player's");
}

#[test]
fn m6_windows_the_zip_is_unpacked_whole_and_kept_beside_older_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rt");
    let z = windows_zip("1.0");
    let o = origin("v1.0", Os::Windows, &z, &z, "");
    let k = install_checked(&o.http, &root, &release_of(&o, Os::Windows), None, &signed).unwrap();
    assert_eq!(k.program, root.join("1.0").join("PenguinScreen2").join("pscreen2-qt.exe"));
    assert_eq!(std::fs::read(&k.program).unwrap(), pe(b"1.0"));
    assert!(root.join("1.0/PenguinScreen2/Qt6Core.dll").is_file());
    assert!(root.join("1.0/PenguinScreen2/resources/vr-mods/a.yaml").is_file());
    assert_eq!(k.stamp.as_deref(), Some("1.0"), "the metainfo beside the exe gives its version");
    let z2 = windows_zip("1.1");
    let o2 = origin("v1.1", Os::Windows, &z2, &z2, "");
    let k2 = install_checked(&o2.http, &root, &release_of(&o2, Os::Windows), None, &signed).unwrap();
    assert_eq!(std::fs::read(&k.program).unwrap(), pe(b"1.0"), "1.0 untouched");
    assert!(k2.program.is_file());
    // A wrong sha is refused for the zip too.
    let o3 = origin("v1.2", Os::Windows, &windows_zip("1.2"), b"else", "");
    assert!(install_checked(&o3.http, &root, &release_of(&o3, Os::Windows), None, &signed).is_err());
    assert!(!root.join("1.2").exists());
}

#[test]
fn m6_windows_an_unsafe_or_wrong_zip_is_refused() {
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (zip_of(&[("../evil.exe", b"x"), ("pscreen2-qt.exe", &pe(b""))]), "unsafe name"),
        (zip_of(&[("a/pscreen2-qt.exe", &pe(b"")), ("b/pscreen2-qt.exe", &pe(b""))]), "more than one"),
        (zip_of(&[("readme.txt", b"x")]), "holds no pscreen2-qt.exe"),
        (zip_of(&[("pscreen2-qt.exe", b"not a program")]), "not a Windows program"),
    ];
    for (i, (z, why)) in cases.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("rt");
        let o = origin("v1.0", Os::Windows, &z, &z, "");
        let e = install_checked(&o.http, &root, &release_of(&o, Os::Windows), None, &signed).unwrap_err().to_string();
        let ok = e.contains(why) || (why == "not a Windows program" && e.contains("not PenguinScreen2"));
        assert!(ok, "case {i}: expected {why:?} in {e:?}");
        assert!(!dir.path().join("evil.exe").exists());
        let left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(left.is_empty(), "case {i} left {left:?}");
    }
}

/// Windows only: a kept version
/// whose program is held open (a running PenguinScreen2 holds its exe) does
/// not stop a new version installing beside it, and a removal of it fails
/// whole, leaving it as it was.
#[cfg(windows)]
#[test]
fn m6_windows_a_held_version_stays_whole_while_another_installs() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rt");
    let z = windows_zip("1.0");
    let o = origin("v1.0", Os::Windows, &z, &z, "");
    let k = install_checked(&o.http, &root, &release_of(&o, Os::Windows), None, &signed).unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&k.program).unwrap();
    let z2 = windows_zip("1.1");
    let o2 = origin("v1.1", Os::Windows, &z2, &z2, "");
    let k2 = install_checked(&o2.http, &root, &release_of(&o2, Os::Windows), None, &signed).unwrap();
    assert!(k2.program.is_file());
    let e = remove(&root, "1.0", Some(&k2.program)).unwrap_err().to_string();
    assert!(e.contains("left as it was"), "{e}");
    assert!(root.join("1.0/PenguinScreen2/Qt6Core.dll").is_file() && k.program.is_file(), "the held version is whole");
    drop(held);
    remove(&root, "1.0", Some(&k2.program)).unwrap();
    assert!(!root.join("1.0").exists());
}

/// A positive control for the glibc check: this machine's glibc is read.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn m6_this_machines_glibc_is_read() {
    let g = local_glibc().expect("getconf GNU_LIBC_VERSION answers on glibc");
    assert!(g >= (2, 17), "{g:?}");
}

#[test]
fn m6_the_asset_patterns_are_the_decided_shapes() {
    assert_eq!(LINUX_ASSET_PATTERN.replace("{version}", "1.0"), "PenguinScreen2-1.0-x86_64.AppImage");
    assert_eq!(WINDOWS_ASSET_PATTERN.replace("{version}", "1.0rc3"), "PenguinScreen2-1.0rc3-windows-x64.zip");
}

#[test]
fn m6_windows_a_vr_only_zip_is_refused_with_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rt");
    let z = zip_of(&[("PenguinScreen2/pscreen2-qt-vr.exe", &pe(b"vr")), ("PenguinScreen2/Qt6Core.dll", b"dll")]);
    let o = origin("v1.0", Os::Windows, &z, &z, "");
    let e = install_checked(&o.http, &root, &release_of(&o, Os::Windows), None, &signed).unwrap_err().to_string();
    assert!(e.contains("VR-only build (pscreen2-qt-vr.exe)"), "{e}");
    assert!(std::fs::read_dir(&root).unwrap().next().is_none());
}

#[test]
fn m6_windows_signatures_are_judged_by_status_and_subject_never_a_thumbprint() {
    assert_eq!(subject_cn("CN=Patrick Carey, O=Patrick Carey, L=Springfield, S=Example State, C=US").as_deref(), Some("Patrick Carey"));
    assert_eq!(subject_cn("O=X, CN=\"Carey, Patrick\", C=US").as_deref(), Some("Carey, Patrick"));
    assert_eq!(subject_cn("O=Nobody"), None);
    let good = "CN=Patrick Carey, O=Patrick Carey, C=US";
    let ok = format!("Valid\t{good}\tC:\\k\\pscreen2-qt.exe\r\nValid\t{good}\tC:\\k\\Qt6Core.dll\r\n");
    assert!(judge_signatures(&ok).is_ok());
    let unsigned = format!("Valid\t{good}\tC:\\k\\pscreen2-qt.exe\nNotSigned\t\tC:\\k\\Qt6Core.dll\n");
    assert!(judge_signatures(&unsigned).unwrap_err().to_string().contains("Qt6Core.dll in this PenguinScreen2 is not validly signed"));
    let other = "Valid\tCN=Patrick Careyy, C=US\tC:\\k\\pscreen2-qt.exe\n";
    assert!(judge_signatures(other).unwrap_err().to_string().contains("not by Patrick Carey"));
    let expired = format!("HashMismatch\t{good}\tC:\\k\\pscreen2-qt.exe\n");
    assert!(judge_signatures(&expired).is_err());
    assert!(judge_signatures("").is_err(), "no report is no check");
    assert!(judge_signatures(&format!("Valid\t{good}\tC:\\k\\Qt6Core.dll\n")).is_err(), "the program must be among them");
}

/// The rc4 Windows zip carries the
/// Visual C++ runtime beside the program, signed by Microsoft: 39 of 44
/// binaries are ours, these 5 are Microsoft's. They are accepted under their
/// own names, beside the program, Valid, with Microsoft's subject; nothing
/// else Microsoft signed is, and a stranger never is.
#[test]
fn windows_the_visual_cpp_runtime_beside_the_program_may_be_signed_by_microsoft() {
    let ours = "CN=Patrick Carey, O=Patrick Carey, L=Springfield, S=Example State, C=US";
    let ms = "CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
    let ms_compat = "CN=Microsoft Windows Software Compatibility Publisher, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
    let k = "C:\\k\\PenguinScreen2-1.0rc4-windows-x64";
    let real = format!(
        "Valid\t{ours}\t{k}\\pscreen2-qt.exe\r\nValid\t{ours}\t{k}\\Qt6Core.dll\r\nValid\t{ours}\t{k}\\platforms\\qwindows.dll\r\n\
         Valid\t{ms}\t{k}\\msvcp140.dll\r\nValid\t{ms}\t{k}\\vcruntime140.dll\r\nValid\t{ms}\t{k}\\vcruntime140_1.dll\r\n\
         Valid\t{ms_compat}\t{k}\\msvcp140_1.dll\r\nValid\t{ms_compat}\t{k}\\MSVCP140_2.DLL\r\n"
    );
    judge_signatures(&real).expect("the rc4 layout is accepted");
    let refuse = |report: String, why: &str| {
        let e = judge_signatures(&report).unwrap_err().to_string();
        assert!(e.contains(why) && e.contains("Nothing was installed."), "{why}: {e}");
    };
    let with = |line: String| format!("{real}{line}\r\n");
    // Microsoft's signature on anything but the runtime: refused.
    refuse(with(format!("Valid\t{ms}\t{k}\\Qt6Gui.dll")), "Qt6Gui.dll is signed by Microsoft, which is accepted only for the Visual C++ runtime");
    refuse(with(format!("Valid\t{ms}\t{k}\\pscreen2-qt.exe")), "pscreen2-qt.exe is signed by Microsoft, which is accepted only");
    // The runtime's name somewhere else in the tree: refused.
    refuse(with(format!("Valid\t{ms}\t{k}\\plugins\\msvcp140.dll")), "msvcp140.dll is signed by Microsoft but is not beside pscreen2-qt.exe");
    // A runtime file signed by a stranger, or by a look-alike: refused.
    refuse(with(format!("Valid\tCN=Somebody, O=Somebody\t{k}\\vcruntime140.dll")), "vcruntime140.dll in this PenguinScreen2 is signed by");
    refuse(with(format!("Valid\tCN=Microsoft Windows, O=Not Microsoft\t{k}\\msvcp140.dll")), "msvcp140.dll in this PenguinScreen2 is signed by");
    refuse(with(format!("Valid\tCN=Microsoft Windows Publisher, O=Microsoft Corporation\t{k}\\msvcp140.dll")), "msvcp140.dll in this PenguinScreen2 is signed by");
    refuse(with(format!("Valid\tO=Microsoft Corporation\t{k}\\msvcp140.dll")), "msvcp140.dll in this PenguinScreen2 is signed by");
    // Microsoft's own subject with a bad verdict: refused before anything else.
    refuse(with(format!("HashMismatch\t{ms}\t{k}\\msvcp140.dll")), "msvcp140.dll in this PenguinScreen2 is not validly signed");
    refuse(with(format!("NotSigned\t\t{k}\\msvcp140_1.dll")), "msvcp140_1.dll in this PenguinScreen2 is not validly signed");
    // The runtime alone is no release: the program must be there.
    refuse(format!("Valid\t{ms}\t{k}\\msvcp140.dll\r\n"), "pscreen2-qt.exe not among them");
    // The subject reader: the O, quoted values, the first one wins.
    assert_eq!(subject_attr(ms, "O").as_deref(), Some("Microsoft Corporation"));
    assert_eq!(subject_attr("CN=\"Microsoft Windows\", O=\"Microsoft Corporation\"", "O").as_deref(), Some("Microsoft Corporation"));
    assert_eq!(subject_attr("CN=x, O=a, O=b", "O").as_deref(), Some("a"));
    assert_eq!(subject_attr("CN=x", "O"), None);
}

/// Windows only: a release whose signature check refuses is not kept, and
/// the system check itself fails closed when it cannot ask Windows (under
/// Wine there is no PowerShell) or the binaries are unsigned.
#[cfg(windows)]
#[test]
fn m6_windows_an_unsigned_or_unchecked_release_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rt");
    let z = windows_zip("1.0");
    let o = origin("v1.0", Os::Windows, &z, &z, "");
    let no = |_: &Path| -> Result<()> { Err(refused("not signed")) };
    assert!(install_checked(&o.http, &root, &release_of(&o, Os::Windows), None, &no).is_err());
    assert!(std::fs::read_dir(&root).unwrap().next().is_none(), "nothing kept");
    // The real check on unsigned stand-ins: refused either way.
    let e = install(&o.http, &root, &release_of(&o, Os::Windows)).unwrap_err().to_string();
    assert!(e.contains("signed") || e.contains("signatures"), "{e}");
    assert!(std::fs::read_dir(&root).unwrap().next().is_none(), "nothing kept");
}

/// A release for this computer's own system is checked by its file type
/// too: a script named like the AppImage asset says nothing in its bytes, so
/// the picker's name backstop alone would pass it. It is refused, and nothing
/// is left behind.
#[cfg(target_os = "linux")]
#[test]
fn m6_a_same_os_release_that_is_not_an_appimage_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("runtimes/penguinscreen2");
    let script = b"#!/bin/sh\nexit 0\n".to_vec();
    let o = origin("v1.0", Os::Linux, &script, &script, "glibc 2.17");
    let e = install_with(&o.http, &root, &release_of(&o, Os::Linux), Some((2, 35))).unwrap_err().to_string();
    assert!(e.contains("is not an AppImage"), "expected the file-type refusal, got {e:?}");
    let left: Vec<_> = std::fs::read_dir(&root).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    assert!(left.is_empty(), "a refused release leaves nothing: {left:?}");
}

#[test]
fn m6_a_hyphen_release_candidate_is_found_by_its_own_names() {
    // Since 2026-12-15 release candidates are spelled 1.0-rc4: tag v1.0-rc4,
    // files PenguinScreen2-1.0-rc4-*. The tag minus "v" is the file version.
    let body = release_json(
        "v1.0-rc4",
        &[("PenguinScreen2-1.0-rc4-x86_64.AppImage", b"a"), (SUMS_ASSET, b"s"), (DEPENDENCIES_ASSET, b"glibc 2.35 or newer")],
    );
    let r = parse_release(&body, SRC, Os::Linux).unwrap();
    assert_eq!(r.version, "1.0-rc4");
    assert_eq!(r.program.name, "PenguinScreen2-1.0-rc4-x86_64.AppImage");
    assert_eq!(compare_versions("1.0-rc4", "1.0rc3"), Some(std::cmp::Ordering::Greater));
    assert_eq!(compare_versions("1.0", "1.0-rc4"), Some(std::cmp::Ordering::Greater));
    assert!(crate::ps2_version::stamp_is_1_0_or_later("1.0-rc4"));
}
