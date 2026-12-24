use super::*;

fn line(event: &str, payload: serde_json::Value) -> String {
    serde_json::json!({ "event": event, "payload": payload }).to_string()
}

#[test]
fn progress_lines_set_the_message_and_percent() {
    let mut r = Record::new(Kind::Install, "0.7", "main");
    apply_line(&mut r, &line("install-progress", serde_json::json!({"stage":"downloading","message":"Downloading textures: 10 of 100 files (3 of 30 MB)","percent":10})));
    assert_eq!(r.percent, Some(10));
    assert_eq!(r.sentence(), "Downloading textures: 10 of 100 files (3 of 30 MB) (10%)");
    let mut s = Record::new(Kind::Sync, "0.7", "main");
    apply_line(&mut s, &line("sync-progress", serde_json::json!({"stage":"downloading","message":"Downloading files...","current":25,"total":200})));
    assert_eq!(s.percent, Some(12));
    apply_line(&mut s, "not json at all");
    apply_line(&mut s, &line("something-else", serde_json::json!({"message":"x"})));
    assert_eq!(s.message, "Downloading files...", "other lines change nothing");
}

#[test]
fn the_result_line_ends_the_job_with_its_own_words() {
    let mut r = Record::new(Kind::Sync, "0.7", "main");
    apply_line(&mut r, &line("self-update", serde_json::json!({"message":"Texture downloader v2.0.8 checked against GitHub's sha256; it does this run."})));
    assert_eq!(r.self_update.as_deref(), Some("Texture downloader v2.0.8 checked against GitHub's sha256; it does this run."));
    apply_line(&mut r, &line("headless-result", serde_json::json!({"ok":true,"job":"sync","result":{"sync":{"files_downloaded":3,"files_deleted":1}}})));
    assert_eq!(r.state, State::Done);
    assert_eq!(r.sentence(), "The textures for Deluxe 0.7 are updated (3 files downloaded, 1 removed).");
    let mut quiet = Record::new(Kind::Sync, "0.7", "main");
    apply_line(&mut quiet, &line("headless-result", serde_json::json!({"ok":true,"result":{"sync":{"files_downloaded":0,"files_deleted":0}}})));
    assert_eq!(quiet.sentence(), "The textures for Deluxe 0.7 are up to date.");
    // Up to date means nothing downloaded AND nothing removed: either alone is an update.
    for (d, x) in [(2, 0), (0, 4)] {
        let mut one = Record::new(Kind::Sync, "0.7", "main");
        apply_line(&mut one, &line("headless-result", serde_json::json!({"ok":true,"result":{"sync":{"files_downloaded":d,"files_deleted":x}}})));
        assert_eq!(one.sentence(), format!("The textures for Deluxe 0.7 are updated ({d} files downloaded, {x} removed)."));
    }
    let mut bad = Record::new(Kind::Install, "0.7", "main");
    apply_line(&mut bad, &line("headless-result", serde_json::json!({"ok":false,"error":"Not enough free space."})));
    assert_eq!(bad.state, State::Failed);
    assert_eq!(bad.sentence(), "The textures for Deluxe 0.7 were not installed. Not enough free space.");
}

#[test]
fn a_job_s_times_are_the_wall_clock_s() {
    // The 30-minute hold after a failed or finished job counts from these.
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert!(now().abs_diff(wall) <= 2, "{} vs {}", now(), wall);
    let r = Record::new(Kind::Install, "0.7", "main");
    assert!(r.started.abs_diff(wall) <= 2, "{} vs {}", r.started, wall);
}

#[test]
fn a_new_step_is_written_at_once_and_counting_twice_a_second() {
    let mut r = Record::new(Kind::Install, "0.7", "main");
    r.message = "Checking what is already downloaded...".into();
    let quick = std::time::Duration::from_millis(10);
    // The check can come a moment after the listing, and then nothing for a while.
    assert!(worth_writing(&None, "Reading the texture pack's file list...", quick, &r), "a new step is written at once");
    r.message = "Downloading textures: 11 of 100 files".into();
    r.percent = Some(10);
    assert!(!worth_writing(&Some(10), "Downloading textures: 10 of 100 files", quick, &r), "only counting on, a moment later: not yet");
    assert!(worth_writing(&Some(10), "Downloading textures: 10 of 100 files", std::time::Duration::from_millis(600), &r));
    assert!(worth_writing(&Some(9), "Downloading textures: 10 of 100 files", quick, &r), "a new percent is");
}

