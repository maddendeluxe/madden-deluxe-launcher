//! Starting the emulator: the PenguinScreen2 command line and launch, the
//! check that no copy of the emulator is already running, and the game build
//! a launch request names.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::platform::{Error, ExitKind, Platform, ProcessHandle, Result};

/// Which game build to boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameBuild {
    /// Played on this machine.
    Offline,
    /// Played online. Not offered by the Madden launcher.
    Online,
}

/// Everything a PenguinScreen2 launch is told on its command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PenguinScreen2Launch {
    /// The launcher-managed folder. PenguinScreen2 keeps its profile in
    /// `<this>/PenguinScreen2`.
    pub data_dir: PathBuf,
    /// Where the emulator writes its log for this session.
    pub log_file: PathBuf,
    pub fullscreen: bool,
    pub image: PathBuf,
    /// The texture pack option and its folder
    /// ([`crate::mods::penguinscreen2::launch_pack_args_for`]), empty unless
    /// the build accepts it (PenguinScreen2 1.0 or later). Passed before `--`.
    pub pack_args: Vec<OsString>,
}

/// The flags of a PenguinScreen2 launch.
///
/// `-datapath` puts the whole profile in the launcher's folder, never the
/// player's own. `-batch` makes closing the window end the program.
/// `-logfile` is where the launcher reads the serial and CRC of what booted.
/// `--` ends the flags, so an image whose name starts with `-` is still an
/// image. PenguinScreen2 answers an unknown flag with a dialog and refuses to
/// start, so nothing else is ever passed: no other emulator's flag, no `--vr`
/// (without it the emulator runs flat). The one exception is `pack_args`
/// (`-texturepack <folder>`), which the caller fills only for a build that
/// takes it.
pub fn penguinscreen2_args(launch: &PenguinScreen2Launch) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-datapath".into(),
        launch.data_dir.clone().into_os_string(),
        "-batch".into(),
        "-logfile".into(),
        launch.log_file.clone().into_os_string(),
    ];
    if launch.fullscreen {
        args.push("-fullscreen".into());
    }
    args.extend(launch.pack_args.iter().cloned());
    args.push("--".into());
    args.push(launch.image.clone().into_os_string());
    args
}

/// Start PenguinScreen2. No environment is added: the launch has no match
/// context and the emulator needs none.
pub fn launch_penguinscreen2(
    platform: &Platform,
    runtime_exe: &Path,
    launch: &PenguinScreen2Launch,
) -> Result<ProcessHandle> {
    // The emulator is started in its own folder, so every path it is given,
    // and the program itself, is made absolute against the launcher's own
    // working folder first. A relative one would be looked for in the
    // emulator's folder instead.
    let absolute = |p: &Path| std::path::absolute(p).map_err(|source| Error::Io { path: p.to_path_buf(), source });
    let runtime_exe = &absolute(runtime_exe)?;
    let launch = &PenguinScreen2Launch {
        data_dir: absolute(&launch.data_dir)?,
        log_file: absolute(&launch.log_file)?,
        fullscreen: launch.fullscreen,
        image: absolute(&launch.image)?,
        pack_args: launch.pack_args.clone(),
    };
    if !runtime_exe.exists() {
        return Err(Error::Io {
            path: runtime_exe.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "the PenguinScreen2 program is not there"),
        });
    }
    // PenguinScreen2's flags only reach PenguinScreen2, and only a copy that
    // reads -datapath.
    refuse_unless_penguinscreen2(runtime_exe)?;
    refuse_portable_penguinscreen2(runtime_exe)?;
    platform.processes.spawn(
        runtime_exe,
        &penguinscreen2_args(launch),
        runtime_exe.parent(),
        &BTreeMap::new(),
    )
}

#[cfg(test)]
mod penguinscreen2_args_tests {
    use super::*;

    fn launch(image: &str, fullscreen: bool) -> PenguinScreen2Launch {
        PenguinScreen2Launch {
            data_dir: PathBuf::from("/data/penguinscreen2"),
            log_file: PathBuf::from("/data/penguinscreen2/session.log"),
            fullscreen,
            image: PathBuf::from(image),
            pack_args: Vec::new(),
        }
    }

