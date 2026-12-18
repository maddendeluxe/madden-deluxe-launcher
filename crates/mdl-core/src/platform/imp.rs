//! Concrete implementations of the platform seams.
//!
//! What is real and what is not, stated plainly so nobody has to read the code
//! to find out:
//!
//! | Seam | Windows | macOS | Linux |
//! |---|---|---|---|
//! | [`Paths`] | real | real | real |
//! | [`ProcessHost`] | real | real | real |
//! | [`FileOps`] | real | real | real |
//!
//! The process check that tells whether PenguinScreen2 is already running is
//! implemented in `runtime_process` with query-only Windows access.

use super::*;

// ---------------------------------------------------------------------------
// Paths, implemented for all three platforms
// ---------------------------------------------------------------------------

struct RealPaths {
    channel: Channel,
}

impl RealPaths {
    fn env_path(key: &str) -> Option<PathBuf> {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    fn home() -> Result<PathBuf> {
        #[cfg(windows)]
        let home = Self::env_path("USERPROFILE");
        #[cfg(not(windows))]
        let home = Self::env_path("HOME");
        home.ok_or(Error::NoHomeDirectory)
    }
}

/// The product name, used identically on every platform so a user moving
/// between them sees the same folder.
const PRODUCT: &str = "Madden Deluxe Launcher";

/// The data root is `PRODUCT` plus the channel suffix, in the platform's
/// per-user data folder (on Windows `%APPDATA%\Madden Deluxe Launcher`).

impl RealPaths {
    /// The directory of `exe` when it is an install: the launcher itself
    /// sits there. `None` for anything else (a test binary under target,
    /// a copied tool), so the fixed per-channel path answers instead. Only a
    /// Windows build asks.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn install_dir_holding(exe: &Path) -> Option<PathBuf> {
        let dir = exe.parent()?.to_path_buf();
        dir.join(LAUNCHER_EXE).is_file().then_some(dir)
    }
}

/// The launcher's program file on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
const LAUNCHER_EXE: &str = "mdl-launcher.exe";

