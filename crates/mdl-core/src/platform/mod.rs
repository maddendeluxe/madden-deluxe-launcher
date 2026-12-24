//! The platform seams.
//!
//! Everything the launcher does that differs by operating system lives behind
//! one of the traits in this module. Nothing else in the codebase is allowed to
//! use `#[cfg(windows)]`, a drive letter, a `.exe` suffix, or a Win32 call.
//!
//! # Why this exists
//!
//! The plan is to build on Windows first and then port. That is only cheap if
//! the Windows-specific parts are behind a seam from the first commit. Writing
//! `C:\` inline and abstracting later turns a port into a rewrite, which is the
//! usual way this goes wrong.
//!
//! There are five seams, and they were chosen by working out which operations
//! genuinely cannot share an implementation:
//!
//! | Seam | Why it cannot be shared |
//! |---|---|
//! | [`Paths`] | Three different conventions for where user data lives |
//! | [`ProcessHost`] | Exit-code semantics differ, especially for crashes |
//! | [`FileOps`] | Windows locks open files; Unix does not |
//!
//! # Status
//!
//! Every seam is implemented on Windows. The others compile from day one, which
//! is what keeps the port honest: the seam list cannot drift without the other
//! platforms failing to build.


use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub mod imp;
#[cfg(windows)]
pub(crate) mod runtime_process;

/// Whether process `pid` is still running: `/proc/<pid>` on Linux,
/// `OpenProcess` and its exit code on Windows. Where neither can be asked it
/// answers `true` (running), the safe side for a lock.
pub(crate) fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(windows)]
    {
        runtime_process::process_alive(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        true
    }
}

