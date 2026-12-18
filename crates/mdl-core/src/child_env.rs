//! The environment of a program the launcher starts, when the launcher
//! itself runs from an AppImage.
//!
//! An AppImage's start script changes the environment for the program inside
//! it: the loader path points at the bundled libraries, `PATH` and
//! `XDG_DATA_DIRS` gain the bundle's folders in front, and the toolkit is
//! pointed at bundled modules. Every program the launcher starts inherits all
//! of that, and none of them should: PenguinScreen2 and the texture downloader
//! are AppImages with libraries of their own, `xdg-open` is the system's, and
//! a new launcher started after an update must not look into the old one's
//! folder, which is gone by then. The texture downloader met both failures on
//! SteamOS (downloads failing on the bundled libraries, links opening nothing
//! through the bundled `xdg-open`); this is the same cure, applied to every
//! child in one place.
//!
//! Outside an AppImage (a build run from a folder, Windows) nothing is
//! changed: [`bundle_roots`] is empty and [`apply`] does nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Variables that are only ever right for the program inside the AppImage.
/// `GTK_THEME` is one: the AppImage's start script forces it (Adwaita, light
/// or dark) for the bundled toolkit, and a browser the launcher opens would
/// otherwise wear it too. `PWD` and `OLDPWD` are the shell's notes of a folder
/// inside the AppImage (its start script works from there); after an update
/// they still name the replaced AppImage's folder, which is no bundle of this
/// process. A child is given its own folder, so neither is ever its own.
const NEVER_INHERITED: [&str; 13] = [
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "PERLLIB",
    "PYTHONPATH",
    "PYTHONHOME",
    "GDK_BACKEND",
    "GTK_THEME",
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "PWD",
    "OLDPWD",
];

/// The folders that are the AppImage this process runs from: `$APPDIR`, and
/// the folder two above the program when an `AppRun` sits there (an extracted
/// AppImage started without the variable). Empty when this is not an AppImage.
pub fn bundle_roots() -> Vec<PathBuf> {
    roots_from(std::env::var_os("APPDIR").map(PathBuf::from), std::env::current_exe().ok())
}