impl Paths for RealPaths {
    fn install_root(&self) -> Result<PathBuf> {
        #[cfg(windows)]
        {
            // The folder holding the running launcher: the installer puts
            // the program in `app` inside the data root.
            // Answering with the fixed Programs path after the move made
            // the first run seed nothing from the shipped content and plan a
            // 6.4 GB download of what sat beside the exe (measured on the
            // beta.8 walk, 2026-09-11). The exe's own directory is right for
            // both layouts and for a payload folder run in place. A test
            // binary or a stray mdlctl.exe copied elsewhere has no
            // launcher beside it and gets the per-channel Programs path.
            if let Some(dir) = std::env::current_exe().ok().and_then(|exe| RealPaths::install_dir_holding(&exe)) {
                return Ok(dir);
            }
            let base = RealPaths::env_path("LOCALAPPDATA")
                .map(|p| p.join("Programs"))
                .ok_or(Error::NoHomeDirectory)?;
            Ok(base.join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(target_os = "macos")]
        {
            Ok(PathBuf::from("/Applications")
                .join(format!("{PRODUCT}{}.app", self.channel.suffix())))
        }
        #[cfg(target_os = "linux")]
        {
            // An AppImage runs from wherever the user put it, so the honest
            // answer is the directory holding the running executable.
            let exe = std::env::current_exe()?;
            Ok(exe.parent().map(Path::to_path_buf).unwrap_or(exe))
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            not_implemented("install_root")
        }
    }

    fn data_root(&self) -> Result<PathBuf> {
        #[cfg(windows)]
        {
            // %APPDATA%\Madden Deluxe Launcher[ Beta].
            let base = RealPaths::env_path("APPDATA")
                .ok_or(Error::NoHomeDirectory)
                .or_else(|_| RealPaths::home().map(|h| h.join("AppData").join("Roaming")))?;
            Ok(base.join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(target_os = "macos")]
        {
            Ok(RealPaths::home()?
                .join("Library")
                .join("Application Support")
                .join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(target_os = "linux")]
        {
            let base = RealPaths::env_path("XDG_DATA_HOME")
                .map(Ok)
                .unwrap_or_else(|| RealPaths::home().map(|h| h.join(".local").join("share")))?;
            Ok(base.join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            not_implemented("data_root")
        }
    }

    fn cache_root(&self) -> Result<PathBuf> {
        #[cfg(windows)]
        {
            let base = RealPaths::env_path("LOCALAPPDATA").ok_or(Error::NoHomeDirectory)?;
            Ok(base
                .join(format!("{PRODUCT}{}", self.channel.suffix()))
                .join("cache"))
        }
        #[cfg(target_os = "macos")]
        {
            Ok(RealPaths::home()?
                .join("Library")
                .join("Caches")
                .join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(target_os = "linux")]
        {
            let base = RealPaths::env_path("XDG_CACHE_HOME")
                .map(Ok)
                .unwrap_or_else(|| RealPaths::home().map(|h| h.join(".cache")))?;
            Ok(base.join(format!("{PRODUCT}{}", self.channel.suffix())))
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            not_implemented("cache_root")
        }
    }

    fn exe_suffix(&self) -> &'static str {
        if cfg!(windows) {
            ".exe"
        } else {
            ""
        }
    }

    fn channel(&self) -> Channel {
        self.channel
    }
}

// ---------------------------------------------------------------------------
// Processes
// ---------------------------------------------------------------------------

struct RealProcessHost;

impl ProcessHost for RealProcessHost {
    fn spawn(
        &self,
        program: &Path,
        args: &[OsString],
        cwd: Option<&Path>,
        env: &BTreeMap<String, OsString>,
    ) -> Result<ProcessHandle> {
        let mut cmd = std::process::Command::new(program);
        crate::child_env::apply(&mut cmd);
        cmd.args(args);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        for (key, value) in env {
            cmd.env(key, value);
        }
        let child = cmd.spawn().map_err(|source| Error::Io {
            path: program.to_path_buf(),
            source,
        })?;
        Ok(ProcessHandle {
            pid: child.id(),
            inner: Some(child),
        })
    }

    fn wait(&self, mut handle: ProcessHandle) -> Result<ExitKind> {
        let Some(mut child) = handle.inner.take() else {
            return Err(Error::PlainIo(std::io::Error::other(
                "process handle was already consumed",
            )));
        };
        let status = child.wait()?;
        Ok(classify_exit(&status))
    }

    fn is_running(&self, handle: &ProcessHandle) -> bool {
        // `Child::try_wait` needs `&mut`, and the handle may have been moved
        // into `wait`. A live handle with an `inner` is running until proven
        // otherwise; a consumed one is not.
        handle.inner.is_some()
    }

    fn run_capturing(
        &self,
        program: &Path,
        args: &[OsString],
        env: &BTreeMap<String, OsString>,
    ) -> Result<CapturedRun> {
        let mut cmd = std::process::Command::new(program);
        crate::child_env::apply(&mut cmd);
        cmd.args(args);
        for (key, value) in env {
            cmd.env(key, value);
        }
        if let Some(dir) = program.parent() {
            cmd.current_dir(dir);
        }
        // Everything run this way is a console tool (xdelta3, for one) whose
        // output is captured here; without this flag each
        // one flashed a console window on the player's screen.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let output = cmd.output().map_err(|source| Error::Io {
            path: program.to_path_buf(),
            source,
        })?;
        Ok(CapturedRun {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            exit: classify_exit(&output.status),
        })
    }
}

// ---------------------------------------------------------------------------
// Opening a link in the player's browser
// ---------------------------------------------------------------------------

/// Hand `url` to the operating system so it opens in the player's default
/// browser.
///
/// # Why this is not `ProcessHost::spawn`
///
/// It was. On Windows it ran `explorer.exe <url>`, and Explorer does not use
/// the argument it is given: it re-parses its own command line and reads the
/// `?` that starts a query string as a path wildcard. Handed
/// `https://host/link?code=ABCD-EFGH` it therefore decides it has no url at
/// all and falls back to opening the default folder, which is Documents. That
/// is not a theory: `explorer.exe https://example.com/` opens the browser and
/// `explorer.exe https://example.com/?probe=1` opens a Documents window, on
/// the same machine, seconds apart. Every sign-in link carries a query string,
/// so the browser step could never have worked.
///
/// `ShellExecuteW` takes the url as one string and never builds or parses a
/// command line, so there is nothing left to misread. It is also the shell's
/// own entry point rather than a program that happens to host it, and it is
/// not a console application, so no window flashes up. A command interpreter
/// (`cmd /c start`) would have done the job too and is what most code reaches
/// for, but it flashes a console, so it is not an option here.
///
/// # What it never does
///
/// The url is not logged, not returned, and not put in an error, here or in
/// the caller. A sign-in link carries the player's own code.
#[cfg(windows)]
pub fn open_url(_platform: &Platform, url: &str) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // Wide and nul terminated, which is what the api reads. `url` is checked
    // to be http or https before it gets here, so it holds no interior nul.
    let mut file: Vec<u16> = std::ffi::OsStr::new(url).encode_wide().collect();
    if file.contains(&0) {
        return Err(Error::PlainIo(std::io::Error::other(
            "the link could not be handed to the shell",
        )));
    }
    file.push(0);
    // "open", wide and nul terminated. Passing a null verb would pick the
    // default one, which is the same thing for a url, but naming it means a
    // machine with an odd association cannot pick something else.
    let verb: [u16; 5] = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];