/// Errors a platform seam can produce.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The current platform has not implemented this operation yet: a
    /// platform this launcher does not ship for (not Windows or Linux).
    #[error("{operation} is not implemented on {platform} yet")]
    NotImplemented {
        operation: &'static str,
        platform: &'static str,
    },

    #[error("no home or profile directory could be determined")]
    NoHomeDirectory,

    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    PlainIo(#[from] std::io::Error),

    /// A refusal whose text is already a finished sentence for a player.
    ///
    /// # The shape this variant exists to make explicit
    ///
    /// Several modules refuse something with wording that was written for the
    /// player and is complete as it stands: "Close the emulator before
    /// applying settings, then try again." is not a fault report, it is an
    /// instruction. Those used to be carried in [`Error::PlainIo`], which is
    /// transparent over an operating system error, so they were
    /// indistinguishable from `os error 112` and
    /// [`Error::player_message`] flattened them all to
    /// [`SOMETHING_UNEXPECTED`]. The Settings page's open-the-emulator button
    /// then answered "Something unexpected happened. Try again." to its single
    /// most common failure, which is false advice: the emulator is open and
    /// the player has to close it.
    ///
    /// So the distinction is a variant rather than a list of known strings.
    /// Anything constructed with [`Error::player`] is a sentence somebody
    /// wrote for a player, and reaches them unchanged; everything else is a
    /// fault, and is summarized. A future refusal is carried through by using
    /// the constructor, and cannot be silently flattened by not being on a
    /// list.
    ///
    /// Put the wording in a named constant beside the code that refuses, and
    /// hold it to the same rules as every other player-facing sentence: no
    /// path, no status code, no internal name. That is not left to whoever
    /// reads this: [`Error::player`] takes only a `&'static str`, so a
    /// `format!` cannot reach it at all, and
    /// `every_player_message_is_a_named_constant_that_reads_as_a_sentence`
    /// reads every construction in the workspace and holds each constant to
    /// the six sentence rules.
    #[error("{0}")]
    PlayerMessage(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Shown when an operation could not reach a file or folder it needs: a save
/// or a settings file locked by something else, a permission problem, a full
/// disk. The one thing a player can do about any of those is close whatever
/// else might have it open, make room, and try again; naming the actual path
/// would not help, because it is very often a folder inside this launcher's
/// own data root that the player never chose and cannot usefully act on.
pub const FILE_UNREACHABLE: &str =
    "A file this launcher needs could not be read or written. Close anything else that might have it open, make sure the disk has room, and try again.";

/// Shown for every other way a platform operation can fail. Nothing here
/// distinguishes one cause from another for a player, and there is nothing
/// different for them to do about any of them, so they collapse to this one
/// sentence; the real detail still reaches a developer through
/// [`Error::player_message`]'s own `tracing::warn!`.
pub const SOMETHING_UNEXPECTED: &str = "Something unexpected happened. Try again.";

impl Error {
    /// A refusal whose wording is already the sentence the player should read.
    ///
    /// See [`Error::PlayerMessage`] for when this is the right constructor and
    /// when it is not. In short: an instruction somebody wrote for a player,
    /// never an operating system message and never a formatted fault.
    ///
    /// # Why this takes `&'static str` and not `impl Into<String>`
    ///
    /// Because what it is handed goes to a screen unchanged. It used to take
    /// anything a `String` could be made from, so `Error::player(format!("could
    /// not write {}: {e}", path.display()))` compiled, said nothing, and put a
    /// path and an operating system error number in front of a player. Nothing
    /// stopped it but a doc comment asking for a named constant, and a hundred
    /// and ninety more sites are queued to be routed through this.
    ///
    /// A `&'static str` is a constant or a literal and cannot be a `format!`,
    /// so the compiler now answers that at every call site. The scan named on
    /// [`Error::PlayerMessage`] closes the rest of the gap: it rejects a
    /// literal written at the call site as well, and holds each constant's
    /// wording to the six sentence rules.
    ///
    /// A sentence that genuinely has to name something the player chose is not
    /// what this is for. Give it its own variant, so the thing it interpolates
    /// is typed and can be checked, rather than widening this back to any
    /// string at all.
    pub fn player(message: &'static str) -> Self {
        Error::PlayerMessage(message.to_string())
    }

    /// A sentence a player can read, in place of this error's own `Display`.
    ///
    /// [`Error::Io`] displays as `io error at {path}: {source}`, and
    /// [`Error::PlainIo`] carries the same operating system wording with no
    /// path attached. Neither is vocabulary a player was ever taught, and a
    /// permission problem or a full disk starting a game used to put a full
    /// file path and text like `os error 112` on the Play page because a
    /// caller wrote `.map_err(|e| e.to_string())`. This is the replacement,
    /// once, so every caller gets the same two sentences instead of
    /// repeating this decision at each call site.
    ///
    /// Only two categories, because a player can only act on two things
    /// differently: a file or folder problem (close whatever has it open,
    /// make room, try again) versus everything else (try again). The real
    /// error still reaches a developer, through `tracing::warn!` here rather
    /// than at each call site, so no caller has to remember to log it.
    pub fn player_message(&self) -> &str {
        match self {
            // Already a sentence somebody wrote for a player. Nothing to
            // summarize, nothing to log: this is not a fault, it is an answer.
            Error::PlayerMessage(message) => message,
            Error::Io { .. } | Error::NoHomeDirectory => {
                tracing::warn!("could not reach a file or folder: {self}");
                FILE_UNREACHABLE
            }
            Error::PlainIo(_) | Error::NotImplemented { .. } => {
                tracing::warn!("a platform operation failed: {self}");
                SOMETHING_UNEXPECTED
            }
        }
    }
}

/// Whether the process named in a pack lock still runs and is the one that wrote it:
/// [`process_alive`], and on Windows, which reuses process numbers quickly, not a process
/// created more than two seconds after the lock's `started` time (RFC 3339): the holder writes
/// its lock after it starts, so such a process did not write it. A lock with no readable time,
/// or a process whose start cannot be asked, is judged by its number alone.
pub(crate) fn lock_holder_running(pid: u32, started: Option<&str>) -> bool {
    if !process_alive(pid) {
        return false;
    }
    #[cfg(windows)]
    {
        if let (Some(lock_ms), Some(created)) = (started.and_then(rfc3339_unix_ms), runtime_process::process_created_unix_ms(pid)) {
            return !started_after_lock(created, lock_ms);
        }
    }
    let _ = started;
    true
}

/// Whether a process created at `created_ms` started after a lock written at `lock_ms`, with two
/// seconds of slack for the clocks' coarseness.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn started_after_lock(created_ms: i64, lock_ms: i64) -> bool {
    created_ms > lock_ms + 2_000
}

/// A Windows FILETIME (100 ns steps since 1601) in milliseconds since 1970.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn filetime_to_unix_ms(ticks: u64) -> i64 {
    (ticks / 10_000) as i64 - 11_644_473_600_000
}

