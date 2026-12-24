//! Who owns a PenguinScreen2 setting the launcher writes: the launcher, or
//! the player. Every key the launcher writes into PenguinScreen2's files is
//! declared in [`PS2_KEYS`] with its reason, and a test checks every writer
//! against that table.

#[cfg(test)]
use crate::ini::Overlay;

/// Who decides a key's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The launcher forces it on every launch. The game does not run correctly
    /// without it, and the failure is worse than a setting not sticking.
    Locked,
    /// The player decides. The launcher never writes it.
    Player,
    /// The launcher's tuned default, written only where the key is absent.
    Seeded,
    /// From a choice the player made in the launcher: written where the key is
    /// absent or still holds the value the launcher last wrote (a record
    /// beside the file says which); a value the player set in PenguinScreen2
    /// stays theirs.
    Chosen,
}

const GRAPHICS_WHY: &str = "The graphics set chosen in Settings (graphics::Preset: Performance, or Steam Deck, the default). Written at every Play where the key is absent or still holds the value the launcher last wrote, by the record beside the file (graphics::RECORD_FILE); a value the player set in PenguinScreen2 stays theirs (session::prepare_penguinscreen2).";

/// PenguinScreen2's settings file, `<datapath>/PenguinScreen2/inis/PenguinScreen2.ini`.
pub const PS2_SETTINGS: &str = "PenguinScreen2.ini";

/// The per-version game settings layer, `gamesettings/<serial>_<CRC>.ini`.
pub const PS2_GAME_SETTINGS: &str = "gamesettings";

/// One PenguinScreen2 key the launcher writes. The value is not part of the
/// row because several are the player's own (their BIOS folder, a card's file
/// name, a group's name); the writer that sets each is named in `why`.
#[derive(Debug, Clone, Copy)]
pub struct Ps2Key {
    pub file: &'static str,
    pub section: &'static str,
    /// `*` for a whole section the launcher writes with its own record.
    pub key: &'static str,
    pub owner: Owner,
    pub why: &'static str,
}

const fn ps2(file: &'static str, section: &'static str, key: &'static str, owner: Owner, why: &'static str) -> Ps2Key {
    Ps2Key { file, section, key, owner, why }
}

/// Every PenguinScreen2 key the launcher writes, and who owns it. A key not
/// here is the player's and is never written. A test checks every writer
/// against this table.
pub const PS2_KEYS: &[Ps2Key] = &[
    ps2(PS2_SETTINGS, "UI", "SettingsVersion", Owner::Locked,
        "Without it PenguinScreen2 offers to reset its settings, or opens its setup wizard before the game even in batch mode (user_template::penguinscreen2_settings)."),
    ps2(PS2_SETTINGS, "UI", "SetupWizardIncomplete", Owner::Locked,
        "A wizard the player started and abandoned would open before the game (user_template::penguinscreen2_settings)."),
    ps2(PS2_SETTINGS, "UI", "ConfirmShutdown", Owner::Locked,
        "Closing the window must end the game with no question in between (user_template::penguinscreen2_settings)."),
    ps2(PS2_SETTINGS, "Folders", "Bios", Owner::Locked,
        "An absolute folder key (with [Folders] Textures): the launcher's own BIOS folder, which holds a copy of the BIOS the player chose (first_run_ps2::copy_bios); the player's folder is only read. Set only when the player names a folder (user_template::penguinscreen2_settings)."),
    ps2(PS2_SETTINGS, "Folders", "Textures", Owner::Locked,
        "The texture pack lives in the player's own PenguinScreen2 textures folder, so PenguinScreen2 opened on its own finds it too; the launcher's copy of the emulator reads it there. Or in the textures folder the player chose for the pack in Settings (player_ps2::choose_textures). Written only when the folder in use is not the launcher's own textures folder, then absolute, and set back to plain textures when it is again (user_template::penguinscreen2_textures_folder, session::prepare_penguinscreen2)."),
    ps2(PS2_SETTINGS, "EmuCore/GS", "LoadTextureReplacements", Owner::Locked,
        "Only in a session that composed a texture pack; the composed pack is inert without it (user_template::penguinscreen2_texture_settings)."),
    ps2(PS2_SETTINGS, "Pad1", "*", Owner::Locked,
        "PenguinScreen2 binds no pad by itself. Written from the launcher's own view of the pads; a port the player changed since is theirs, by the record beside the file (controller::ps2)."),
    ps2(PS2_SETTINGS, "Pad2", "*", Owner::Locked, "As Pad1."),
    ps2(PS2_SETTINGS, "MemoryCards", "Slot1_Enable", Owner::Seeded,
        "Written once, when the release's roster card goes into a free slot 1; afterwards the slot is the player's (version_files::card_slot_settings)."),
    ps2(PS2_SETTINGS, "MemoryCards", "Slot1_Filename", Owner::Seeded, "As Slot1_Enable: only for a slot no card was in."),
    ps2(PS2_SETTINGS, "MemoryCards", "Slot2_Enable", Owner::Seeded, "As Slot1_Enable, for slot 2."),
    ps2(PS2_SETTINGS, "MemoryCards", "Slot2_Filename", Owner::Seeded, "As Slot1_Enable, for slot 2."),
    ps2(PS2_SETTINGS, "EmuCore/GS", "Renderer", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "AspectRatio", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "deinterlace_mode", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "linear_present_mode", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "pcrtc_antiblur", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "filter", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "accurate_blending_unit", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "hw_mipmap", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "upscale_multiplier", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_SETTINGS, "EmuCore/GS", "MaxAnisotropy", Owner::Chosen, GRAPHICS_WHY),
    ps2(PS2_GAME_SETTINGS, "EmuCore", "EnableCheats", Owner::Seeded,
        "A version's installed pnach set runs only with cheats on. Written only where absent, so a player who turned cheats off for the version keeps it off (version_files::cheats_settings)."),
    ps2(PS2_GAME_SETTINGS, "Cheats", "Enable", Owner::Seeded,
        "One line per named group of the version's installed pnach set, added once: a group the player turned off afterwards stays off, and the player's own lines stay. A group new in a re-release for the same CRC is added then, once (version_files::install). Pruning the version takes off the lines the launcher added, with its unchanged cheat files (version_files::remove_version)."),
];

