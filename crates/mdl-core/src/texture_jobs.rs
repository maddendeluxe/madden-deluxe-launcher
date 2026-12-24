//! Texture jobs in the background: the texture downloader run with no window
//! (`--headless install` or `--headless sync`, see the downloader's
//! `--help`), its progress lines read into a record the Play page shows.
//!
//! The downloader prints one JSON line per message,
//! `{"event":"<event>","payload":{...}}`, and ends with a `headless-result`
//! line (`ok`, and the `error` when it failed). This module keeps what the
//! player needs from that: what runs, how far it is, the last message, and how
//! it ended. The record is a file in the launcher's data folder, so a reopened
//! launcher shows how the last job ended.
//!
//! The downloader updates itself as a step of its own run; this module only
//! passes on what it says about that.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// The record of the last texture job, in the launcher's data folder.
pub const RECORD_FILE: &str = "texture-job.json";
/// The downloader's standard error (its debug log) for the last job, beside the record.
pub const LOG_FILE: &str = "texture-job.log";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Install,
    Sync,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Install => "install",
            Kind::Sync => "sync",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Done,
    Failed,
    Stopped,
}

/// What the Play page shows about the last texture job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub kind: Kind,
    /// The Deluxe version the textures are for.
    pub version: String,
    /// The texture release asked for (`main`, a tag or a commit).
    pub release: String,
    pub state: State,
    /// Seconds since 1970 (UTC).
    pub started: u64,
    #[serde(default)]
    pub finished: Option<u64>,
    #[serde(default)]
    pub percent: Option<u32>,
    /// The downloader's last message, or how the job ended.
    #[serde(default)]
    pub message: String,
    /// Why it failed, in the downloader's words.
    #[serde(default)]
    pub error: Option<String>,
    /// What the downloader said about updating itself, when it said anything.
    #[serde(default)]
    pub self_update: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Record {
    pub fn new(kind: Kind, version: &str, release: &str) -> Self {
        Record {
            kind,
            version: version.to_string(),
            release: release.to_string(),
            state: State::Running,
            started: now(),
            finished: None,
            percent: None,
            message: match kind {
                Kind::Install => format!("Installing the textures for Deluxe {version}…"),
                Kind::Sync => format!("Updating the textures for Deluxe {version}…"),
            },
            error: None,
            self_update: None,
            pid: None,
        }
    }

    /// The sentence for the Play page.
    pub fn sentence(&self) -> String {
        match self.state {
            State::Running => match self.percent {
                Some(p) => format!("{} ({p}%)", self.message.trim_end_matches(['.', '…'])),
                None => self.message.clone(),
            },
            State::Done | State::Stopped => self.message.clone(),
            State::Failed => match &self.error {
                Some(e) => format!("{} {e}", self.message),
                None => self.message.clone(),
            },
        }
    }
}

pub fn record_path(data_root: &Path) -> PathBuf {
    data_root.join(RECORD_FILE)
}

/// The last job's record. One the file says is running but no launcher runs
/// now (`running_here` false: the launcher was closed or stopped while it ran)
/// is read as stopped.
pub fn read(data_root: &Path, running_here: bool) -> Option<Record> {
    let mut r: Record = serde_json::from_str(&std::fs::read_to_string(record_path(data_root)).ok()?).ok()?;
    if r.state == State::Running && !running_here {
        r.state = State::Stopped;
        r.message = "The texture job stopped when the launcher closed. Try again carries on from where it stopped.".to_string();
        r.percent = None;
    }
    Some(r)
}

pub fn write(data_root: &Path, record: &Record) -> std::io::Result<()> {
    std::fs::create_dir_all(data_root)?;
    let tmp = data_root.join(format!("{RECORD_FILE}.tmp"));
    let text = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, record_path(data_root))
}

/// Take one line of the downloader's output into `r`. Lines that are not the
/// downloader's JSON (or events it does not need) change nothing.
pub fn apply_line(r: &mut Record, line: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else { return };
    let payload = &v["payload"];
    let text = |key: &str| payload[key].as_str().map(str::to_string);
    match v["event"].as_str() {
        Some("install-progress") => {
            if let Some(m) = text("message") {
                r.message = m;
            }
            if let Some(p) = payload["percent"].as_u64() {
                r.percent = Some(p.min(100) as u32);
            }
        }
        Some("sync-progress") => {
            if let Some(m) = text("message") {
                r.message = m;
            }
            match (payload["current"].as_u64(), payload["total"].as_u64()) {
                (Some(c), Some(t)) if t > 0 => r.percent = Some((c.min(t) * 100 / t) as u32),
                _ => {}
            }
        }
        Some("self-update") => {
            if let Some(m) = text("message") {
                r.self_update = Some(m.clone());
                r.message = m;
            }
        }
        Some("headless-result") => {
            r.finished = Some(now());
            r.pid = None;
            if payload["ok"].as_bool() == Some(true) {
                r.state = State::Done;
                r.percent = Some(100);
                r.error = None;
                let res = &payload["result"];
                r.message = match r.kind {
                    Kind::Install => format!("The textures for Deluxe {} are installed.", r.version),
                    Kind::Sync => {
                        let d = res["sync"]["files_downloaded"].as_u64().unwrap_or(0);
                        let x = res["sync"]["files_deleted"].as_u64().unwrap_or(0);
                        if d == 0 && x == 0 {
                            format!("The textures for Deluxe {} are up to date.", r.version)
                        } else {
                            format!("The textures for Deluxe {} are updated ({d} files downloaded, {x} removed).", r.version)
                        }
                    }
                };
            } else {
                r.state = State::Failed;
                r.percent = None;
                r.message = match r.kind {
                    Kind::Install => format!("The textures for Deluxe {} were not installed.", r.version),
                    Kind::Sync => format!("The textures for Deluxe {} were not updated.", r.version),
                };
                r.error = Some(text("error").unwrap_or_else(|| "The texture downloader gave no reason.".to_string()));
            }
        }
        _ => {}
    }
}