/// An RFC 3339 time (`2026-12-23T16:24:53.5204-06:00`, `2026-12-23T22:24:53Z`) in milliseconds
/// since 1970; `None` for anything else. No dependency: days from the civil date are Howard
/// Hinnant's algorithm, the inverse of the one [`crate::utc_now_iso`] uses.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn rfc3339_unix_ms(text: &str) -> Option<i64> {
    let s = text.trim();
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let part = s.get(from..to)?;
        part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok()).flatten()
    };
    let (y, mo, d, h, mi, sec) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut i = 19;
    let mut ms = 0;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
        ms = format!("{:0<3}", &s[start..i.min(start + 3)]).parse().ok()?;
    }
    let offset_minutes = match s.get(i..)? {
        "Z" | "z" => 0,
        t if t.len() == 6 && (t.starts_with('+') || t.starts_with('-')) && &t[3..4] == ":" => {
            let v = num(i + 1, i + 3)? * 60 + num(i + 4, i + 6)?;
            if t.starts_with('-') { -v } else { v }
        }
        _ => return None,
    };
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * ((mo + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + h * 3600 + mi * 60 + sec - offset_minutes * 60) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_s_time_is_read_in_either_program_s_form() {
        assert_eq!(rfc3339_unix_ms("2026-12-23T16:24:53.520426500-06:00"), Some(1_798_064_693_520), "the downloader's");
        assert_eq!(rfc3339_unix_ms("2026-12-23T22:24:53Z"), Some(1_798_064_693_000), "the launcher's");
        assert_eq!(rfc3339_unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339_unix_ms("2000-03-01T00:00:00+01:00"), Some(951_865_200_000));
        assert_eq!(rfc3339_unix_ms("2024-02-29T12:00:00-05:30"), Some(1_709_227_800_000));
        for bad in ["", "not a time", "2026-13-01T00:00:00Z", "2026-12-23T22:24:53", "2026-12-23T22:24:53.Z", "2026-12-23T22:24:53+0600", "2026-12-23T2x:24:53Z"] {
            assert_eq!(rfc3339_unix_ms(bad), None, "{bad:?}");
        }
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        let stamp = rfc3339_unix_ms(&crate::utc_now_iso()).expect("the launcher reads its own stamp");
        assert!((stamp - now_ms).abs() < 5_000, "{stamp} vs {now_ms}");
    }

    #[test]
    fn a_process_that_started_after_the_lock_did_not_write_it() {
        let lock = 1_798_064_693_520;
        assert!(started_after_lock(lock + 60_000, lock));
        assert!(!started_after_lock(lock - 5_000, lock), "the holder started before its lock");
        assert!(!started_after_lock(lock + 1_000, lock), "within the slack");
        assert_eq!(filetime_to_unix_ms(134_425_382_935_200_000), 1_798_064_693_520);
        assert_eq!(filetime_to_unix_ms(116_444_736_000_000_000), 0);
    }

    #[test]
    fn this_process_holds_a_lock_it_wrote() {
        assert!(lock_holder_running(std::process::id(), Some(&crate::utc_now_iso())));
        assert!(lock_holder_running(std::process::id(), None));
    }

    /// Every shape [`Error`] can take reads as a plain sentence through
    /// [`Error::player_message`], mechanically rather than as a list of
    /// expected strings, using the same six rules `identity.rs` established.
    #[test]
    fn every_platform_error_reads_as_a_plain_sentence() {
        use crate::player_sentence::assert_player_safe;

        let io = Error::Io {
            path: PathBuf::from(r"D:\Player\AppData\Roaming\Madden Deluxe Launcher\config\settings.json"),
            source: std::io::Error::from_raw_os_error(112), // ERROR_DISK_FULL
        };
        assert_player_safe(io.player_message());

        assert_player_safe(Error::NoHomeDirectory.player_message());

        let plain = Error::PlainIo(std::io::Error::new(std::io::ErrorKind::Other, "something odd"));
        assert_player_safe(plain.player_message());

        assert_player_safe(
            Error::player(crate::runtime::CLOSE_EMULATOR_FIRST).player_message(),
        );
    }

    /// A message that is already a finished player sentence survives.
    ///
    /// [`crate::runtime::CLOSE_EMULATOR_FIRST`] is wording written for the
    /// player. It used to be carried in [`Error::PlainIo`], which is
    /// transparent over an operating system error, so
    /// [`Error::player_message`] could not tell it from `os error 112` and
    /// replaced it with "Something unexpected happened.
    /// Try again." The Settings page's open-the-emulator button then gave
    /// false advice for its single most common failure: the emulator is
    /// already open, and the player has to close it.
    ///
    /// The distinction is the variant, not the two strings. Anything built
    /// with [`Error::player`] reaches the player unchanged, so the next person
    /// who writes such a sentence is carried through by using the constructor
    /// rather than by being added to a list; anything else is a fault and is
    /// still summarized, which the second half asserts.
    #[test]
    fn a_message_that_is_already_a_player_sentence_survives() {
        use crate::player_sentence::assert_player_safe;

        for designed in [
            crate::runtime::CLOSE_EMULATOR_FIRST,
        ] {
            assert_player_safe(designed);
            assert_eq!(
                Error::player(designed).player_message(),
                designed,
                "a sentence written for the player was flattened into a generic one"
            );
        }

        // A sentence nobody in this crate has written yet is carried too. The
        // shape is what decides, not a list of known strings.
        let future = "The other player left before the game finished. Nothing was lost.";
        assert_eq!(Error::player(future).player_message(), future);

        // And the half that must not change: an operating system failure is
        // still a fault, and is still summarized rather than shown.
        let disk_full = Error::PlainIo(std::io::Error::from_raw_os_error(112));
        assert_eq!(disk_full.player_message(), SOMETHING_UNEXPECTED);
        let locked = Error::Io {
            path: PathBuf::from(r"D:\Player\AppData\Roaming\settings.json"),
            source: std::io::Error::from_raw_os_error(32),
        };
        assert_eq!(locked.player_message(), FILE_UNREACHABLE);
    }

    /// Every player sentence carried by [`Error::PlayerMessage`] is a named
    /// constant, and every one of those constants reads as a plain sentence.
    ///
    /// [`Error::player`] hands its argument straight to a screen, unchanged
    /// and unsummarized. That is the point of it, and it is also the hazard:
    /// one `format!` in one careless call puts a path or an operating system
    /// error number in front of a player, and nothing stopped it. The doc
    /// comment asked for a named constant, which is a convention somebody has
    /// to remember, and a convention is exactly what this variant was chosen
    /// over a list of strings to avoid. There is recorded follow-up work
    /// covering a hundred and ninety similar sites in other modules; that is
    /// where the careless call gets written.
    ///
    /// So the rule is mechanical, in two halves:
    ///
    /// - nothing outside this file may name the variant, so the constructor is
    ///   the only way to build one
    /// - every argument to the constructor is a bare named constant: never a
    ///   `format!`, never a `to_string()`, never a string literal written at
    ///   the call site, never any other expression
    ///
    /// Then, because "it is a constant" says nothing about what the constant
    /// says, each one is resolved to its text and held to the same six rules
    /// every other player sentence is held to. That is thirteen constants
    /// rather than the two an earlier test named by hand.
    ///
    /// # How this is bounded so it cannot find itself
    ///
    /// Every file is read through [`crate::source_scan::production_only`],
    /// which blanks EVERY `#[cfg(test)]` module rather than cutting at the
    /// first one. This test is inside such a module, so the constructor calls
    /// written in it, and the words `format!` and `to_string` above, are not
    /// in what is searched. The scan also asserts it found constructions at
    /// all, so a rename that makes it match nothing fails rather than passing
    /// silently.
    #[test]
    fn every_player_message_is_a_named_constant_that_reads_as_a_sentence() {
        use crate::source_scan::{closing_bracket, code_matches, code_only, const_str_value,
            production_only, workspace_rust_files};

        let files = workspace_rust_files();
        assert!(
            files.len() > 20,
            "only {} source files were found, so this scan checked almost nothing",
            files.len()
        );

        let mut constructions = 0usize;
        for file in &files {
            let text = std::fs::read_to_string(file).expect("a source file this test just listed");
            let production = production_only(&text);
            let code = code_only(&production);
            let here = file.ends_with("platform/mod.rs") || file.ends_with("platform\\mod.rs");

            if !here {
                assert!(
                    code_matches(&code, "PlayerMessage").is_empty(),
                    "{} names the player-message variant directly, so it can build one without \
                     going through the constructor that is checked below",
                    file.display()
                );
            }

            for at in code_matches(&code, "Error::player(") {
                let open = at + "Error::player".len();
                let close = closing_bracket(&code, open).unwrap_or_else(|| {
                    panic!("an unclosed Error::player call in {}", file.display())
                });
                let argument = production[open + 1..close].trim();
                constructions += 1;
                let last = argument.rsplit("::").next().unwrap_or(argument);
                let named_constant = !last.is_empty()
                    && last
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                    && argument
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
                assert!(
                    named_constant,
                    "a sentence a player reads is built out of an expression rather than a named \
                     constant, in {}: Error::player({argument}). Anything but a constant can \
                     carry a path or an operating system error number straight to a screen",
                    file.display()
                );
                let value = const_str_value(last).unwrap_or_else(|| {
                    panic!(
                        "{} builds a player message from {last}, and no `const {last}: &str` \
                         declaring its wording could be found to check",
                        file.display()
                    )
                });
                crate::player_sentence::assert_player_safe(&value);
            }
        }

        // Twenty eight today, across three modules. The floor is well under
        // that so a module legitimately dropping a refusal does not fail this,
        // and well over zero so a rename that makes the scan match nothing
        // does.
        assert!(
            constructions >= 10,
            "only {constructions} player-message constructions were found, so this scan is not \
             reading what it thinks it is reading"
        );
    }

    /// A file or folder problem and an unexpected one read as two different
    /// sentences, because they are the two things a player can act on
    /// differently; everything else collapses to whichever of the two it is
    /// closest to, rather than the launcher inventing a third choice with
    /// nothing different to tell a player to do.
    #[test]
    fn a_file_problem_and_an_unexpected_one_are_told_apart() {
        let io = Error::Io {
            path: PathBuf::from("settings.json"),
            source: std::io::Error::from_raw_os_error(5), // ERROR_ACCESS_DENIED
        };
        assert_eq!(io.player_message(), FILE_UNREACHABLE);
        assert_eq!(Error::NoHomeDirectory.player_message(), FILE_UNREACHABLE);

        let plain = Error::PlainIo(std::io::Error::new(std::io::ErrorKind::Other, "x"));
        assert_eq!(plain.player_message(), SOMETHING_UNEXPECTED);
    }
}

