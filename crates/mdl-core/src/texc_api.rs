//! The entry points the texture review's tests (texc_check_tests.rs)
//! drive. On the branch these are the real functions; the tests' RED run
//! replaces this one file with the same entry points as the code before the
//! fixes behaved, so the same tests run against both.
use std::path::{Path, PathBuf};

use crate::game_profile::{CrcCheck, CrcRefusal, GameProfile};
use crate::mods::penguinscreen2::{ModsReport, ModsRequest};
use crate::platform::Result;

/// After an import: check and record the disc's CRC.
pub fn finish_import(
    data: &Path,
    profile: &GameProfile,
    chain: &crate::update_chain::UpdateChain,
    done: &crate::game_import::ChainImport,
) -> Result<std::result::Result<CrcCheck, CrcRefusal>> {
    crate::game_profile::finish_import(data, profile, chain, done)
}

/// Before a launch: the image's CRC check (`Ok(Ok(..))` = the launch starts it).
pub fn check_launch_crc(data: &Path, profile: &GameProfile, image: &Path, version: &str) -> Result<std::result::Result<(String, CrcCheck), CrcRefusal>> {
    crate::game_profile::check_launch_crc(data, profile, image, version)
}

/// The emulator's own vr-mods a launch hands to the conversion step.
pub fn shipped_vrmods(runtime_exe: &Path, _serial: &str) -> Vec<PathBuf> {
    crate::session::shipped_vrmods(runtime_exe)
}

/// The texture step of a launch: `Err` = the launch is stopped.
pub fn launch_mods(req: &ModsRequest) -> std::result::Result<(Option<ModsReport>, Vec<String>), String> {
    Ok(crate::mods::penguinscreen2::apply_for_launch_unlocked(req))
}
