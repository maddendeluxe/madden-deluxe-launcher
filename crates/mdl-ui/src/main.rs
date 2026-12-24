//! The launcher window.
//!
//! # What this layer is allowed to do
//!
//! Nothing. It holds no rules of its own. Every decision, which pad to bind,
//! whether a session ended badly, which version to play, already lives in
//! `mdl-core` where it is tested. This file turns those answers into JSON
//! and hands them to a web view.
//!
//! That split is deliberate and worth keeping. The two data-loss bugs found so
//! far were both found by a command line tool driving the same core, which only
//! worked because the core is where the thinking happens. A rule that lived in
//! the interface could only be exercised by clicking.
//!
//! # Why the window can be trusted not to lie
//!
//! Every command here returns either a real answer or an error string that says
//! what failed. None of them invent a plausible-looking placeholder. An
//! interface that shows a controller which is not connected, or a session that
//! did not happen, is worse than one that shows nothing.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod shell_tools;
mod madden;

use std::path::PathBuf;

use mdl_core::Platform;

static LAUNCH_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GAME_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// All writers share exclusion, but only game launches are a game session.
// Settings writes and updates must never make the window report the game running.
struct LaunchGuard { session: bool }
impl LaunchGuard {
    fn acquire() -> Result<Self, String> {
        LAUNCH_ACTIVE.compare_exchange(false, true, std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst).map_err(|_| if session_active() {
                "A game session is already active.".to_string()
            } else {
                "The launcher is applying changes. Please wait for them to finish.".to_string()
            })?;
        Ok(Self { session: false })
    }
    // Taken by the Madden Play (`madden::held_as_game_session`) for as long as the game runs,
    // so nothing else that writes runs during play (2026-12-08).
    fn acquire_session() -> Result<Self, String> {
        let mut guard = Self::acquire()?;
        GAME_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
        guard.session = true;
        Ok(guard)
    }
}
impl Drop for LaunchGuard {
    fn drop(&mut self) {
        if self.session { GAME_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst); }
        LAUNCH_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
fn session_active() -> bool { GAME_ACTIVE.load(std::sync::atomic::Ordering::SeqCst) }
// Tests that touch LAUNCH_ACTIVE and GAME_ACTIVE hold this, so they never run at the same time.
#[cfg(test)]
static GUARD_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
fn guard_test_lock() -> std::sync::MutexGuard<'static, ()> {
    GUARD_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Starting without the window
// ---------------------------------------------------------------------------

/// What the shortcuts ask for.
///
/// Both go through the launcher rather than around it. A shortcut straight to
/// PenguinScreen2 would skip the launcher's checks and settings.
#[derive(Debug, PartialEq, Eq)]
enum Mode {
    /// The window, as normal.
    Window,
    /// Start the game and wait for it, showing no window of our own.
    Play,
    /// Open the folder holding the player's saves and textures.
    Folder,
}

fn mode_from(args: impl Iterator<Item = String>) -> Mode {
    for a in args {
        match a.as_str() {
            "--play" => return Mode::Play,
            "--folder" => return Mode::Folder,
            _ => {}
        }
    }
    Mode::Window
}

/// The launch a Play shortcut makes.
///
/// Returns `Err` with a sentence when nothing started. The caller then opens
/// the window instead of dying quietly: a shortcut that does nothing at all,
/// with no window and no message, is indistinguishable from a broken install.
fn play_now(platform: &Platform) -> Result<String, String> {
    // The Madden 09 Deluxe Play: a PenguinScreen2 launch of the version first
    // run built, the same one the window's Play button makes.
    madden::play_blocking(platform)
}

/// Open the launcher's data folder, which holds the Deluxe versions, the
/// memory cards and the settings: the same folder as the window's own
/// "data" button.
fn open_game_folder(platform: &Platform) -> Result<PathBuf, String> {
    let path = platform.paths.data_root().map_err(|e| e.to_string())?;
    if !path.is_dir() {
        return Err(format!(
            "The launcher's folder is not there yet: {}. Open the launcher once and it will be.",
            path.display()
        ));
    }
    shell_tools::open_with_system(path.as_os_str())?;
    Ok(path)
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn another_launch_is_refused_until_the_session_guard_is_released() {
        let _serial = guard_test_lock();
        assert!(!session_active());
        {
            let _guard = LaunchGuard::acquire_session().unwrap();
            assert!(session_active());
            assert!(LaunchGuard::acquire().is_err());
        }
        assert!(!session_active());
        {
            let _update = LaunchGuard::acquire().unwrap();
            assert!(!session_active(), "An update or settings write is not a running game session");
            assert!(LaunchGuard::acquire_session().is_err(), "Writes still prevent a conflicting launch");
        }
        assert!(LaunchGuard::acquire_session().is_ok());
        assert!(!session_active(), "A failed or completed launch releases the game state");
    }

    #[test]
    fn the_shortcut_switches_are_recognized_and_nothing_else_is() {
        let m = |args: &[&str]| mode_from(args.iter().map(|s| s.to_string()));
        // argv[0] is the executable, so a switch is never the first item.
        assert_eq!(m(&["mdl-launcher.exe"]), Mode::Window);
        assert_eq!(m(&["mdl-launcher.exe", "--play"]), Mode::Play);
        assert_eq!(m(&["mdl-launcher.exe", "--folder"]), Mode::Folder);
        // Windows starts a shortcut with its own working directory and
        // sometimes extra arguments; an unknown one must not swallow ours.
        assert_eq!(m(&["exe", "--verbose", "--play"]), Mode::Play);
        // Anything we do not know is the window, never a guess.
        assert_eq!(m(&["exe", "--pla"]), Mode::Window);
        assert_eq!(m(&["exe", "play"]), Mode::Window);
        assert_eq!(m(&["exe", "-play"]), Mode::Window);
    }
}

fn main() {
    // The log, first, before anything can produce a warning worth keeping.
    //
    // Every module in the core answers a failure it will not show a player by
    // sending the detail to `tracing::warn!`. Until this call existed there
    // was no subscriber anywhere in the workspace, and a `tracing` event with
    // no subscriber is dropped: the detail was not moved off the screen, it
    // was deleted. It says nothing and it cannot fail a start.
    mdl_core::logging::start(&Platform::detect());

    // The data root, made ready before the window: created if it is not
    // there. Nothing is moved; it says nothing and it
    // cannot fail a start.
    if let Err(why) = mdl_core::layout::prepare_data_root(&Platform::detect()) {
        eprintln!("The data root could not be prepared: {why}");
    }

    // The shortcuts, before any window exists. Both fall through to the
    // window when they cannot do their job, so a shortcut never does
    // nothing at all with nothing to show for it.
    match mode_from(std::env::args()) {
        Mode::Play => {
            let p = Platform::detect();
            match play_now(&p) {
                Ok(_) => return,
                Err(why) => {
                    // The window opens and the Play page shows the same
                    // refusal, because it re-runs the same search.
                    eprintln!("Could not start the game: {why}");
                }
            }
        }
        Mode::Folder => {
            let p = Platform::detect();
            match open_game_folder(&p) {
                // Printed as well as opened. A shortcut sends this nowhere, but
                // run from a shell it is how anyone checks WHICH folder was
                // resolved, and Explorer's own window list cannot answer that:
                // Windows 11 opens a folder as a tab in an existing window.
                Ok(path) => {
                    println!("{}", path.display());
                    return;
                }
                Err(why) => eprintln!("Could not open the game folder: {why}"),
            }
        }
        Mode::Window => {}
    }

    tauri::Builder::default()
        // One launcher window. A second start hands its arguments here and
        // exits, and this window comes forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![
            // The Madden 09 Deluxe window (madden.html).
            madden::m09_state,
            madden::m09_welcome,
            madden::m09_choose_emulator,
            madden::m09_stock_disc,
            madden::m09_roster_card,
            madden::m09_bios_folder,
            madden::m09_memory_cards,
            madden::m09_controller,
            madden::m09_updates,
            madden::m09_prepare,
            madden::m09_finish,
            madden::m09_play,
            madden::m09_set_mod,
            madden::m09_cheats,
            madden::m09_cheats_apply,
            madden::m09_own_ps2_folder,
            madden::m09_pack_folder,
            madden::m09_graphics,
            madden::m09_texture_downloader,
            madden::m09_texture_check,
            madden::m09_texture_carry,
            madden::m09_texture_auto,
            madden::m09_texture_job,
            madden::m09_texture_job_stop,
            madden::m09_texture_updates,
            madden::m09_pick,
            madden::m09_open_folder,
            madden::m09_open_kept,
            madden::m09_open_site,
            madden::m09_launcher_check,
            madden::m09_launcher_update,
            madden::m09_ps2_first_run,
            madden::m09_ps2_check,
            madden::m09_ps2_install,
            madden::m09_ps2_use,
            madden::m09_use_deluxe,
            madden::m09_deluxe_update,
        ])
        // A texture job running when the window closes is stopped with it; the
        // next start begins it again (texture_jobs.rs).
        .on_window_event(|_window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                madden::stop_texture_job();
            }
        })
        .run(tauri::generate_context!())
        .expect("the launcher window could not start");
}

#[cfg(test)]
mod tests {
    /// The window starts its log before anything can warn: every module in
    /// the core sends the detail it does not show a player to
    /// `tracing::warn!`, and an event with no subscriber is dropped.
    #[test]
    fn the_launcher_starts_its_log_first() {
        let src = include_str!("main.rs");
        let from = src.find("\nfn main() {").expect("main is not in this file any more");
        let rest = &src[from..];
        let main_body = &rest[..rest.find("\n#[cfg(test)]").unwrap_or(rest.len())];
        let log = main_body.find("logging::start").expect("the window never starts a log");
        let window = main_body.find("tauri::Builder").expect("the window is not built in main");
        assert!(log < window, "the log starts before the window");
    }
}