/// Helper for the platforms this launcher does not ship for.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn not_implemented<T>(operation: &'static str) -> Result<T> {
    Err(Error::NotImplemented {
        operation,
        platform: CURRENT_PLATFORM,
    })
}

/// The platform this binary was compiled for.
pub const CURRENT_PLATFORM: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "macos") {
    "macOS"
} else if cfg!(target_os = "linux") {
    "Linux"
} else {
    "an unsupported platform"
};

// ---------------------------------------------------------------------------
// Seam 1: paths
// ---------------------------------------------------------------------------

/// Which release channel this launcher is, which decides where it keeps things.
///
/// Beta and stable install side by side on one machine, each with its own
/// install root, data root, cache and uninstall entry. That is what makes a
/// beta a test environment rather than a gamble with the player's real one:
/// nothing a beta writes lands where the stable launcher reads, and removing
/// it removes only itself.
///
/// Read from `MDL_CHANNEL` first, so a developer can run any build as beta,
/// then from a `channel` file beside the executable, which the beta installer
/// lays down. Absent means stable. An unknown name ALSO means stable, and is
/// not an error, because a launcher must start; what was found is carried so
/// the interface can say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

impl Channel {
    /// The marker file beside the executable.
    pub const MARKER_FILE: &'static str = "channel";
    /// The environment override.
    pub const ENV: &'static str = "MDL_CHANNEL";