    #[test]
    fn the_argument_list_ends_in_the_separator_and_the_image() {
        let args = penguinscreen2_args(&launch("/games/Madden 09 Deluxe v0.6.1.iso", false));
        let n = args.len();
        assert_eq!(args[n - 2], OsString::from("--"));
        assert_eq!(args[n - 1], OsString::from("/games/Madden 09 Deluxe v0.6.1.iso"), "a name with spaces is one argument");
        assert_eq!(
            args,
            ["-datapath", "/data/penguinscreen2", "-batch", "-logfile", "/data/penguinscreen2/session.log", "--", "/games/Madden 09 Deluxe v0.6.1.iso"]
                .map(OsString::from)
        );
        // Fullscreen goes before the separator, never after it.
        let full = penguinscreen2_args(&launch("-odd.iso", true));
        assert_eq!(full[full.len() - 3], OsString::from("-fullscreen"));
        assert_eq!(full.last().unwrap(), &OsString::from("-odd.iso"));
    }

    #[test]
    fn no_other_emulator_flag_and_no_vr_flag_is_ever_passed() {
        let args = penguinscreen2_args(&launch("/g.iso", true));
        for bad in ["-u", "-e", "-b", "--dump-device-inputs", "--input-capture", "--vr"] {
            assert!(!args.contains(&OsString::from(bad)), "{bad} would raise PenguinScreen2's unknown-parameter dialog or change the mode");
        }
    }
}

/// What the launcher should show after the game exits.
///
/// Derived from [`ExitKind`], but a separate type because the user-facing
/// decision is not the same as the technical one. A non-zero exit that is not a
/// crash still returns the player to the launcher quietly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionOutcome {
    /// Return to the page the player came from.
    ReturnToLauncher,
    /// Show the crash recovery page.
    ShowRecovery { detail: String },
}

