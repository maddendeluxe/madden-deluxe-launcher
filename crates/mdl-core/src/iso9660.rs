//! Just enough ISO 9660 to read `SYSTEM.CNF` off a PlayStation 2 DVD image.
//!
//! `SYSTEM.CNF` names the boot executable (`BOOT2 = cdrom0:\SLUS_217.70;1`),
//! which says which game a disc is in a few kilobytes of reading. The import
//! uses it to say "this is not the game" before hashing gigabytes.
//!
//! Only the primary volume descriptor and the directories on the way to a
//! file are read: `SYSTEM.CNF` in the root, the executable where `BOOT2`
//! puts it (the root, or a folder under it).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SECTOR: u64 = 2048;
/// `SYSTEM.CNF` is a few lines. Anything larger is not one.
const MAX_CNF: u32 = 64 * 1024;
/// A root directory larger than this is not a disc this reader is for.
const MAX_ROOT: u32 = 4 * 1024 * 1024;
/// A PlayStation 2 boot executable fits in the console's 32 MB of memory.
const MAX_ELF: u32 = 32 * 1024 * 1024;

/// Why `SYSTEM.CNF` could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IsoError {
    /// The file could not be opened or read.
    Io(String),
    /// No ISO 9660 primary volume descriptor at sector 16.
    NotIso9660,
    /// The root directory holds no `SYSTEM.CNF`.
    NoSystemCnf,
    /// `SYSTEM.CNF` names no `BOOT2` executable.
    NoBootLine,
    /// The executable `SYSTEM.CNF` names is not where it says (the root, or
    /// the folder its `BOOT2` path names).
    NoBootFile(String),
    /// A root file is larger than this reader takes.
    TooLarge { name: String, bytes: u32 },
}

impl std::fmt::Display for IsoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IsoError::Io(why) => write!(f, "The image could not be read ({why})."),
            IsoError::NotIso9660 => f.write_str("This file is not a PlayStation 2 DVD image."),
            IsoError::NoSystemCnf => f.write_str("This disc image has no SYSTEM.CNF, so it is not a PlayStation 2 game."),
            IsoError::NoBootLine => f.write_str("This disc image's SYSTEM.CNF names no game to boot."),
            IsoError::NoBootFile(name) => write!(f, "This disc image's SYSTEM.CNF boots {name}, which is not on the disc."),
            IsoError::TooLarge { name, bytes } => write!(f, "{name} on this disc image is {bytes} bytes, larger than a PlayStation 2 game's file."),
        }
    }
}

impl std::error::Error for IsoError {}

fn io(e: std::io::Error) -> IsoError {
    IsoError::Io(e.to_string())
}

fn u32_le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn read_extent(file: &mut File, lba: u32, len: u32) -> Result<Vec<u8>, IsoError> {
    file.seek(SeekFrom::Start(lba as u64 * SECTOR)).map_err(io)?;
    let mut buf = vec![0u8; len as usize];
    file.read_exact(&mut buf).map_err(io)?;
    Ok(buf)
}

/// The record named `wanted` (the `;1` version and case ignored) in a
/// directory's bytes: its extent, size and whether it is a directory.
fn find_record(dir: &[u8], wanted: &str) -> Option<(u32, u32, bool)> {
    let wanted = wanted.to_ascii_uppercase();
    let mut at = 0usize;
    while at < dir.len() {
        let len = dir[at] as usize;
        if len == 0 {
            // Records never cross a sector; a zero length pads to the next.
            at = (at / SECTOR as usize + 1) * SECTOR as usize;
            continue;
        }
        if at + len > dir.len() || len < 34 {
            break;
        }
        let rec = &dir[at..at + len];
        let name_len = rec[32] as usize;
        if 33 + name_len <= rec.len() {
            let name = String::from_utf8_lossy(&rec[33..33 + name_len]).to_ascii_uppercase();
            let bare = name.split(';').next().unwrap_or("");
            if bare == wanted {
                return Some((u32_le(rec, 2), u32_le(rec, 10), rec[25] & 2 != 0));
            }
        }
        at += len;
    }
    None
}

/// A file in the image's root directory, by name (the `;1` version and case
/// ignored). `None` when the root holds no such file; a file larger than
/// `max` is refused as [`IsoError::TooLarge`].
pub fn read_root_file(image: &Path, wanted: &str, max: u32) -> Result<Option<Vec<u8>>, IsoError> {
    read_file_at(image, &[], wanted, max)
}