    /// Parse a channel name. Case and surrounding whitespace do not matter;
    /// an empty name is stable, because an empty marker file is the natural
    /// way to say "nothing special".
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "" | "stable" => Some(Channel::Stable),
            "beta" => Some(Channel::Beta),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        }
    }

    /// What is appended to every product-named directory.
    pub fn suffix(self) -> &'static str {
        match self {
            Channel::Stable => "",
            Channel::Beta => " Beta",
        }
    }

    /// Decide from the two sources, in order. Pure, so it can be tested
    /// without touching the process environment or the disk.
    pub fn resolve(env: Option<&str>, marker: Option<&str>) -> Resolved {
        if let Some(value) = env {
            return match Channel::from_name(value) {
                Some(channel) => Resolved { channel, source: ChannelSource::Environment },
                None => Resolved {
                    channel: Channel::Stable,
                    source: ChannelSource::Unknown(value.trim().to_string()),
                },
            };
        }
        if let Some(value) = marker {
            return match Channel::from_name(value) {
                Some(channel) => Resolved { channel, source: ChannelSource::MarkerFile },
                None => Resolved {
                    channel: Channel::Stable,
                    source: ChannelSource::Unknown(value.trim().to_string()),
                },
            };
        }
        Resolved { channel: Channel::Stable, source: ChannelSource::Absent }
    }

    /// Read the environment and the marker file beside the running executable.
    pub fn detect() -> Resolved {
        let env = std::env::var(Self::ENV).ok();
        let marker = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join(Self::MARKER_FILE)))
            .and_then(|path| std::fs::read_to_string(path).ok());
        Self::resolve(env.as_deref(), marker.as_deref())
    }
}