impl SessionOutcome {
    pub fn from_exit(kind: &ExitKind) -> Self {
        match kind {
            ExitKind::Crashed { detail } => SessionOutcome::ShowRecovery {
                detail: detail.clone(),
            },
            _ => SessionOutcome::ReturnToLauncher,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crash_shows_the_recovery_page() {
        assert_eq!(
            SessionOutcome::from_exit(&ExitKind::Normal),
            SessionOutcome::ReturnToLauncher
        );
        assert_eq!(
            SessionOutcome::from_exit(&ExitKind::Error { code: 1 }),
            SessionOutcome::ReturnToLauncher,
            "a non-zero exit is not necessarily a crash and must not alarm the player"
        );
        assert_eq!(
            SessionOutcome::from_exit(&ExitKind::Terminated),
            SessionOutcome::ReturnToLauncher
        );
        assert!(matches!(
            SessionOutcome::from_exit(&ExitKind::Crashed {
                detail: "access violation (0xC0000005)".into()
            }),
            SessionOutcome::ShowRecovery { .. }
        ));
    }
}

/// Shown when the emulator is open and something is about to write the files
/// it has in memory.
///
/// A finished instruction rather than a fault report, so it is carried as
/// [`crate::Error::player`] and reaches the player unchanged. It used to be an
/// [`std::io::Error`] wrapped in `Error::PlainIo`, which is transparent over
/// the operating system's own wording, so `Error::player_message` could not
/// tell it from a full disk and answered "Something unexpected happened. Try
/// again." That is false advice for the single most common failure of the
/// Settings page's open-the-emulator button.
pub const CLOSE_EMULATOR_FIRST: &str =
    "Close the emulator before applying settings, then try again.";
#[cfg(windows)]
const PROCESS_CHECK_UNAVAILABLE: &str =
    "Windows could not check whether the emulator is running. Try again.";

/// A fresh OS snapshot of this executable. A different install with the same
/// filename is not this runtime, and an inspection error is not proof it is open.
pub fn runtime_is_running(exe: &Path) -> Result<bool> {
    #[cfg(windows)] {
        if !exe.is_file() { return Ok(false); }
        return crate::platform::runtime_process::is_running(exe).map_err(|error| {
            tracing::warn!(%error, "emulator process detection failed after fallback");
            crate::Error::player(PROCESS_CHECK_UNAVAILABLE)
        });
    }
    #[cfg(target_os = "linux")] { Ok(linux_runtime_is_running(exe)) }
    #[cfg(not(any(windows, target_os = "linux")))] { let _ = exe; Ok(false) }
}

/// Said when a PenguinScreen2 is already open: the launcher writes the
/// emulator's settings file before every launch, and an open emulator writes
/// its own copy back over it when it closes.
pub const CLOSE_PENGUINSCREEN2_FIRST: &str =
    "Close PenguinScreen2 first, then try again.";

/// Refuse while this emulator is open, with the sentence for the emulator in use.
pub fn ensure_emulator_idle(exe: &Path, emulator: crate::game_profile::Emulator) -> Result<()> {
    if runtime_is_running(exe)? {
        return Err(match emulator {
            crate::game_profile::Emulator::PenguinScreen2 => crate::Error::player(CLOSE_PENGUINSCREEN2_FIRST),
        });
    }
    Ok(())
}

/// Whether a process is running this program, read from `/proc`.
///
/// Matched by what the process IS, never by its name: an AppImage's
/// emulator process is called `AppRun`. Three matches, any one enough:
///
/// - its executable is this file (a plain build, or the AppImage's own
///   runtime process, whose executable is the `.AppImage` itself);
/// - its first argument is this file;
/// - when this file is an AppImage, its executable is `usr/bin/pscreen2-qt`
///   ([`PENGUINSCREEN2_EXECUTABLE`]) inside an AppImage mount
///   (`/.mount_<random>/`), which is the emulator
///   proper. A mount cannot be tied back to the file it came from through
///   `/proc`, so any mounted PenguinScreen2 counts; refusing for another
///   copy of the same emulator is the safe side.
///
/// A process that cannot be read (another user's, or one that just ended)
/// is skipped.
/// The PenguinScreen2 emulator's executable inside its AppImage. Only this
/// name: the earlier `pcsx2-qt` name was never in a released AppImage.
pub const PENGUINSCREEN2_EXECUTABLE: &str = "pscreen2-qt";


/// Whether a program looks like PenguinScreen2 by its file name: the release
/// AppImage (`PenguinScreen2-<version>-x86_64.AppImage`), its executable
/// (`pscreen2-qt`), or an upstream-named build (`pcsx2-qt`). A backstop: the
/// first check is always the game's profile.
pub fn looks_like_penguinscreen2(exe: &Path) -> bool {
    let name = exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    ["penguinscreen2", "pscreen2", "pcsx2"].iter().any(|t| name.contains(t))
}

/// What a program's own bytes say about whether it is PenguinScreen2:
/// `Some(true)` for an AppImage holding `usr/bin/pscreen2-qt`, `Some(false)`
/// for another AppImage or a file that is not a program at all (a disc
/// image, a text file), `None` when the bytes cannot say (a plain program
/// that is not an AppImage, a script, an AppImage packed in a way the reader
/// does not read). Nothing is run.
pub fn penguinscreen2_by_contents(exe: &Path) -> Option<bool> {
    let mut answer = None;
    for program in PENGUINSCREEN2_APPIMAGE_PROGRAMS {
        match crate::appimage::inspect(exe, &format!("usr/bin/{program}")) {
            crate::appimage::Kind::AppImage { holds: true } => return Some(true),
            crate::appimage::Kind::AppImage { holds: false } | crate::appimage::Kind::NotAProgram => answer = Some(false),
            crate::appimage::Kind::Unknown => return None,
        }
    }
    answer
}

/// The program inside a PenguinScreen2 AppImage, under either name it has
/// been seen with: `pscreen2-qt` (what the source builds today) and
/// `pcsx2-qt` (inside the AppImages the shared recipe built on 2026-11-28,
/// and upstream's, which takes the same flags). The file-name backstop counts
/// the same family.
pub const PENGUINSCREEN2_APPIMAGE_PROGRAMS: [&str; 2] = [PENGUINSCREEN2_EXECUTABLE, "pcsx2-qt"];

/// What the player chooses as PenguinScreen2 on this system, in words: the
/// AppImage on Linux, `pscreen2-qt.exe` from the PenguinScreen2 folder on
/// Windows.
pub const PENGUINSCREEN2_TO_CHOOSE: &str =
    if cfg!(windows) { "pscreen2-qt.exe in the PenguinScreen2 folder" } else { "the PenguinScreen2 AppImage" };

/// Said when a PenguinScreen2 step is pointed at a program that is not
/// PenguinScreen2.
pub fn not_penguinscreen2_sentence(exe: &Path) -> String {
    format!(
        "{} is not PenguinScreen2 (it holds no {PENGUINSCREEN2_EXECUTABLE}). Choose {PENGUINSCREEN2_TO_CHOOSE} itself. \
         Nothing was started.",
        exe.display()
    )
}

/// Refuse a program that is not PenguinScreen2 at a PenguinScreen2 step: by
/// what the file holds when its bytes can say, and by its name when they
/// cannot (a wrapper script, a plain build).
pub fn refuse_unless_penguinscreen2(exe: &Path) -> Result<()> {
    let is = penguinscreen2_by_contents(exe).unwrap_or_else(|| looks_like_penguinscreen2(exe));
    if !is {
        return Err(crate::platform::Error::PlainIo(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            not_penguinscreen2_sentence(exe),
        )));
    }
    Ok(())
}