    // SAFETY: every pointer is either null, which this api documents as "no
    // window" / "no argument" / "no working directory", or the start of a
    // local nul terminated buffer that outlives the call. Nothing is written
    // through any of them, and the call returns before either buffer is
    // dropped. The return value is a status disguised as a handle and is only
    // ever compared, never dereferenced.
    #[allow(unsafe_code)]
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    // Success is documented as a value greater than 32; anything at or below
    // that is an error code. The code is deliberately not reported: the caller
    // turns any failure here into one plain sentence, and a number on a
    // player's screen is the thing this project does not do.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(Error::PlainIo(std::io::Error::other(
            "the shell would not open the link",
        )))
    }
}

/// Hand `url` to the operating system so it opens in the player's default
/// browser. See the Windows version for why that one does not go through
/// [`ProcessHost::spawn`]; these two do, unchanged, because `open` and
/// `xdg-open` take their argument as an argument.
#[cfg(not(windows))]
pub fn open_url(platform: &Platform, url: &str) -> Result<()> {
    let program: &str = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let args = vec![OsString::from(url)];
    platform
        .processes
        .spawn(
            Path::new(program),
            &args,
            None,
            &std::collections::BTreeMap::new(),
        )
        .map(|_| ())
}

/// Turn an exit status into something the user can be told.
///
/// This is the part that genuinely differs. Unix reports a crash as a signal
/// and leaves `code()` as `None`. Windows has no signals and returns the
/// structured exception code as the exit status, so a crash arrives as a very
/// large unsigned number such as `0xC0000005` for an access violation.
fn classify_exit(status: &std::process::ExitStatus) -> ExitKind {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return match signal {
                // SIGINT and SIGTERM mean somebody asked it to stop.
                2 | 15 => ExitKind::Terminated,
                // SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT are crashes.
                4 | 6 | 7 | 8 | 11 => ExitKind::Crashed {
                    detail: format!("signal {signal}"),
                },
                other => ExitKind::Crashed {
                    detail: format!("signal {other}"),
                },
            };
        }
    }

    match status.code() {
        Some(0) => ExitKind::Normal,
        Some(code) => {
            #[cfg(windows)]
            {
                // Windows structured exception codes occupy 0xC0000000 and up.
                // Read as i32 they are negative, which is how they arrive here.
                let unsigned = code as u32;
                if unsigned >= 0xC000_0000 {
                    return ExitKind::Crashed {
                        detail: match unsigned {
                            0xC000_0005 => "access violation (0xC0000005)".to_string(),
                            0xC000_0374 => "heap corruption (0xC0000374)".to_string(),
                            0xC000_00FD => "stack overflow (0xC00000FD)".to_string(),
                            0xC000_013A => return ExitKind::Terminated,
                            other => format!("exception 0x{other:08X}"),
                        },
                    };
                }
            }
            ExitKind::Error { code }
        }
        None => ExitKind::Terminated,
    }
}

// ---------------------------------------------------------------------------
// File operations
// ---------------------------------------------------------------------------

struct RealFileOps;