/// Where a channel decision came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelSource {
    Environment,
    MarkerFile,
    /// Neither source had anything: stable by default.
    Absent,
    /// A name this launcher does not know, carried verbatim. Stable was used.
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub channel: Channel,
    pub source: ChannelSource,
}

impl Resolved {
    /// One line for the interface.
    pub fn explain(&self) -> String {
        match &self.source {
            ChannelSource::Environment => {
                format!("{} channel, set by {}.", self.channel.name(), Channel::ENV)
            }
            ChannelSource::MarkerFile => format!(
                "{} channel, from the {} file beside the launcher.",
                self.channel.name(),
                Channel::MARKER_FILE
            ),
            ChannelSource::Absent => "stable channel.".to_string(),
            ChannelSource::Unknown(name) => format!(
                "stable channel. A channel called {name:?} was named and is not one this \
                 launcher knows, so it was ignored."
            ),
        }
    }
}

/// Where the launcher is allowed to put things.
///
/// Only two roots exist, and keeping them apart is a safety property rather
/// than tidiness: an uninstaller removes the install root, so if the install
/// root physically cannot contain user data, uninstalling cannot delete saves.
pub trait Paths: Send + Sync {
    /// Program files. The installer owns this and may replace it wholesale.
    fn install_root(&self) -> Result<PathBuf>;