/// The files that put PenguinScreen2 in portable mode, read from the
/// program's own folder. Portable mode has priority over `-datapath`, so such
/// a copy would keep its settings, cards and BIOS choice beside itself
/// instead of in the launcher's folder.
pub const PORTABLE_MARKERS: [&str; 2] = ["portable.txt", "portable.ini"];

/// Refuse a PenguinScreen2 program with a portable-mode file beside it.
pub fn refuse_portable_penguinscreen2(exe: &Path) -> Result<()> {
    let Some(dir) = exe.parent() else { return Ok(()) };
    for marker in PORTABLE_MARKERS {
        let path = dir.join(marker);
        if path.is_file() {
            return Err(crate::platform::Error::PlainIo(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "{} is beside {marker}, which makes PenguinScreen2 keep its settings in its own folder and ignore \
                     the launcher's. Use a copy of PenguinScreen2 without {marker} beside it (or remove {}). Nothing \
                     was started.",
                    exe.display(),
                    path.display()
                ),
            )));
        }
    }
    Ok(())
}

/// Whether an executable path is PenguinScreen2's emulator inside a mounted
/// AppImage (`.../.mount_<random>/usr/bin/pscreen2-qt`).
#[cfg(target_os = "linux")]
fn is_mounted_penguinscreen2(target: &Path) -> bool {
    target.ends_with(Path::new("usr/bin").join(PENGUINSCREEN2_EXECUTABLE))
        && target.components().any(|c| c.as_os_str().to_string_lossy().starts_with(".mount_"))
}

#[cfg(target_os = "linux")]
fn linux_runtime_is_running(exe: &Path) -> bool {
    let wanted = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let is_appimage = wanted
        .extension()
        .map(|e| e.eq_ignore_ascii_case("appimage"))
        .unwrap_or(false);
    let me = std::process::id().to_string();
    let Ok(entries) = std::fs::read_dir("/proc") else { return false };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str() else { continue };
        if !pid.bytes().all(|b| b.is_ascii_digit()) || pid == me {
            continue;
        }
        let dir = entry.path();
        if let Ok(target) = std::fs::read_link(dir.join("exe")) {
            // A replaced or deleted file reads as "<path> (deleted)".
            let text = target.to_string_lossy();
            let target = PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text));
            if target == wanted {
                return true;
            }
            if is_appimage && is_mounted_penguinscreen2(&target) {
                return true;
            }
        }
        if let Ok(cmdline) = std::fs::read(dir.join("cmdline")) {
            if let Some(first) = cmdline.split(|b| *b == 0).next().filter(|a| !a.is_empty()) {
                let arg0 = PathBuf::from(String::from_utf8_lossy(first).into_owned());
                if arg0.is_absolute() && std::fs::canonicalize(&arg0).map(|p| p == wanted).unwrap_or(false) {
                    return true;
                }
            }
        }
    }
    false
}

