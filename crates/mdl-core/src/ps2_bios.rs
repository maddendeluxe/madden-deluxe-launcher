//! Which file in a folder PenguinScreen2 would take as a PlayStation 2 BIOS.
//!
//! The same test the emulator makes when its configured BIOS file is not set
//! (its `FindBiosImage` and `IsBIOS`): every visible regular file in the
//! folder itself (no subfolders, links followed), between 4 and 8 MiB, whose
//! ROM directory holds a `RESET` entry and then a readable `ROMVER` entry. A
//! folder with no such file would leave the emulator with no BIOS, so first
//! run refuses it before anything is written.
//!
//! The file is only read, and only its ROM directory.

use std::io::Read;
use std::path::{Path, PathBuf};

/// The size bounds the emulator applies before it looks inside a file.
pub const MIN_BIOS_SIZE: u64 = 4 << 20;
pub const MAX_BIOS_SIZE: u64 = 8 << 20;

const ENTRY: usize = 16;

/// The 10-byte ROM directory name equals `want` (NUL padded), the way the
/// emulator's `strncmp(name, want, 10)` compares it.
fn name_is(name: &[u8], want: &str) -> bool {
    let w = want.as_bytes();
    name.len() >= 10 && &name[..w.len()] == w && (w.len() == 10 || name[w.len()] == 0)
}

/// Whether `path` is a file the emulator would take as a BIOS.
pub fn is_bios(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() || meta.len() < MIN_BIOS_SIZE || meta.len() > MAX_BIOS_SIZE {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let len = meta.len();
    let mut all = Vec::with_capacity(len as usize);
    if f.read_to_end(&mut all).is_err() {
        return false;
    }
    // Find the ROM directory: a 16-byte entry named RESET, on a 16-byte step.
    let Some(start) = (0..all.len() / ENTRY).map(|i| i * ENTRY).find(|&at| name_is(&all[at..at + ENTRY], "RESET")) else {
        return false;
    };
    let mut at = start;
    let mut file_offset: u64 = 0;
    loop {
        let Some(rd) = all.get(at..at + ENTRY) else { return false };
        let name = &rd[..10];
        // The walk ends at an empty name or a name with no NUL in its 10 bytes.
        if name[0] == 0 || !name.contains(&0) {
            return false;
        }
        let size = u32::from_le_bytes(rd[12..16].try_into().expect("four bytes")) as u64;
        if name_is(name, "EXTINFO") && file_offset + 0x10 + 15 > len {
            return false;
        }
        if name_is(name, "ROMVER") {
            // Its 14 version characters must be readable where it says.
            return file_offset + 14 <= len;
        }
        file_offset += if size % 0x10 == 0 { size } else { (size + 0x10) & !0xF };
        at += ENTRY;
    }
}

/// The first file in `folder` the emulator would take as a BIOS, in the
/// folder's own order.
pub fn find_bios(folder: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .find(|p| is_bios(p))
}

/// Test support: a stand-in with a BIOS's shape (4 MiB, a ROM directory with
/// RESET, ROMDIR and ROMVER entries, a version string) and nothing else. It
/// carries no code and boots nothing.
#[doc(hidden)]
pub fn stand_in_image() -> Vec<u8> {
    let mut b = vec![0u8; MIN_BIOS_SIZE as usize];
    let entry = |name: &str, size: u32| {
        let mut e = [0u8; ENTRY];
        e[..name.len()].copy_from_slice(name.as_bytes());
        e[12..16].copy_from_slice(&size.to_le_bytes());
        e
    };
    // RESET's data starts at offset 0; the directory sits inside it at 0x40.
    let dir = [entry("RESET", 0x100), entry("ROMDIR", 0x40), entry("ROMVER", 0x10), [0u8; ENTRY]];
    for (i, e) in dir.iter().enumerate() {
        b[0x40 + i * ENTRY..0x40 + (i + 1) * ENTRY].copy_from_slice(e);
    }
    b[0x140..0x14E].copy_from_slice(b"0230AC20040614");
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_with_a_bios_shape_and_size_counts() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("SCPH-70012.bin");
        std::fs::write(&good, stand_in_image()).unwrap();
        assert!(is_bios(&good));
        assert_eq!(find_bios(dir.path()), Some(good.clone()));

        let small = dir.path().join("small.bin");
        std::fs::write(&small, &stand_in_image()[..1 << 20]).unwrap();
        assert!(!is_bios(&small), "under 4 MiB");
        let mut big = stand_in_image();
        big.resize((MAX_BIOS_SIZE + 1) as usize, 0);
        std::fs::write(dir.path().join("big.bin"), &big).unwrap();
        assert!(!is_bios(&dir.path().join("big.bin")), "over 8 MiB");
        std::fs::write(dir.path().join("zeros.bin"), vec![0u8; MIN_BIOS_SIZE as usize]).unwrap();
        assert!(!is_bios(&dir.path().join("zeros.bin")), "no ROM directory");
        let mut no_ver = stand_in_image();
        no_ver[0x40 + 2 * ENTRY..0x40 + 2 * ENTRY + 6].copy_from_slice(b"ROMVEX");
        std::fs::write(dir.path().join("nover.bin"), &no_ver).unwrap();
        assert!(!is_bios(&dir.path().join("nover.bin")), "no ROMVER entry");

        let hidden = tempfile::tempdir().unwrap();
        std::fs::write(hidden.path().join(".bios.bin"), stand_in_image()).unwrap();
        assert_eq!(find_bios(hidden.path()), None, "the emulator skips hidden files");
    }
}