    /// User data. The launcher owns this and it survives uninstall by default.
    fn data_root(&self) -> Result<PathBuf>;

    /// Per-platform cache, safe to purge at any time.
    fn cache_root(&self) -> Result<PathBuf>;

    /// The executable suffix, empty on Unix.
    fn exe_suffix(&self) -> &'static str;

    /// Which channel these roots belong to. Stable unless an implementation
    /// says otherwise, so test fakes need not care.
    fn channel(&self) -> Channel {
        Channel::Stable
    }
}

/// Subdirectories of the data root the launcher uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataDir {
    /// The launcher's own PenguinScreen2 folder (`runtime/penguinscreen2`).
    Runtime,
    /// Safe to purge at any time.
    Cache,
    Logs,
    /// Settings and the first-run journal.
    Config,
}

impl DataDir {
    /// The path relative to the data root.
    pub fn relative(self) -> &'static str {
        match self {
            DataDir::Runtime => "runtime",
            DataDir::Cache => "cache",
            DataDir::Logs => "logs",
            DataDir::Config => "config",
        }
    }

    /// Every directory, for creation and for tests.
    pub const ALL: &'static [DataDir] = &[DataDir::Runtime, DataDir::Cache, DataDir::Logs, DataDir::Config];
}

// ---------------------------------------------------------------------------
// Seam 3: processes
// ---------------------------------------------------------------------------

/// How a child process ended.
///
/// The supervisor has to distinguish these to decide what the user is told.
/// "The game crashed" and "you quit the game" look identical if all you have is
/// a non-zero exit code, and Windows and Unix disagree about how a crash is
/// even reported: Unix delivers a signal, Windows returns an exception code as
/// the exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitKind {
    /// Exited cleanly with status 0.
    Normal,
    /// Exited with a non-zero status that does not look like a crash.
    Error { code: i32 },
    /// Crashed. Access violation, signal, or an exception exit code.
    Crashed { detail: String },
    /// Killed by the launcher or the user.
    Terminated,
}

impl ExitKind {
    /// Whether this should show the crash recovery page.
    pub fn is_crash(&self) -> bool {
        matches!(self, ExitKind::Crashed { .. })
    }
}

/// Launching and supervising the game.
pub trait ProcessHost: Send + Sync {
    /// Start a child process and return an opaque handle.
    ///
    /// `env` is added to the inherited environment. It is a parameter rather
    /// than something the caller sets globally because the launcher is one
    /// process that may start several children, and mutating its own
    /// environment to configure a child is a race.
    fn spawn(
        &self,
        program: &Path,
        args: &[OsString],
        cwd: Option<&Path>,
        env: &BTreeMap<String, OsString>,
    ) -> Result<ProcessHandle>;

    /// Block until the child exits, then classify how it ended.
    fn wait(&self, handle: ProcessHandle) -> Result<ExitKind>;

    /// Whether a process with this identifier is still running.
    fn is_running(&self, handle: &ProcessHandle) -> bool;

    /// Run a program to completion and capture what it printed.
    ///
    /// Separate from `spawn` because the game is watched and never read,
    /// while a short query is read and never watched. One method doing both
    /// would have to buffer the output of a process that runs for an hour.
    fn run_capturing(
        &self,
        program: &Path,
        args: &[OsString],
        env: &BTreeMap<String, OsString>,
    ) -> Result<CapturedRun>;
}

/// An opaque handle to a spawned child.
#[derive(Debug)]
pub struct ProcessHandle {
    pub(crate) pid: u32,
    pub(crate) inner: Option<std::process::Child>,
}

impl ProcessHandle {
    pub fn pid(&self) -> u32 {
        self.pid
    }
}

// ---------------------------------------------------------------------------
// Seam 4: file operations
// ---------------------------------------------------------------------------