/// For tests: start a program the test has only just written. Another test's
/// thread can fork while that file is still open for writing, and until that
/// fork has exec'd the kernel refuses to run the file ("Text file busy"). It is
/// tried again shortly; any other failure, or a busy file after two seconds,
/// panics as `spawn().unwrap()` would.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn spawn_just_written(cmd: &mut std::process::Command) -> std::process::Child {
    for _ in 0..100 {
        match cmd.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            other => return other.unwrap(),
        }
    }
    cmd.spawn().unwrap()
}

#[cfg(all(test, target_os = "linux"))]
mod linux_process_detection_tests {
    use super::*;

    #[test]
    fn a_mounted_appimage_counts_only_under_the_pscreen2_name() {
        assert!(is_mounted_penguinscreen2(Path::new("/tmp/.mount_PenguiAbCd/usr/bin/pscreen2-qt")));
        assert!(!is_mounted_penguinscreen2(Path::new("/tmp/.mount_PenguiAbCd/usr/bin/pcsx2-qt")),
            "the old name was never released and is not matched");
        assert!(!is_mounted_penguinscreen2(Path::new("/opt/penguinscreen2/usr/bin/pscreen2-qt")),
            "outside an AppImage mount the file itself is matched instead");
    }

    #[test]
    fn a_running_copy_is_found_by_its_file_and_another_copy_is_not() {
        struct Child(std::process::Child);
        impl Drop for Child { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
        let root = tempfile::tempdir().unwrap();
        let (first, second) = (root.path().join("first-emu"), root.path().join("second-emu"));
        // The shell, because it is one program under any name (coreutils
        // can be a single multi-call binary that refuses an unknown name).
        // It waits on a line from a pipe nobody writes to, so it forks nothing.
        std::fs::copy("/bin/sh", &first).unwrap();
        std::fs::copy("/bin/sh", &second).unwrap();
        assert!(!runtime_is_running(&first).unwrap());
        let mut child = Child(spawn_just_written(
            std::process::Command::new(&first).args(["-c", "read line"]).stdin(std::process::Stdio::piped()),
        ));
        // The kernel names the executable once exec has happened.
        for _ in 0..50 {
            if runtime_is_running(&first).unwrap() { break; }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(runtime_is_running(&first).unwrap(), "the running copy must be found");
        assert_eq!(
            ensure_emulator_idle(&first, crate::game_profile::Emulator::PenguinScreen2).unwrap_err().to_string(),
            CLOSE_PENGUINSCREEN2_FIRST
        );
        assert!(!runtime_is_running(&second).unwrap(), "another copy with the same contents is not this program");
        let _ = child.0.kill();
        let _ = child.0.wait();
        assert!(!runtime_is_running(&first).unwrap(), "an exited process leaves nothing behind");
        assert!(ensure_emulator_idle(&first, crate::game_profile::Emulator::PenguinScreen2).is_ok());
    }
}

#[cfg(all(test, windows))]
mod process_detection_tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn exact_runtime_detection_recovers_after_exit_and_ignores_another_install() {
        struct Child(std::process::Child);
        impl Drop for Child { fn drop(&mut self) { let _=self.0.kill(); let _=self.0.wait(); } }
        let root=tempfile::tempdir().unwrap();
        let (first, second)=(root.path().join("first"), root.path().join("second"));
        std::fs::create_dir(&first).unwrap();std::fs::create_dir(&second).unwrap();
        let (first, second)=(first.join("MDL Process Probe.exe"), second.join("MDL Process Probe.exe"));
        let source=std::env::var_os("ComSpec").unwrap();
        std::fs::copy(&source,&first).unwrap();std::fs::copy(&source,&second).unwrap();
        assert!(!runtime_is_running(&first).unwrap());
        let mut child=Child(std::process::Command::new(&first)
            .args(["/D","/Q","/C","set /p MDL_TEST_WAIT="])
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()).creation_flags(0x08000000).spawn().unwrap());
        assert!(child.0.try_wait().unwrap().is_none());
        assert!(runtime_is_running(&first).unwrap(), "The actual child must be protected");
        assert!(!runtime_is_running(&second).unwrap(), "Another installation must not be blocked by its filename");
        drop(child);
        assert!(!runtime_is_running(&first).unwrap(), "Exited processes must not leave stale running state");
    }
}
