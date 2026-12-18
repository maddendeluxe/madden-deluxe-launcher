//! Open a web page or a folder with the system's own handler.

/// Open a web page or a folder with the system's own handler: the default
/// browser or file manager. Windows: `rundll32 url.dll,FileProtocolHandler`;
/// macOS: `open`; Linux and the rest: `xdg-open`. The child is reaped when it
/// exits.
pub fn open_with_system(target: &std::ffi::OsStr) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler").arg(target);
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = {
        // The system's opener with the system's environment: inside an AppImage
        // the bundled copy is first on PATH and may not know this desktop.
        let mut c = std::process::Command::new(mdl_core::child_env::system_program("xdg-open"));
        mdl_core::child_env::apply(&mut c);
        c.arg(target);
        c
    };
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("The system could not open {}: {e}", target.to_string_lossy()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