/// Filesystem operations whose guarantees differ by platform.
///
/// The dangerous one is [`FileOps::atomic_replace`]. A rename is only atomic
/// within a single filesystem, and the launcher's install root and data root
/// are frequently on different volumes. A swap that renames between them is not
/// atomic and can leave the product in neither state, which is why the launcher
/// self-update copies into the install root first and only then renames within
/// it.
pub trait FileOps: Send + Sync {
    /// Replace `dest` with `src` atomically. Both must be on one volume.
    fn atomic_replace(&self, src: &Path, dest: &Path) -> Result<()>;

    /// Whether these two paths are on the same volume.
    ///
    /// Callers must check this before relying on [`FileOps::atomic_replace`],
    /// and before assuming a hardlink will work.
    fn same_volume(&self, a: &Path, b: &Path) -> Result<bool>;

    /// Create a hardlink, used to compose the active mod tree over the pristine
    /// texture tree without ever writing into the pristine one.
    ///
    /// Fails on filesystems without hardlink support, notably exFAT and FAT32,
    /// where the caller must fall back to copying. On a handheld with an SD
    /// card that fallback is the common case, not an edge case.
    fn hardlink(&self, src: &Path, dest: &Path) -> Result<()>;

    /// Whether the file is currently held open by another process.
    ///
    /// Meaningful on Windows, where an open file cannot be replaced. On Unix it
    /// is advisory at best, and the honest answer is usually `false`.
    fn is_locked(&self, path: &Path) -> bool;

    /// Take an exclusive advisory lock on `path`, creating it if needed.
    ///
    /// Returns `Ok(None)` when another live process already holds the lock.
    ///
    /// Why a lock and not a recorded process id: a stale pid file cannot be
    /// told apart from a live one, because the operating system reuses process
    /// ids. A process that dies without cleaning up leaves a pid that may
    /// already belong to something unrelated, so "is that pid alive" is the
    /// wrong question. An OS-held lock is released when the holder dies for any
    /// reason, including a kill, a power cut, or a crash, so the question
    /// becomes "can I take it", which has no false positive.
    fn lock_exclusive(&self, path: &Path) -> Result<Option<LockGuard>>;
}

// ---------------------------------------------------------------------------
// The bundle
// ---------------------------------------------------------------------------

/// Every seam, resolved for the platform this binary was built for.
///
/// Application code takes a `&Platform` and never asks which operating system
/// it is running on.
pub struct Platform {
    pub paths: Box<dyn Paths>,
    pub processes: Box<dyn ProcessHost>,
    pub files: Box<dyn FileOps>,
}

impl Platform {
    /// Build the seam set for the current platform.
    pub fn detect() -> Self {
        imp::platform()
    }

    /// Absolute path of a data directory, creating it if absent.
    pub fn data_dir(&self, dir: DataDir) -> Result<PathBuf> {
        let path = self.paths.data_root()?.join(dir.relative());
        std::fs::create_dir_all(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        Ok(path)
    }
}

impl std::fmt::Debug for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Platform")
            .field("platform", &CURRENT_PLATFORM)
            .field("exe_suffix", &self.paths.exe_suffix())
            .finish()
    }
}

/// An exclusive lock held for as long as this value is alive.
///
/// The lock is advisory and is released by the operating system when the
/// holding process exits, however it exits. Dropping the guard closes the file,
/// which releases the lock; the file itself is deliberately left on disk,
/// because deleting it would race another process that has already opened it.
#[derive(Debug)]
pub struct LockGuard {
    #[allow(dead_code)]
    pub(crate) file: std::fs::File,
    pub(crate) path: PathBuf,
}

impl LockGuard {
    /// The file backing this lock.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The result of running a program that was expected to finish quickly.
#[derive(Debug, Clone)]
pub struct CapturedRun {
    pub stdout: String,
    pub stderr: String,
    pub exit: ExitKind,
}

impl CapturedRun {
    /// Whether the program finished successfully.
    pub fn succeeded(&self) -> bool {
        self.exit == ExitKind::Normal
    }
}
