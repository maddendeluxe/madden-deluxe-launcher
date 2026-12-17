//! The Madden Deluxe Launcher's core: everything the launcher does, with no
//! window and no command line of its own.
//!
//! This is the layout only. The launcher's code (building Madden 09 Deluxe
//! from a player's stock disc, PenguinScreen2, the texture pack, sessions)
//! arrives in the next change.

/// The version this build reports.
pub fn build_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_version_is_the_workspace_version() {
        assert_eq!(super::build_version(), env!("CARGO_PKG_VERSION"));
        assert!(!super::build_version().is_empty());
    }
}
