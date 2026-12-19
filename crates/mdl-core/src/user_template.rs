//! The keys every PenguinScreen2 launch writes into the launcher's own
//! emulator settings file.

use std::path::Path;

/// The keys every PenguinScreen2 launch needs in `inis/PenguinScreen2.ini`,
/// merged over whatever the file holds:
///
/// - `[UI] SettingsVersion = 1`: without it PenguinScreen2 offers to reset
///   its settings, or writes a fresh file and opens its setup wizard before
///   the game, even in batch mode;
/// - `[UI] SetupWizardIncomplete = false`: also covers a wizard the player
///   started and abandoned;
/// - `[UI] ConfirmShutdown = false`: closing the window ends the game with no
///   question in between;
/// - `[Folders] Bios`, absolute, when a folder is given: the one path key the
///   launcher sets. PenguinScreen2 scans that folder for an image, so no file
///   name is needed. First run gives the launcher's own copy of the BIOS
///   (`first_run_ps2::copy_bios`), so the files the emulator writes beside it
///   stay out of the player's folder. Every other folder key stays relative to
///   the data folder.
pub fn penguinscreen2_settings(bios_dir: Option<&Path>) -> crate::ini::Overlay {
    let mut o = crate::ini::Overlay::new();
    let ui = o.entry("UI".to_string()).or_default();
    ui.insert("SettingsVersion".into(), "1".into());
    ui.insert("SetupWizardIncomplete".into(), "false".into());
    ui.insert("ConfirmShutdown".into(), "false".into());
    if let Some(bios) = bios_dir {
        o.entry("Folders".to_string())
            .or_default()
            .insert("Bios".into(), bios.to_string_lossy().into_owned());
    }
    o
}

/// The key a session with a composed texture pack sets:
/// `[EmuCore/GS] LoadTextureReplacements = true`. Merged only when the
/// launcher composed a pack; otherwise the key is the player's.
pub fn penguinscreen2_texture_settings() -> crate::ini::Overlay {
    let mut o = crate::ini::Overlay::new();
    o.entry("EmuCore/GS".to_string())
        .or_default()
        .insert("LoadTextureReplacements".into(), "true".into());
    o
}

/// The `[Folders] Textures` value the launcher's own settings file needs so
/// its PenguinScreen2 reads the textures folder in use (`textures`, the
/// player's own PenguinScreen2 textures folder once the pack lives there):
/// the absolute folder when it is not the launcher's own `textures`; plain
/// `textures` back when it is and the file names another folder; `None` when
/// the file already says the right thing. On Windows the folder is written
/// plain (`C:\...`), as `[Folders] Bios` is.
pub fn penguinscreen2_textures_folder(emulator_data: &Path, in_use: &Path, current: Option<&str>) -> Option<String> {
    let own = emulator_data.join("textures");
    let current = current.map(str::trim).filter(|c| !c.is_empty());
    if in_use == own {
        return match current {
            None | Some("textures") => None,
            Some(_) => Some("textures".to_string()),
        };
    }
    let plain = crate::first_run_ps2::canonical_plain(in_use).unwrap_or_else(|_| in_use.to_path_buf());
    let value = plain.to_string_lossy().into_owned();
    if current == Some(value.as_str()) {
        None
    } else {
        Some(value)
    }
}

/// The overlay that sets `[Folders] Textures` to `value`
/// ([`penguinscreen2_textures_folder`]).
pub fn penguinscreen2_textures_folder_setting(value: String) -> crate::ini::Overlay {
    let mut o = crate::ini::Overlay::new();
    o.entry("Folders".to_string()).or_default().insert("Textures".into(), value);
    o
}

#[cfg(test)]
mod penguinscreen2_settings_tests {
    use super::*;

    #[test]
    fn a_launch_seeds_the_keys_that_keep_every_dialog_away() {
        let mut doc = crate::ini::IniDocument::parse("[UI]\nSetupWizardIncomplete = true\nMainWindowGeometry = abc\n");
        doc.merge(&penguinscreen2_settings(Some(Path::new("/players/own/bios"))));
        assert_eq!(doc.get("UI", "SettingsVersion"), Some("1"));
        assert_eq!(doc.get("UI", "SetupWizardIncomplete"), Some("false"));
        assert_eq!(doc.get("UI", "ConfirmShutdown"), Some("false"));
        assert_eq!(doc.get("Folders", "Bios"), Some("/players/own/bios"));
        // A key the launcher does not own is the player's and stays.
        assert_eq!(doc.get("UI", "MainWindowGeometry"), Some("abc"));
        // No folder given: the BIOS key is left to whatever the file says.
        assert!(!penguinscreen2_settings(None).contains_key("Folders"));
    }

    #[test]
    fn a_composed_pack_turns_texture_replacement_on_and_keeps_the_rest() {
        let mut doc = crate::ini::IniDocument::parse("[EmuCore/GS]\nLoadTextureReplacements = false\nupscale_multiplier = 3\n");
        doc.merge(&penguinscreen2_texture_settings());
        assert_eq!(doc.get("EmuCore/GS", "LoadTextureReplacements"), Some("true"));
        assert_eq!(doc.get("EmuCore/GS", "upscale_multiplier"), Some("3"));
        // Not part of the base keys: a session with no pack leaves it alone.
        assert!(!penguinscreen2_settings(None).contains_key("EmuCore/GS"));
    }
}