#[test]
fn a_job_with_no_result_line_failed_or_was_stopped() {
    let mut r = Record::new(Kind::Install, "0.7", "main");
    finish(&mut r, Some(101), false);
    assert_eq!(r.state, State::Failed);
    assert!(r.error.as_deref().unwrap().contains("exit code 101"));
    let mut s = Record::new(Kind::Install, "0.7", "main");
    finish(&mut s, None, true);
    assert_eq!(s.state, State::Stopped);
    let mut done = Record::new(Kind::Sync, "0.7", "main");
    apply_line(&mut done, &line("headless-result", serde_json::json!({"ok":true,"result":{}})));
    finish(&mut done, Some(0), true);
    assert_eq!(done.state, State::Done, "a result line already ended it");
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mdl-texjobs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_running_record_with_no_launcher_running_it_reads_as_stopped() {
    let d = scratch("stale");
    write(&d, &Record::new(Kind::Install, "0.7", "main")).unwrap();
    assert_eq!(read(&d, true).unwrap().state, State::Running);
    let r = read(&d, false).unwrap();
    assert_eq!(r.state, State::Stopped);
    assert!(r.message.contains("Try again carries on"), "{}", r.message);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_job_s_command_line_is_headless_and_the_request() {
    let a = job_args(Kind::Sync, &["--target".into(), "penguinscreen2".into()]);
    assert_eq!(a, vec![OsString::from("--headless"), "sync".into(), "--target".into(), "penguinscreen2".into()]);
}

/// A stand-in downloader: a script that prints what the real one prints.
#[cfg(unix)]
fn fake_downloader(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("fake-downloader.sh");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
#[test]
fn a_real_run_reads_the_lines_and_keeps_the_record() {
    let d = scratch("run");
    let prog = fake_downloader(
        &d,
        r#"[ "$1" = --headless ] && [ "$2" = install ] || { echo "args: $*" >&2; exit 2; }
echo '{"event":"install-progress","payload":{"message":"Downloading textures: 1 of 2 files","percent":50}}'
echo 'a stray line'
echo '{"event":"headless-result","payload":{"ok":true,"job":"install","result":{}}}'
exit 0"#,
    );
    let mut started = None;
    let r = run(&prog, &job_args(Kind::Install, &[]), &d, Record::new(Kind::Install, "0.7", "main"), |pid| started = Some(pid), || false);
    assert!(started.is_some());
    assert_eq!(r.state, State::Done, "{r:?}");
    assert_eq!(read(&d, false).unwrap(), r, "the record on disk is the last state");
    assert_eq!(r.pid, None);
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(unix)]
#[test]
fn stop_ends_the_downloader_and_what_it_started() {
    let d = scratch("stop");
    let marker = d.join("child-still-running");
    // The stand-in starts a child of its own (as a downloader running a newer copy of itself does).
    let prog = fake_downloader(
        &d,
        &format!(
            r#"echo '{{"event":"install-progress","payload":{{"message":"Downloading","percent":1}}}}'
( sleep 3; touch '{}' ) &
sleep 30"#,
            marker.display()
        ),
    );
    let pid = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = pid.clone();
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = stopping.clone();
    let dd = d.clone();
    let worker = std::thread::spawn(move || {
        run(&prog, &job_args(Kind::Install, &[]), &dd, Record::new(Kind::Install, "0.7", "main"), move |p| *seen.lock().unwrap() = Some(p), move || flag.load(std::sync::atomic::Ordering::SeqCst))
    });
    let started = std::time::Instant::now();
    let p = loop {
        if let Some(p) = *pid.lock().unwrap() {
            break p;
        }
        assert!(started.elapsed().as_secs() < 10, "the stand-in never started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    std::thread::sleep(std::time::Duration::from_millis(300));
    stopping.store(true, std::sync::atomic::Ordering::SeqCst);
    stop(p);
    let r = worker.join().unwrap();
    assert_eq!(r.state, State::Stopped, "{r:?}");
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert!(!marker.exists(), "the stand-in's own child was stopped too");
    let _ = std::fs::remove_dir_all(&d);
}