/// The declared PenguinScreen2 key, if the launcher writes it.
pub fn ps2_find(file: &str, section: &str, key: &str) -> Option<&'static Ps2Key> {
    PS2_KEYS
        .iter()
        .find(|k| k.file == file && k.section == section && (k.key == key || k.key == "*"))
}

#[cfg(test)]
mod ps2_keys_tests {
    use super::*;

    fn declared(file: &str, overlay: &Overlay) {
        for (section, keys) in overlay {
            for key in keys.keys() {
                assert!(ps2_find(file, section, key).is_some(), "{file} [{section}] {key} is written but not declared in PS2_KEYS");
            }
        }
    }

    #[test]
    fn every_penguinscreen2_key_a_writer_sets_is_declared_with_a_reason() {
        declared(PS2_SETTINGS, &crate::user_template::penguinscreen2_settings(Some(std::path::Path::new("/bios"))));
        declared(PS2_SETTINGS, &crate::user_template::penguinscreen2_texture_settings());
        declared(PS2_SETTINGS, &crate::user_template::penguinscreen2_textures_folder_setting("/textures".into()));
        for slot in crate::version_files::CARD_SLOTS {
            declared(PS2_SETTINGS, &crate::version_files::card_slot_settings(slot, "card.ps2"));
        }
        declared(PS2_GAME_SETTINGS, &crate::version_files::cheats_settings());
        for preset in [crate::graphics::Preset::Performance, crate::graphics::Preset::SteamDeck] {
            let empty = crate::ini::IniDocument::parse("");
            declared(PS2_SETTINGS, &crate::graphics::plan(&empty, &Default::default(), preset).overlay);
        }
        for key in crate::graphics::KEYS {
            assert!(ps2_find(PS2_SETTINGS, crate::graphics::SECTION, key).is_some(), "graphics key {key} is not declared");
        }
        assert!(ps2_find(PS2_GAME_SETTINGS, "Cheats", "Enable").is_some());
        // Negative control: a key nobody writes is not declared.
        assert!(ps2_find(PS2_SETTINGS, "EmuCore/GS", "CASMode").is_none());
        assert!(ps2_find(PS2_GAME_SETTINGS, "Patches", "Enable").is_none());
        for k in PS2_KEYS {
            assert!(!k.why.trim().is_empty(), "{} [{}] {} has no reason", k.file, k.section, k.key);
        }
    }
}