/// After the downloader exited: a job it never ended with a result line
/// failed, or was stopped when `stopped` (the player pressed Stop).
pub fn finish(r: &mut Record, exit_code: Option<i32>, stopped: bool) {
    r.pid = None;
    if r.state != State::Running {
        return;
    }
    r.finished = Some(now());
    r.percent = None;
    if stopped {
        r.state = State::Stopped;
        r.message = "The texture job was stopped. Try again carries on from where it stopped.".to_string();
    } else {
        r.state = State::Failed;
        r.error = Some(match exit_code {
            Some(c) => format!("The texture downloader stopped (exit code {c}) without saying why."),
            None => "The texture downloader was stopped from outside.".to_string(),
        });
        r.message = match r.kind {
            Kind::Install => format!("The textures for Deluxe {} were not installed.", r.version),
            Kind::Sync => format!("The textures for Deluxe {} were not updated.", r.version),
        };
    }
}

/// The downloader's command line for a job: `--headless <kind>` then the
/// launcher's request (`--target penguinscreen2 ...`).
pub fn job_args(kind: Kind, request: &[OsString]) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec!["--headless".into(), kind.word().into()];
    a.extend(request.iter().cloned());
    a
}

/// Run a job to its end: start `program` with `args`, keep `r` (written to
/// `data_root` as it changes, and passed to `on_start` with the process id),
/// and return how it ended. `stopped` says whether Stop was pressed.
pub fn run(
    program: &Path,
    args: &[OsString],
    data_root: &Path,
    mut r: Record,
    on_start: impl FnOnce(u32),
    stopped: impl Fn() -> bool,
) -> Record {
    let mut cmd = std::process::Command::new(program);
    crate::child_env::apply(&mut cmd);
    cmd.args(args)
        .current_dir(program.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped());
    match std::fs::File::create(data_root.join(LOG_FILE)) {
        Ok(log) => cmd.stderr(log),
        Err(_) => cmd.stderr(std::process::Stdio::null()),
    };
    #[cfg(unix)]
    {
        // Its own process group, so Stop reaches a newer copy it started too.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    // A program written a moment ago can still be held open by a process another thread is
    // starting ("text file busy", ETXTBSY on Linux): started again a few times.
    let mut spawned = cmd.spawn();
    for _ in 0..5 {
        match &spawned {
            Err(e) if e.raw_os_error() == Some(26) && cfg!(unix) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                spawned = cmd.spawn();
            }
            _ => break,
        }
    }
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            r.state = State::Failed;
            r.finished = Some(now());
            r.error = Some(format!("The texture downloader at {} could not be started: {e}", program.display()));
            let _ = write(data_root, &r);
            return r;
        }
    };
    r.pid = Some(child.id());
    let _ = write(data_root, &r);
    on_start(child.id());
    if let Some(out) = child.stdout.take() {
        let mut last_written = (r.percent, r.message.clone(), std::time::Instant::now());
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            apply_line(&mut r, &line);
            if worth_writing(&last_written.0, &last_written.1, last_written.2.elapsed(), &r) {
                let _ = write(data_root, &r);
                last_written = (r.percent, r.message.clone(), std::time::Instant::now());
            }
        }
    }
    let code = child.wait().ok().and_then(|s| s.code());
    finish(&mut r, code, stopped());
    let _ = write(data_root, &r);
    r
}

/// Whether a changed record is written now: a new percent, the end, or a new step (the
/// message's words before its numbers, so "Checking what is already downloaded" shows even when
/// the next message comes long after); a message that only counts on is written at most twice a
/// second.
pub fn worth_writing(percent: &Option<u32>, message: &str, since: std::time::Duration, r: &Record) -> bool {
    let step = |m: &str| m.split(|c: char| c.is_ascii_digit() || c == ':').next().unwrap_or("").trim().to_string();
    r.percent != *percent
        || r.state != State::Running
        || step(&r.message) != step(message)
        || (r.message != message && since.as_millis() >= 500)
}

/// Stop a job's downloader and anything it started (a newer copy of itself).
pub fn stop(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill").args(["-TERM", "--", &format!("-{pid}")]).status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .status();
    }
}

#[cfg(test)]
#[path = "texture_jobs_tests.rs"]
mod tests;