fn roots_from(appdir: Option<PathBuf>, exe: Option<PathBuf>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = appdir.filter(|d| !d.as_os_str().is_empty() && d != Path::new("/")) {
        roots.push(dir);
    }
    // <root>/usr/bin/<program>, with AppRun beside usr. The AppRun test keeps a
    // program installed in /usr/bin from making "/" look like a bundle.
    if let Some(root) = exe.as_deref().and_then(Path::parent).and_then(Path::parent).and_then(Path::parent) {
        if root != Path::new("/") && root.join("AppRun").exists() {
            roots.push(root.to_path_buf());
            if let Ok(real) = root.canonicalize() {
                roots.push(real);
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

fn inside(entry: &str, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        let root = root.to_string_lossy();
        let root = root.trim_end_matches('/');
        !root.is_empty() && entry.contains(root)
    })
}

/// A colon-separated list without the bundle's entries, the way the desktop
/// had it. `None` when nothing is left: the variable is then unset, never set
/// empty (an empty `XDG_DATA_DIRS` means "none", not "the default").
///
/// An AppImage start script also prepends plain system folders (`/usr/share`)
/// ahead of the user's own, and order is priority there. An entry that
/// appears twice is kept at its LAST place, which is the user's original one.
pub fn scrub_list(value: &str, roots: &[PathBuf]) -> Option<String> {
    let entries: Vec<&str> = value.split(':').filter(|e| !e.is_empty() && !inside(e, roots)).collect();
    let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
    let kept: Vec<&str> = entries
        .iter()
        .enumerate()
        .filter(|(i, e)| !entries[i + 1..].iter().any(|later| same(e, later)))
        .map(|(_, e)| *e)
        .collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// One change to a child's environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Unset(String),
    Set(String, String),
}

/// What to change in `env` for a child, given the bundle's `roots`. Nothing
/// when there are no roots.
pub fn plan(env: &[(String, String)], roots: &[PathBuf]) -> Vec<Change> {
    if roots.is_empty() {
        return Vec::new();
    }
    let mut changes = Vec::new();
    for (key, value) in env {
        if NEVER_INHERITED.contains(&key.as_str()) {
            changes.push(Change::Unset(key.clone()));
        } else if key == "PATH" {
            let clean = scrub_list(value, roots).unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".to_string());
            if clean != *value {
                changes.push(Change::Set(key.clone(), clean));
            }
        } else if inside(value, roots) {
            changes.push(match scrub_list(value, roots) {
                Some(clean) => Change::Set(key.clone(), clean),
                None => Change::Unset(key.clone()),
            });
        }
    }
    changes
}

/// Give `cmd` the environment it would have had if it had been started from
/// the desktop. Call it before setting the child's own variables. Does
/// nothing when this process is not an AppImage.
pub fn apply(cmd: &mut Command) {
    let roots = bundle_roots();
    if roots.is_empty() {
        return;
    }
    let env: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    for change in plan(&env, &roots) {
        match change {
            Change::Unset(key) => {
                cmd.env_remove(key);
            }
            Change::Set(key, value) => {
                cmd.env(key, value);
            }
        }
    }
}

/// The absolute path of system program `name`, never one inside the AppImage
/// (whose `usr/bin` is first on `PATH` and may hold an older copy). Outside an
/// AppImage, or when none is found, `name` itself, for the usual `PATH` search.
pub fn system_program(name: &str) -> PathBuf {
    let roots = bundle_roots();
    if roots.is_empty() {
        return PathBuf::from(name);
    }
    system_program_in(name, std::env::var("PATH").ok().as_deref(), &roots).unwrap_or_else(|| PathBuf::from(name))
}

fn system_program_in(name: &str, path: Option<&str>, roots: &[PathBuf]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        path.and_then(|p| scrub_list(p, roots)).map(|p| p.split(':').map(PathBuf::from).collect()).unwrap_or_default();
    dirs.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    dirs.into_iter().map(|d| d.join(name)).find(|candidate| {
        let real = candidate.canonicalize().unwrap_or_else(|_| candidate.clone());
        candidate.is_file() && !inside(&real.to_string_lossy(), roots)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn outside_an_appimage_nothing_changes() {
        let e = env(&[("LD_LIBRARY_PATH", "/opt/mine"), ("PATH", "/usr/bin"), ("APPIMAGE", "/x")]);
        assert!(plan(&e, &[]).is_empty());
        assert!(roots_from(None, Some(PathBuf::from("/usr/bin/mdl-launcher"))).is_empty(), "/ is never a bundle");
        assert!(roots_from(Some(PathBuf::from("")), None).is_empty());
    }

    #[test]
    fn a_child_gets_the_desktops_environment_back() {
        let roots = vec![PathBuf::from("/tmp/.mount_MaddenAbC")];
        let e = env(&[
            ("LD_LIBRARY_PATH", "/tmp/.mount_MaddenAbC/usr/lib"),
            ("APPDIR", "/tmp/.mount_MaddenAbC"),
            ("APPIMAGE", "/opt/apps/Madden.AppImage"),
            ("GDK_BACKEND", "x11"),
            ("GTK_THEME", "Adwaita:dark"),
            ("PATH", "/tmp/.mount_MaddenAbC/usr/bin:/usr/local/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_MaddenAbC/usr/share/:/usr/share:/var/lib/flatpak/exports/share:/usr/share"),
            ("GIO_MODULE_DIR", "/tmp/.mount_MaddenAbC/usr/lib/gio/modules"),
            // Left by the launcher this one replaced: another AppImage's folder.
            ("PWD", "/tmp/.mount_MaddenOld/usr"),
            ("HOME", "/srv/player"),
        ]);
        let changes = plan(&e, &roots);
        for gone in ["LD_LIBRARY_PATH", "APPDIR", "APPIMAGE", "GDK_BACKEND", "GTK_THEME", "GIO_MODULE_DIR", "PWD"] {
            assert!(changes.contains(&Change::Unset(gone.to_string())), "{gone}: {changes:?}");
        }
        assert!(changes.contains(&Change::Set("PATH".into(), "/usr/local/bin:/usr/bin".into())), "{changes:?}");
        // The start script's own /usr/share in front is dropped: the user's order comes back.
        assert!(
            changes.contains(&Change::Set("XDG_DATA_DIRS".into(), "/var/lib/flatpak/exports/share:/usr/share".into())),
            "{changes:?}"
        );
        assert!(!changes.iter().any(|c| matches!(c, Change::Unset(k) | Change::Set(k, _) if k == "HOME")));
    }

    #[test]
    fn a_path_left_empty_gets_the_standard_folders() {
        let roots = vec![PathBuf::from("/tmp/.mount_X")];
        let changes = plan(&env(&[("PATH", "/tmp/.mount_X/usr/bin")]), &roots);
        assert_eq!(changes, vec![Change::Set("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into())]);
    }

    #[test]
    fn a_system_program_is_never_the_bundles_copy() {
        let dir = std::env::temp_dir().join(format!("mdl-child-env-{}", std::process::id()));
        let bundle = dir.join("bundle");
        let system = dir.join("system");
        std::fs::create_dir_all(bundle.join("usr/bin")).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(bundle.join("usr/bin/xdg-open"), b"old").unwrap();
        std::fs::write(bundle.join("AppRun"), b"").unwrap();
        std::fs::write(system.join("xdg-open"), b"new").unwrap();
        let roots = roots_from(None, Some(bundle.join("usr/bin/mdl-launcher")));
        assert!(roots.contains(&bundle), "an extracted AppImage is found by its AppRun: {roots:?}");
        let path = format!("{}:{}", bundle.join("usr/bin").display(), system.display());
        assert_eq!(system_program_in("xdg-open", Some(&path), &roots), Some(system.join("xdg-open")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