/// A file by its folders from the root and its name, each matched as
/// [`read_root_file`] matches a name. `None` when a folder or the file is not
/// there.
pub fn read_file_at(image: &Path, folders: &[String], wanted: &str, max: u32) -> Result<Option<Vec<u8>>, IsoError> {
    let mut file = File::open(image).map_err(io)?;
    let mut pvd = [0u8; SECTOR as usize];
    file.seek(SeekFrom::Start(16 * SECTOR)).map_err(io)?;
    if file.read_exact(&mut pvd).is_err() {
        return Err(IsoError::NotIso9660);
    }
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return Err(IsoError::NotIso9660);
    }
    // The root directory record sits at offset 156 of the descriptor.
    let root = &pvd[156..156 + 34];
    let (root_lba, root_len) = (u32_le(root, 2), u32_le(root, 10));
    if root_len == 0 || root_len > MAX_ROOT {
        return Err(IsoError::NotIso9660);
    }
    let mut dir = read_extent(&mut file, root_lba, root_len)?;
    for folder in folders {
        match find_record(&dir, folder) {
            Some((lba, size, true)) if size > 0 && size <= MAX_ROOT => dir = read_extent(&mut file, lba, size)?,
            _ => return Ok(None),
        }
    }
    match find_record(&dir, wanted) {
        Some((_, size, _)) if size > max => Err(IsoError::TooLarge { name: wanted.to_ascii_uppercase(), bytes: size }),
        Some((lba, size, _)) => read_extent(&mut file, lba, size).map(Some),
        None => Ok(None),
    }
}

/// The text of the root directory's `SYSTEM.CNF`.
pub fn read_system_cnf(image: &Path) -> Result<String, IsoError> {
    match read_root_file(image, "SYSTEM.CNF", MAX_CNF) {
        Ok(Some(bytes)) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Ok(None) | Err(IsoError::TooLarge { .. }) => Err(IsoError::NoSystemCnf),
        Err(e) => Err(e),
    }
}

/// The executable a `SYSTEM.CNF` boots: `SLUS_217.70` out of
/// `BOOT2 = cdrom0:\SLUS_217.70;1`.
pub fn parse_boot2(cnf: &str) -> Option<String> {
    parse_boot2_path(cnf).and_then(|mut path| path.pop())
}

/// The folders and name of the executable a `SYSTEM.CNF` boots, from the
/// disc's root: `["SLUS_217.70"]` for `cdrom0:\SLUS_217.70;1`,
/// `["GAME", "SLUS_217.70"]` for `cdrom0:\GAME\SLUS_217.70;1` (P11: an
/// executable in a folder is read there, not looked for in the root).
pub fn parse_boot2_path(cnf: &str) -> Option<Vec<String>> {
    for line in cnf.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        if !key.trim().eq_ignore_ascii_case("BOOT2") {
            continue;
        }
        let value = value.trim();
        let after_device = value.rsplit(':').next().unwrap_or(value);
        let after_device = after_device.split(';').next().unwrap_or("");
        let parts: Vec<String> =
            after_device.split(['\\', '/']).map(str::trim).filter(|p| !p.is_empty()).map(|p| p.to_ascii_uppercase()).collect();
        if !parts.is_empty() {
            return Some(parts);
        }
    }
    None
}

/// The boot executable of a PlayStation 2 DVD image.
pub fn boot_elf(image: &Path) -> Result<String, IsoError> {
    parse_boot2(&read_system_cnf(image)?).ok_or(IsoError::NoBootLine)
}

