//! A settings save that fails, is killed, or races another save never loses
//! the settings file.
//!
//! Five cases (S1b, S2, S3, S6, S7): a failed write, a killed save and racing saves. It uses only
//! the public API and literal schema strings. A failed save runs in a child
//! copy of this test binary with a file-size limit of 0 (every write that
//! grows a file fails, like a full disk). What a crash leaves is read by a
//! second thread while saves run. Unix only: the faults are Unix ones.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use mdl_core::settings::Settings;

const SEED_FILE: &str = r#"{
  "schema": "mdl.settings.v1",
  "automatic_updates": false,
  "runtime_exe": "/opt/ps2/pcsx2-qt",
  "game_path": "/games/Madden 09.iso",
  "texture_mods": ["Clean HUD", "Classic Fields"]
}"#;
const CHILD_DIR: &str = "STEP5A_SETTINGS_CHILD_DIR";

fn child_dir() -> Option<PathBuf> {
    std::env::var_os(CHILD_DIR).map(PathBuf::from)
}

fn child(test: &str, dir: &Path, size_limit_zero: bool) -> Command {
    let exe = std::env::current_exe().unwrap();
    let mut cmd = if size_limit_zero {
        let mut c = Command::new("/bin/bash");
        c.arg("-c").arg(r#"trap '' XFSZ; ulimit -f 0; exec "$0" "$@""#).arg(&exe);
        c
    } else {
        Command::new(&exe)
    };
    cmd.args(["--exact", test, "--nocapture", "--test-threads=1"]).env(CHILD_DIR, dir);
    cmd
}

fn change_and_save(path: &Path) -> String {
    match Settings::load(path) {
        Err(e) => format!("load Err({e})"),
        Ok(mut s) => {
            s.automatic_updates = Some(true);
            match s.save(path) {
                Ok(()) => "save Ok".into(),
                Err(e) => format!("save Err({e})"),
            }
        }
    }
}

/// S1b: a later save fails part way (a full disk). The file keeps the last
/// good save.
#[test]
fn s1b_a_save_that_fails_part_way_leaves_the_last_good_file() {
    if let Some(dir) = child_dir() {
        println!("CHILD {}", change_and_save(&dir.join("settings.json")));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, SEED_FILE).unwrap();
    Settings::load(&path).unwrap().save(&path).unwrap();
    let good = std::fs::read(&path).unwrap();
    let out = child("s1b_a_save_that_fails_part_way_leaves_the_last_good_file", dir.path(), true)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let after = std::fs::read(&path).unwrap();
    println!(
        "MEASURE s1b: child {:?}; file {} bytes before, {} after; loads: {}",
        said.lines().find(|l| l.starts_with("CHILD")),
        good.len(),
        after.len(),
        Settings::load(&path).is_ok()
    );
    assert!(said.contains("CHILD save Err"), "the child's save must have failed: {said}");
    assert_eq!(after, good, "a failed save must leave the last good file");
}

/// S2: a folder that allows no new file while settings.json itself is
/// writable. The save goes ahead in place.
#[test]
fn s2_a_folder_that_allows_no_new_file_never_stops_the_save() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, SEED_FILE).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.path().join("probe"), b"x").is_ok() {
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("SKIPPED: running as root, a read-only folder cannot be made");
        return;
    }
    let first = change_and_save(&path);
    let loaded = Settings::load(&path);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    println!("MEASURE s2: save: {first}; load ok: {}", loaded.is_ok());
    assert_eq!(first, "save Ok");
    let loaded = loaded.unwrap();
    assert_eq!(loaded.automatic_updates, Some(true));
    assert_eq!(loaded.schema, "mdl.settings.v1");
}

/// S6: two saves at once, 300 times. The file always loads.
#[test]
fn s6_concurrent_saves_never_leave_an_unreadable_file() {
    let (mut unreadable, mut errors) = (0, 0);
    let trials = 300;
    for _ in 0..trials {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, SEED_FILE).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let savers: Vec<_> = (0..2)
            .map(|i| {
                let (p, b) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let mut s = Settings::load(&p).unwrap();
                    s.automatic_updates = Some(i == 0);
                    b.wait();
                    s.save(&p).is_ok()
                })
            })
            .collect();
        for s in savers {
            if !s.join().unwrap() {
                errors += 1;
            }
        }
        if Settings::load(&path).is_err() {
            unreadable += 1;
        }
    }
    println!("MEASURE s6: trials={trials} unreadable={unreadable} save-errors={errors}");
    assert_eq!((unreadable, errors), (0, 0));
}

/// A large settings file, so a save takes long enough to be seen part way.
fn large_file() -> String {
    let mods: Vec<String> = (0..20_000).map(|i| format!("\"mod number {i:06}\"")).collect();
    SEED_FILE.replace(
        r#"["Clean HUD", "Classic Fields"]"#,
        &format!("[{}]", mods.join(", ")),
    )
}

/// S3 and S7: what a crash would leave. A process killed at any moment leaves
/// the files as they are at that moment (the page cache survives a kill), so
/// another thread reads the file over and over while two saves run, 300
/// times. It must never see a settings file that is empty or cut short.
#[test]
fn s3_s7_no_moment_of_a_save_shows_a_broken_file() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    let original = Arc::new(large_file());
    let torn_file = Arc::new(AtomicUsize::new(0));
    let looks = Arc::new(AtomicUsize::new(0));
    let trials = 300;
    for _ in 0..trials {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, original.as_bytes()).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let watcher = {
            let path = path.clone();
            let stop = stop.clone();
            let (torn_file, looks) = (torn_file.clone(), looks.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    looks.fetch_add(1, Ordering::Relaxed);
                    if let Ok(b) = std::fs::read(&path) {
                        let text = String::from_utf8_lossy(&b);
                        let t = text.trim();
                        if !(t.starts_with('{') && t.ends_with('}')) {
                            torn_file.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            })
        };
        let mut s = Settings::load(&path).unwrap();
        s.save(&path).unwrap();
        s.automatic_updates = Some(true);
        s.save(&path).unwrap();
        stop.store(true, Ordering::SeqCst);
        watcher.join().unwrap();
        assert!(Settings::load(&path).is_ok());
    }
    let (f, l) = (torn_file.load(Ordering::SeqCst), looks.load(Ordering::SeqCst));
    println!("MEASURE s3-s7: trials={trials} looks={l} torn-settings-seen={f}");
    assert_eq!(f, 0);
}
