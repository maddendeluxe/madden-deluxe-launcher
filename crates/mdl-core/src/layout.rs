//! The data root, made ready before anything writes into it.
//!
//! The Madden Deluxe Launcher's data root (`Madden Deluxe Launcher[ Beta]`,
//! see `platform::imp`) is its own folder since M3: nothing from another
//! install is moved into it or out of it. Making it ready is creating it.
//! This runs from `main` in the WINDOW only, before the lock and the seeding.
//! Never from `mdlctl`, which runs against scratch roots under every
//! end-to-end script.

use std::path::PathBuf;

use crate::platform::{Error, Platform, Result};

/// Make the real data root ready: create it if it is not there. Nothing is
/// moved, adopted or rewritten. Returns the data root.
pub fn prepare_data_root(platform: &Platform) -> Result<PathBuf> {
    let data = platform.paths.data_root()?;
    std::fs::create_dir_all(&data).map_err(|source| Error::Io { path: data.clone(), source })?;
    Ok(data)
}