/// PenguinScreen2's CRC of a boot executable: every whole little-endian
/// 32-bit word of the file XORed together, trailing bytes ignored
/// (`ElfObject::GetCRC`, `pcsx2/Elfheader.cpp`). The emulator keys its
/// per-game settings, patches and vr-mods conversions by it.
pub fn elf_crc(bytes: &[u8]) -> u32 {
    if crate::mods::penguinscreen2::seeded("crc-sum") {
        return bytes.iter().map(|&b| b as u32).sum();
    }
    bytes.chunks_exact(4).fold(0, |crc, w| crc ^ u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// The executable a disc boots and its CRC, read from the image before any
/// boot: the file `SYSTEM.CNF` names, from the root directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscCrc {
    pub elf: String,
    pub crc: u32,
}

impl DiscCrc {
    /// Eight upper-case hex digits, as the emulator's log prints it.
    pub fn hex(&self) -> String {
        format!("{:08X}", self.crc)
    }
}

/// [`DiscCrc`] of a PlayStation 2 DVD image.
pub fn disc_crc(image: &Path) -> Result<DiscCrc, IsoError> {
    let mut path = parse_boot2_path(&read_system_cnf(image)?).ok_or(IsoError::NoBootLine)?;
    let elf = path.pop().ok_or(IsoError::NoBootLine)?;
    let bytes = read_file_at(image, &path, &elf, MAX_ELF)?.ok_or_else(|| IsoError::NoBootFile(elf.clone()))?;
    Ok(DiscCrc { crc: elf_crc(&bytes), elf })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A minimal, valid ISO 9660 image: a primary volume descriptor at
    /// sector 16, a terminator at 17, the root directory at 18 holding `.`,
    /// `..` and the one named file at 19. `extra` is appended after it, so
    /// two images with the same `SYSTEM.CNF` can differ in their hash.
    pub(crate) fn synthetic_iso(file_name: &str, contents: &str, extra: &[u8]) -> Vec<u8> {
        let mut img = vec![0u8; 20 * SECTOR as usize];
        let both32 = |b: &mut [u8], at: usize, v: u32| {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&v.to_be_bytes());
        };
        let record = |name: &[u8], lba: u32, size: u32, dir: bool| -> Vec<u8> {
            let mut len = 33 + name.len();
            if len % 2 == 1 {
                len += 1;
            }
            let mut r = vec![0u8; len];
            r[0] = len as u8;
            both32(&mut r, 2, lba);
            both32(&mut r, 10, size);
            r[25] = if dir { 2 } else { 0 };
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        };
        let pvd = 16 * SECTOR as usize;
        img[pvd] = 1;
        img[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
        img[pvd + 6] = 1;
        let root = record(&[0], 18, SECTOR as u32, true);
        img[pvd + 156..pvd + 156 + 34].copy_from_slice(&root[..34]);
        let term = 17 * SECTOR as usize;
        img[term] = 255;
        img[term + 1..term + 6].copy_from_slice(b"CD001");
        let mut dir = Vec::new();
        dir.extend(record(&[0], 18, SECTOR as u32, true));
        dir.extend(record(&[1], 18, SECTOR as u32, true));
        dir.extend(record(format!("{file_name};1").as_bytes(), 19, contents.len() as u32, false));
        let d = 18 * SECTOR as usize;
        img[d..d + dir.len()].copy_from_slice(&dir);
        let f = 19 * SECTOR as usize;
        img[f..f + contents.len()].copy_from_slice(contents.as_bytes());
        img.extend_from_slice(extra);
        img
    }

    /// A minimal image holding several root files, each in its own run of
    /// sectors after the root directory at 18.
    pub(crate) fn synthetic_iso_files(files: &[(&str, &[u8])]) -> Vec<u8> {
        let both32 = |b: &mut [u8], at: usize, v: u32| {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&v.to_be_bytes());
        };
        let record = |name: &[u8], lba: u32, size: u32, dir: bool| -> Vec<u8> {
            let mut len = 33 + name.len();
            if len % 2 == 1 {
                len += 1;
            }
            let mut r = vec![0u8; len];
            r[0] = len as u8;
            both32(&mut r, 2, lba);
            both32(&mut r, 10, size);
            r[25] = if dir { 2 } else { 0 };
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        };
        let mut img = vec![0u8; 19 * SECTOR as usize];
        let pvd = 16 * SECTOR as usize;
        img[pvd] = 1;
        img[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
        let root = record(&[0], 18, SECTOR as u32, true);
        img[pvd + 156..pvd + 156 + 34].copy_from_slice(&root[..34]);
        let mut dir = Vec::new();
        dir.extend(record(&[0], 18, SECTOR as u32, true));
        dir.extend(record(&[1], 18, SECTOR as u32, true));
        let mut lba = 19u32;
        let mut data = Vec::new();
        for (name, bytes) in files {
            dir.extend(record(format!("{name};1").as_bytes(), lba, bytes.len() as u32, false));
            let mut run = bytes.to_vec();
            run.resize(bytes.len().div_ceil(SECTOR as usize).max(1) * SECTOR as usize, 0);
            lba += (run.len() / SECTOR as usize) as u32;
            data.extend(run);
        }
        img[18 * SECTOR as usize..18 * SECTOR as usize + dir.len()].copy_from_slice(&dir);
        img.extend(data);
        img
    }

    /// A minimal image with `root` files and one folder `folder` holding
    /// `inside` files: the root directory at 18, the folder's at 19, the
    /// files after.
    fn synthetic_iso_folder(root: &[(&str, &[u8])], folder: &str, inside: &[(&str, &[u8])]) -> Vec<u8> {
        let both32 = |b: &mut [u8], at: usize, v: u32| {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            b[at + 4..at + 8].copy_from_slice(&v.to_be_bytes());
        };
        let record = |name: &[u8], lba: u32, size: u32, dir: bool| -> Vec<u8> {
            let mut len = 33 + name.len();
            if len % 2 == 1 {
                len += 1;
            }
            let mut r = vec![0u8; len];
            r[0] = len as u8;
            both32(&mut r, 2, lba);
            both32(&mut r, 10, size);
            r[25] = if dir { 2 } else { 0 };
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        };
        let mut img = vec![0u8; 20 * SECTOR as usize];
        let pvd = 16 * SECTOR as usize;
        img[pvd] = 1;
        img[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
        let root_rec = record(&[0], 18, SECTOR as u32, true);
        img[pvd + 156..pvd + 156 + 34].copy_from_slice(&root_rec[..34]);
        let mut lba = 20u32;
        let mut data = Vec::new();
        let mut place = |dir: &mut Vec<u8>, files: &[(&str, &[u8])]| {
            for (name, bytes) in files {
                dir.extend(record(format!("{name};1").as_bytes(), lba, bytes.len() as u32, false));
                let mut run = bytes.to_vec();
                run.resize(bytes.len().div_ceil(SECTOR as usize).max(1) * SECTOR as usize, 0);
                lba += (run.len() / SECTOR as usize) as u32;
                data.extend(run);
            }
        };
        let mut rdir = Vec::new();
        rdir.extend(record(&[0], 18, SECTOR as u32, true));
        rdir.extend(record(&[1], 18, SECTOR as u32, true));
        rdir.extend(record(folder.as_bytes(), 19, SECTOR as u32, true));
        place(&mut rdir, root);
        let mut fdir = Vec::new();
        fdir.extend(record(&[0], 19, SECTOR as u32, true));
        fdir.extend(record(&[1], 18, SECTOR as u32, true));
        place(&mut fdir, inside);
        img[18 * SECTOR as usize..18 * SECTOR as usize + rdir.len()].copy_from_slice(&rdir);
        img[19 * SECTOR as usize..19 * SECTOR as usize + fdir.len()].copy_from_slice(&fdir);
        img.extend(data);
        img
    }

    /// P11: `BOOT2` naming an executable in a folder is read from that
    /// folder, never from a same-named file in the root, and a folder path
    /// whose file is missing is said.
    #[test]
    fn p11_an_executable_in_a_folder_is_read_from_that_folder() {
        let dir = tempfile::tempdir().unwrap();
        let elf: Vec<u8> = (0u32..3000).flat_map(|w| (w.wrapping_mul(2_654_435_761)).to_le_bytes()).collect();
        let expect = elf.chunks_exact(4).fold(0u32, |a, c| a ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        let decoy = [0x5Au8; 64];
        let cnf = "BOOT2 = cdrom0:\\GAME\\SLUS_217.70;1\r\nVER = 1.00\r\n";
        assert_eq!(parse_boot2(cnf).as_deref(), Some("SLUS_217.70"), "the name alone is still the last part");
        assert_eq!(parse_boot2_path(cnf).unwrap(), vec!["GAME".to_string(), "SLUS_217.70".to_string()]);
        let with_decoy = dir.path().join("decoy.iso");
        std::fs::write(
            &with_decoy,
            synthetic_iso_folder(&[("SYSTEM.CNF", cnf.as_bytes()), ("SLUS_217.70", &decoy[..])], "GAME", &[("SLUS_217.70", &elf[..])]),
        )
        .unwrap();
        let got = disc_crc(&with_decoy).unwrap();
        assert_eq!(got.elf, "SLUS_217.70");
        assert_eq!(got.crc, expect, "the folder's executable, not the root's same-named file");
        let only_folder = dir.path().join("folder.iso");
        std::fs::write(&only_folder, synthetic_iso_folder(&[("SYSTEM.CNF", cnf.as_bytes())], "GAME", &[("SLUS_217.70", &elf[..])])).unwrap();
        assert_eq!(disc_crc(&only_folder).unwrap().crc, expect);
        let missing = dir.path().join("missing.iso");
        std::fs::write(&missing, synthetic_iso_folder(&[("SYSTEM.CNF", cnf.as_bytes()), ("SLUS_217.70", &decoy[..])], "GAME", &[])).unwrap();
        assert_eq!(disc_crc(&missing).unwrap_err(), IsoError::NoBootFile("SLUS_217.70".into()));
    }

    /// The emulator's CRC, word by word: XOR of little-endian words, the
    /// trailing bytes that make no whole word ignored.
    #[test]
    fn the_elf_crc_is_the_xor_of_its_little_endian_words() {
        assert_eq!(elf_crc(&[]), 0);
        assert_eq!(elf_crc(&[0x78, 0x56, 0x34, 0x12]), 0x1234_5678);
        assert_eq!(elf_crc(&[1, 0, 0, 0, 3, 0, 0, 0]), 2);
        assert_eq!(elf_crc(&[1, 0, 0, 0, 0xff, 0xff, 0xff]), 1, "a part word is not counted");
    }

    /// The CRC comes from the executable SYSTEM.CNF names, not from any other
    /// file on the disc; a named executable that is not there is said.
    #[test]
    fn the_disc_crc_reads_the_executable_system_cnf_names() {
        let dir = tempfile::tempdir().unwrap();
        let elf: Vec<u8> = (0u32..3000).flat_map(|w| (w.wrapping_mul(2_654_435_761)).to_le_bytes()).collect();
        let expect = elf.chunks_exact(4).fold(0u32, |a, c| a ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        assert_ne!(expect, 0);
        let path = dir.path().join("game.iso");
        std::fs::write(&path, synthetic_iso_files(&[("SYSTEM.CNF", MADDEN09_CNF.as_bytes()), ("DECOY.ELF", &[9u8; 64][..]), ("SLUS_217.70", &elf[..])])).unwrap();
        let got = disc_crc(&path).unwrap();
        assert_eq!(got.elf, "SLUS_217.70");
        assert_eq!(got.crc, expect);
        assert_eq!(got.hex(), format!("{expect:08X}"));
        let missing = dir.path().join("missing.iso");
        std::fs::write(&missing, synthetic_iso_files(&[("SYSTEM.CNF", MADDEN09_CNF.as_bytes())])).unwrap();
        assert_eq!(disc_crc(&missing).unwrap_err(), IsoError::NoBootFile("SLUS_217.70".into()));
    }

    /// The measured discs: PenguinScreen2 printed `CRC: 3293EB6A` when it
    /// booted 0.6.1, and `38014255` for the stock disc (`MDL_M09_STOCK_ISO`). Run with `MDL_M09_061_ISO=<image>` (a copy holding at
    /// least the sectors of its root directory, SYSTEM.CNF and executable).
    #[test]
    #[ignore = "needs the 0.6.1 disc image"]
    fn the_0_6_1_disc_has_the_crc_penguinscreen2_printed() {
        let path = std::env::var_os("MDL_M09_061_ISO").expect("MDL_M09_061_ISO");
        assert_eq!(disc_crc(Path::new(&path)).unwrap().hex(), "3293EB6A");
        if let Some(stock) = std::env::var_os("MDL_M09_STOCK_ISO") {
            // The stock disc's executable boots as CRC 38014255.
            assert_eq!(disc_crc(Path::new(&stock)).unwrap().hex(), "38014255", "the stock disc is another executable");
        }
    }

    pub(crate) const MADDEN09_CNF: &str = "BOOT2 = cdrom0:\\SLUS_217.70;1\r\nVER = 1.00\r\nVMODE = NTSC\r\n";

    #[test]
    fn a_synthetic_disc_yields_its_boot_executable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("game.iso");
        std::fs::write(&path, synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, &[])).unwrap();
        assert_eq!(boot_elf(&path).unwrap(), "SLUS_217.70");
    }

    #[test]
    fn a_disc_without_system_cnf_and_a_file_that_is_no_disc_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other.iso");
        std::fs::write(&other, synthetic_iso("README.TXT", MADDEN09_CNF, &[])).unwrap();
        assert_eq!(boot_elf(&other).unwrap_err(), IsoError::NoSystemCnf);
        let junk = dir.path().join("junk.iso");
        std::fs::write(&junk, vec![7u8; 40 * 2048]).unwrap();
        assert_eq!(boot_elf(&junk).unwrap_err(), IsoError::NotIso9660);
    }

    #[test]
    fn boot2_is_read_whatever_its_spacing_and_case() {
        assert_eq!(parse_boot2("boot2=cdrom0:\\slus_217.70;1").as_deref(), Some("SLUS_217.70"));
        assert_eq!(parse_boot2("BOOT = cdrom:\\X;1\n"), None);
    }
}