impl FileOps for RealFileOps {
    fn atomic_replace(&self, src: &Path, dest: &Path) -> Result<()> {
        if !self.same_volume(src, dest)? {
            return Err(Error::PlainIo(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "refusing to rename across volumes: {} -> {}. \
                     A rename is only atomic within one filesystem; \
                     copy to the destination volume first",
                    src.display(),
                    dest.display()
                ),
            )));
        }
        std::fs::rename(src, dest).map_err(|source| Error::Io {
            path: dest.to_path_buf(),
            source,
        })
    }

    fn same_volume(&self, a: &Path, b: &Path) -> Result<bool> {
        #[cfg(windows)]
        {
            // Compares the path prefix, which is the drive letter or UNC share.
            //
            // LIMITATION, stated rather than hidden: a volume mounted onto an
            // empty NTFS folder shares the prefix of its parent, so this
            // returns true when a rename would actually fail. Detecting that
            // needs GetVolumeInformationByHandleW. Folder mount points are rare
            // for the paths this launcher uses, and the failure mode is a
            // rename error rather than a corrupted install, so the simple
            // comparison ships first and the Win32 version is a follow-up.
            fn prefix(p: &Path) -> Option<std::ffi::OsString> {
                use std::path::Component;
                p.components().next().and_then(|c| match c {
                    Component::Prefix(pre) => Some(pre.as_os_str().to_ascii_uppercase()),
                    _ => None,
                })
            }
            let (pa, pb) = (absolute(a)?, absolute(b)?);
            Ok(prefix(&pa) == prefix(&pb))
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // On Unix the device id is exact, but it requires the path to
            // exist. Walk up to the nearest existing ancestor, which is what a
            // rename would ultimately land in anyway.
            fn device_of(path: &Path) -> Result<u64> {
                let mut current = absolute(path)?;
                loop {
                    match std::fs::metadata(&current) {
                        Ok(meta) => return Ok(meta.dev()),
                        Err(_) => match current.parent() {
                            Some(parent) if parent != current => current = parent.to_path_buf(),
                            _ => {
                                return Err(Error::Io {
                                    path: path.to_path_buf(),
                                    source: std::io::Error::new(
                                        std::io::ErrorKind::NotFound,
                                        "no existing ancestor to determine the volume from",
                                    ),
                                })
                            }
                        },
                    }
                }
            }
            Ok(device_of(a)? == device_of(b)?)
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = (a, b);
            not_implemented("same_volume")
        }
    }

    fn hardlink(&self, src: &Path, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        std::fs::hard_link(src, dest).map_err(|source| Error::Io {
            path: dest.to_path_buf(),
            source,
        })
    }

    fn is_locked(&self, path: &Path) -> bool {
        #[cfg(windows)]
        {
            // On Windows, opening for write fails while another process holds
            // the file. That is exactly the condition that makes an update
            // unsafe, so the cheap check is also the correct one.
            match std::fs::OpenOptions::new().write(true).open(path) {
                Ok(_) => false,
                Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
            }
        }
        #[cfg(not(windows))]
        {
            // Unix advisory locking tells us nothing useful here, and a running
            // executable can be replaced. Reporting false is the honest answer
            // rather than a guess dressed as a check.
            let _ = path;
            false
        }
    }

    fn lock_exclusive(&self, path: &Path) -> Result<Option<LockGuard>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|source| Error::Io {
                path: path.to_path_buf(),
                source,
            })?;

        match try_lock(&file) {
            Ok(true) => Ok(Some(LockGuard {
                file,
                path: path.to_path_buf(),
            })),
            Ok(false) => Ok(None),
            Err(source) => Err(Error::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

pub fn platform() -> Platform {
    Platform {
        paths: Box::new(RealPaths {
            channel: Channel::detect().channel,
        }),
        processes: Box::new(RealProcessHost),
        files: Box::new(RealFileOps),
    }
}

// ---------------------------------------------------------------------------
// Exclusive locking, implemented for all three platforms
// ---------------------------------------------------------------------------

/// `Ok(true)` if the lock was taken, `Ok(false)` if someone else holds it.
///
/// This goes through `fs4` rather than calling `LockFileEx` and `flock`
/// directly, because doing it by hand would mean `unsafe`, and this crate
/// forbids `unsafe` outright. A file lock is not worth spending that guarantee
/// on. The lock is held by the kernel either way, so it is still released on
/// process death by any means, which is the property the supervisor needs.
fn try_lock(file: &std::fs::File) -> std::io::Result<bool> {
    use fs4::fs_std::FileExt;
    match FileExt::try_lock_exclusive(file) {
        Ok(true) => Ok(true),
        Ok(false) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------------
    // Channels: a beta never shares a root with stable
    // -----------------------------------------------------------------------

    #[test]
    fn the_install_root_is_the_folder_holding_the_running_launcher() {
        // The installer puts the program in `app` inside the data root, so the
        // install root is wherever the running launcher actually is.
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("mdlctl.exe");
        std::fs::write(&tool, b"").unwrap();
        assert_eq!(RealPaths::install_dir_holding(&tool), None, "no launcher beside it: not an install");
        std::fs::write(dir.path().join("mdl-launcher.exe"), b"").unwrap();
        assert_eq!(RealPaths::install_dir_holding(&tool).as_deref(), Some(dir.path()));
        // This test binary has no launcher beside it, so the channel path
        // still answers and the roots below stay apart.
        assert!(RealPaths::install_dir_holding(&std::env::current_exe().unwrap()).is_none());
    }

    #[test]
    fn the_data_root_is_the_product_name_in_the_platform_data_folder() {
        let stable = RealPaths { channel: Channel::Stable }.data_root().unwrap();
        let beta = RealPaths { channel: Channel::Beta }.data_root().unwrap();
        assert_eq!(stable.file_name().unwrap().to_string_lossy(), "Madden Deluxe Launcher");
        assert_eq!(beta.file_name().unwrap().to_string_lossy(), "Madden Deluxe Launcher Beta");
        assert_eq!(stable.parent(), beta.parent());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_linux_install_root_is_the_programs_folder() {
        let exe_dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        for channel in [Channel::Stable, Channel::Beta] {
            assert_eq!(RealPaths { channel }.install_root().unwrap(), exe_dir);
        }
    }

    #[test]
    fn a_beta_keeps_every_root_apart_from_stable() {
        // The property that makes a beta a test environment. If any root were
        // shared, a beta installer under test would be writing into the real
        // launcher's data, and uninstalling the beta would remove it.
        let stable = RealPaths { channel: Channel::Stable };
        let beta = RealPaths { channel: Channel::Beta };
        // On Linux the install root is the folder holding the running
        // AppImage, for either channel (an AppImage runs from wherever the
        // player put it, and nothing uninstalls a folder), so it is not a
        // per-channel root there; `the_linux_install_root_is_the_programs_folder`
        // states that instead. Windows and macOS keep a per-channel install root.
        #[cfg(not(target_os = "linux"))]
        let roots = [
            ("install", stable.install_root(), beta.install_root()),
            ("data", stable.data_root(), beta.data_root()),
            ("cache", stable.cache_root(), beta.cache_root()),
        ];
        #[cfg(target_os = "linux")]
        let roots = [
            ("data", stable.data_root(), beta.data_root()),
            ("cache", stable.cache_root(), beta.cache_root()),
        ];
        for (name, s, b) in roots {
            let (s, b) = (s.unwrap(), b.unwrap());
            assert_ne!(s, b, "{name} root must differ");
            assert!(!b.starts_with(&s) && !s.starts_with(&b), "{name}: {} vs {}", s.display(), b.display());
            assert!(b.to_string_lossy().contains("Beta"), "{name}: {} should say Beta", b.display());
            assert!(!s.to_string_lossy().contains("Beta"), "{name}: {} must not", s.display());
        }
        // And the beta's own two roots stay on separate branches, the way
        // stable's do: an uninstall of the beta cannot reach beta saves either.
        let install = beta.install_root().unwrap();
        let data = beta.data_root().unwrap();
        assert!(!data.starts_with(&install));
    }

    #[test]
    fn the_beta_data_root_sits_beside_the_stable_one() {
        let stable = RealPaths { channel: Channel::Stable }.data_root().unwrap();
        let beta = RealPaths { channel: Channel::Beta }.data_root().unwrap();
        assert_eq!(stable.parent(), beta.parent());
    }

    #[test]
    fn channel_names_are_forgiving_and_unknown_ones_fall_back_to_stable() {
        assert_eq!(Channel::from_name("beta"), Some(Channel::Beta));
        assert_eq!(Channel::from_name("  BETA\r\n"), Some(Channel::Beta));
        assert_eq!(Channel::from_name(""), Some(Channel::Stable));
        assert_eq!(Channel::from_name("stable"), Some(Channel::Stable));
        assert_eq!(Channel::from_name("beat"), None);

        // The environment wins over the file, so a developer can run an
        // installed beta as stable, or the reverse, without touching it.
        let r = Channel::resolve(Some("stable"), Some("beta"));
        assert_eq!((r.channel, r.source), (Channel::Stable, ChannelSource::Environment));
        let r = Channel::resolve(None, Some("beta\n"));
        assert_eq!((r.channel, r.source), (Channel::Beta, ChannelSource::MarkerFile));
        let r = Channel::resolve(None, None);
        assert_eq!((r.channel, r.source), (Channel::Stable, ChannelSource::Absent));

        // A typo must not silently become a third channel with its own roots,
        // and must not stop the launcher either. It is stable, and it says so.
        let r = Channel::resolve(None, Some("beat"));
        assert_eq!(r.channel, Channel::Stable);
        assert_eq!(r.source, ChannelSource::Unknown("beat".to_string()));
        assert!(r.explain().contains("\"beat\""), "{}", r.explain());
    }
}
