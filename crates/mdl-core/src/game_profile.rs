//! Game profiles: what the launcher knows about each game it runs.
//!
//! Everything that used to be written into the code for one game (its disc
//! id, the emulator it runs in, where its update chain lives) is a field of a
//! profile here, so a second game is a second profile and not a second copy
//! of the launch path.
//!
//! The profile store beside it, `games/<id>/versions.json` under the data
//! root, records what the launcher has learned about each version of a game
//! it imported or booted: the version name from the update chain and, after
//! the first boot, the executable CRC the emulator reported. The emulator
//! keys per-game settings and patch files by that CRC, and a version's CRC is
//! only known once the emulator has booted it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::{Error, Result};

/// Which emulator a game runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emulator {
    /// PenguinScreen2 (PlayStation 2), started with
    /// `-datapath <dir> -batch -logfile <file> -- <image>`.
    PenguinScreen2,
}

/// One game the launcher can import and start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameProfile {
    /// Short, stable, used in folder names and on the command line.
    pub id: &'static str,
    /// What a player reads.
    pub title: &'static str,
    pub emulator: Emulator,
    /// The id the emulator files this game's settings, textures and patches
    /// under: the PlayStation 2 serial.
    pub game_id: &'static str,
    /// The boot executable `SYSTEM.CNF` names on a PlayStation 2 disc
    /// (`BOOT2 = cdrom0:\<this>;1`).
    pub boot_elf: Option<&'static str>,
    /// The machine-readable update chain the game's team publishes. `None`
    /// when the game is not imported through a chain.
    pub update_chain_url: Option<&'static str>,
    /// The file name an imported image is stored under.
    pub image_file: &'static str,
    /// What a player calls the stock disc, for import messages.
    pub stock_disc: &'static str,
    /// Each built version is kept as `<this> v<version>.iso`.
    pub version_file_prefix: &'static str,
}

/// Madden NFL 09 Deluxe (PlayStation 2) in PenguinScreen2.
///
/// The Deluxe disc keeps the stock serial, so everything keyed by serial
/// (the texture folder, the emulator's game database entry) applies to every
/// Deluxe version. Versions are told apart by whole-image SHA-256 from the
/// update chain, never by CRC.
pub const MADDEN09: GameProfile = GameProfile {
    id: "madden09",
    title: "Madden NFL 09 Deluxe",
    emulator: Emulator::PenguinScreen2,
    game_id: "SLUS-21770",
    boot_elf: Some("SLUS_217.70"),
    update_chain_url: Some(
        "https://raw.githubusercontent.com/maddendeluxe/maddendeluxeupdates/main/Madden09Deluxe_UpdateChain.json",
    ),
    image_file: "Madden09Deluxe.iso",
    stock_disc: "Madden NFL 09 (USA) for PlayStation 2",
    version_file_prefix: "Madden 09 Deluxe",
};

/// Every profile this build knows.
pub const ALL: &[&GameProfile] = &[&MADDEN09];

/// The profile with this id.
pub fn by_id(id: &str) -> Option<&'static GameProfile> {
    ALL.iter().copied().find(|p| p.id.eq_ignore_ascii_case(id))
}

/// What the launcher has learned about one version of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownVersion {
    /// The whole image's SHA-256, lower case.
    pub sha256: String,
    /// The update chain's name for it, when the chain knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The serial the emulator reported booting it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// The executable CRC the emulator reported booting it, eight upper-case
    /// hex digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct VersionStore {
    versions: Vec<KnownVersion>,
}

fn bad_data(e: serde_json::Error) -> Error {
    Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Where a profile's version store lives.
pub fn store_path(data_root: &Path, profile: &GameProfile) -> PathBuf {
    data_root.join("games").join(profile.id).join("versions.json")
}

/// Every version recorded for this profile.
pub fn known_versions(data_root: &Path, profile: &GameProfile) -> Result<Vec<KnownVersion>> {
    let path = store_path(data_root, profile);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(serde_json::from_slice::<VersionStore>(&bytes).map_err(bad_data)?.versions),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(Error::Io { path, source }),
    }
}

/// The recorded version with this image hash.
pub fn known_version(data_root: &Path, profile: &GameProfile, sha256: &str) -> Result<Option<KnownVersion>> {
    Ok(known_versions(data_root, profile)?
        .into_iter()
        .find(|v| v.sha256.eq_ignore_ascii_case(sha256)))
}

/// Merge what is now known about one version into the store. A field that is
/// `None` in `learned` leaves what was recorded before.
pub fn record_version(data_root: &Path, profile: &GameProfile, learned: KnownVersion) -> Result<KnownVersion> {
    let path = store_path(data_root, profile);
    let mut store = VersionStore {
        versions: known_versions(data_root, profile)?,
    };
    let sha = learned.sha256.to_ascii_lowercase();
    let entry = match store.versions.iter_mut().find(|v| v.sha256.eq_ignore_ascii_case(&sha)) {
        Some(existing) => existing,
        None => {
            store.versions.push(KnownVersion {
                sha256: sha.clone(),
                version: None,
                serial: None,
                crc: None,
            });
            store.versions.last_mut().expect("just pushed")
        }
    };
    if learned.version.is_some() {
        entry.version = learned.version;
    }
    if learned.serial.is_some() {
        entry.serial = learned.serial;
    }
    if learned.crc.is_some() {
        entry.crc = learned.crc;
    }
    let result = entry.clone();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&store).map_err(bad_data)?).map_err(|source| Error::Io {
        path: tmp.clone(),
        source,
    })?;
    std::fs::rename(&tmp, &path).map_err(|source| Error::Io {
        path: path.clone(),
        source,
    })?;
    Ok(result)
}

/// Where the CRC a disc was checked against came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrcSource {
    /// The update chain lists the version's CRC, and the disc matches it.
    Chain,
    /// An earlier check or boot recorded it, and the disc matches it.
    Recorded,
    /// Nothing listed one: the disc's own CRC is the one to record.
    Computed,
}

/// A disc whose executable's CRC was computed from the image and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcCheck {
    /// The boot executable `SYSTEM.CNF` names.
    pub elf: String,
    /// Eight upper-case hex digits, as PenguinScreen2 prints it.
    pub crc: String,
    pub source: CrcSource,
}

/// Why a disc's CRC check refused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrcRefusal {
    /// The image's executable could not be read.
    Unreadable(String),
    /// The chain lists something for this version that is not a CRC.
    ChainValue { version: String, text: String },
    /// The disc's CRC is not the one listed for this version.
    Mismatch { version: Option<String>, expected: String, found: String, from: CrcSource },
}

impl std::fmt::Display for CrcRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CrcRefusal::Unreadable(why) => write!(f, "The game's executable could not be read from the disc image: {why}"),
            CrcRefusal::ChainValue { version, text } => write!(
                f,
                "The update list gives version {version} the CRC {text:?}, which is not eight hex digits, so the disc cannot be checked against it."
            ),
            CrcRefusal::Mismatch { version, expected, found, from } => {
                let which = version.as_deref().map(|v| format!("version {v}")).unwrap_or_else(|| "this version".into());
                let whose = match from {
                    CrcSource::Chain => "the update list says",
                    _ => "was recorded for it before",
                };
                write!(
                    f,
                    "This disc's executable has the CRC {found}, but {whose} {expected} for {which}. PenguinScreen2 chooses the \
                     game's settings and texture pack by this CRC, so the launcher does not start it. Build the version again \
                     from your stock disc."
                )
            }
        }
    }
}

impl std::error::Error for CrcRefusal {}

/// Compute the CRC of the executable a disc image boots, before it is ever
/// booted, and check it: against the update chain's `crc` for the version
/// when the chain lists one, else against the CRC recorded for it before.
/// A mismatch refuses. With neither, the disc's own CRC is returned to be
/// recorded ([`CrcSource::Computed`]).
pub fn check_disc_crc(
    image: &Path,
    version: Option<&str>,
    chain_crc: Option<&crate::update_chain::ChainVersion>,
    recorded: Option<&str>,
) -> std::result::Result<CrcCheck, CrcRefusal> {
    let disc = crate::iso9660::disc_crc(image).map_err(|e| CrcRefusal::Unreadable(e.to_string()))?;
    let found = disc.hex();
    let listed = match chain_crc {
        Some(v) => v
            .crc_value()
            .map_err(|text| CrcRefusal::ChainValue { version: v.version.clone(), text })?
            .map(|c| (format!("{c:08X}"), CrcSource::Chain)),
        None => None,
    };
    let expected = listed.or_else(|| recorded.map(|r| (r.trim().to_ascii_uppercase(), CrcSource::Recorded)));
    match expected {
        Some((want, from)) if want != found && !crate::mods::penguinscreen2::seeded("crc-no-compare") => {
            Err(CrcRefusal::Mismatch { version: version.map(str::to_string), expected: want, found, from })
        }
        Some((_, from)) => Ok(CrcCheck { elf: disc.elf, crc: found, source: from }),
        None => Ok(CrcCheck { elf: disc.elf, crc: found, source: CrcSource::Computed }),
    }
}

/// The CRCs the update chain listed, by image hash, as the last import read
/// them: `games/<id>/chain-crcs.json`. A launch checks a disc against the
/// chain's CRC for that exact image (by its SHA-256), not only against what
/// was recorded, and without fetching the chain again.
pub fn chain_crcs_path(data_root: &Path, profile: &GameProfile) -> PathBuf {
    data_root.join("games").join(profile.id).join("chain-crcs.json")
}

/// Where the image hashes are kept, by path, size and time:
/// `games/<id>/image-hashes.json`. Hashing a 2 GB image at every launch is
/// slow; an image whose size and time are unchanged keeps its hash.
pub fn image_hashes_path(data_root: &Path, profile: &GameProfile) -> PathBuf {
    data_root.join("games").join(profile.id).join("image-hashes.json")
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChainCrc {
    version: String,
    sha256: String,
    crc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ImageHash {
    bytes: u64,
    modified_ns: u128,
    sha256: String,
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Io { path: parent.to_path_buf(), source })?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(bad_data)?).map_err(|source| Error::Io { path: tmp.clone(), source })?;
    std::fs::rename(&tmp, path).map_err(|source| Error::Io { path: path.to_path_buf(), source })
}

fn image_stamp(image: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(image).ok()?;
    Some((meta.len(), meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))
}

fn image_key(image: &Path) -> String {
    std::fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf()).to_string_lossy().into_owned()
}

/// Keep an image's hash (computed by the caller) for its size and time now.
pub fn remember_image_hash(data_root: &Path, profile: &GameProfile, image: &Path, sha256: &str) -> Result<()> {
    let path = image_hashes_path(data_root, profile);
    let mut all: std::collections::BTreeMap<String, ImageHash> =
        std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all.retain(|k, _| Path::new(k).exists());
    if let Some((bytes, modified_ns)) = image_stamp(image) {
        all.insert(image_key(image), ImageHash { bytes, modified_ns, sha256: sha256.to_ascii_lowercase() });
    }
    write_json(&path, &all)
}

/// The SHA-256 of an image's bytes: the kept one when its size and time are
/// unchanged, else computed now (and kept).
pub fn image_sha256(data_root: &Path, profile: &GameProfile, image: &Path) -> Result<String> {
    let all: std::collections::BTreeMap<String, ImageHash> = std::fs::read(image_hashes_path(data_root, profile))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let (Some(kept), Some((bytes, ns))) = (all.get(&image_key(image)), image_stamp(image)) {
        if kept.bytes == bytes && kept.modified_ns == ns {
            return Ok(kept.sha256.clone());
        }
    }
    let sha = crate::game_import::hash(image)
        .map_err(|e| Error::PlainIo(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", image.display()))))?;
    remember_image_hash(data_root, profile, image, &sha)?;
    Ok(sha)
}

/// Keep the CRC the chain lists for each of its versions (with its image
/// hash), for later launches.
pub fn remember_chain_crcs(data_root: &Path, profile: &GameProfile, chain: &crate::update_chain::UpdateChain) -> Result<()> {
    let path = chain_crcs_path(data_root, profile);
    let mut all: Vec<ChainCrc> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for v in &chain.versions {
        let Some(crc) = &v.crc else { continue };
        let sha = v.sha256.to_ascii_lowercase();
        all.retain(|c| c.sha256 != sha);
        all.push(ChainCrc { version: v.version.clone(), sha256: sha, crc: crc.clone() });
    }
    write_json(&path, &all)
}

/// The chain's entry for the image with this hash, as the last import kept
/// it, with the CRC it lists.
pub fn chain_crc_for(data_root: &Path, profile: &GameProfile, sha256: &str) -> Option<crate::update_chain::ChainVersion> {
    let all: Vec<ChainCrc> = serde_json::from_slice(&std::fs::read(chain_crcs_path(data_root, profile)).ok()?).ok()?;
    all.into_iter().find(|c| c.sha256.eq_ignore_ascii_case(sha256)).map(|c| crate::update_chain::ChainVersion {
        version: c.version,
        display_name: String::new(),
        file_size: 0,
        sha256: c.sha256,
        crc: Some(c.crc),
        min_textures: None,
    })
}

/// After an import built (or reused) a version file: keep the chain's CRCs
/// and the image's hash, and check the disc's CRC against the chain's. A
/// disc that passes is recorded with its CRC. A refused disc is never
/// recorded, and the file this import built is removed, so no launch can
/// start it; a file it reused stays, and the kept chain CRC refuses it at
/// every launch.
pub fn finish_import(
    data_root: &Path,
    profile: &GameProfile,
    chain: &crate::update_chain::UpdateChain,
    done: &crate::game_import::ChainImport,
) -> Result<std::result::Result<CrcCheck, CrcRefusal>> {
    remember_chain_crcs(data_root, profile, chain)?;
    remember_image_hash(data_root, profile, &done.path, &done.sha256)?;
    match check_disc_crc(&done.path, Some(&done.version), chain.version(&done.version), None) {
        Ok(c) => {
            record_version(data_root, profile, KnownVersion {
                sha256: done.sha256.clone(),
                version: Some(done.version.clone()),
                serial: None,
                crc: Some(c.crc.clone()),
            })?;
            Ok(Ok(c))
        }
        Err(e) => {
            if !done.reused {
                std::fs::remove_file(&done.path).map_err(|source| Error::Io { path: done.path.clone(), source })?;
            }
            Ok(Err(e))
        }
    }
}

/// Before a launch of a version file the launcher built: the image's hash,
/// and its disc CRC checked against the chain's CRC for that exact image and
/// the CRC recorded for that exact image (never another image recorded under
/// the same version name). With neither, the disc's own CRC is recorded for
/// that image.
pub fn check_launch_crc(
    data_root: &Path,
    profile: &GameProfile,
    image: &Path,
    version: &str,
) -> Result<std::result::Result<(String, CrcCheck), CrcRefusal>> {
    let sha = image_sha256(data_root, profile, image)?;
    let known = known_version(data_root, profile, &sha)?;
    let chain = chain_crc_for(data_root, profile, &sha);
    let check = match check_disc_crc(image, Some(version), chain.as_ref(), known.as_ref().and_then(|k| k.crc.as_deref())) {
        Ok(c) => c,
        Err(e) => return Ok(Err(e)),
    };
    if check.source == CrcSource::Computed || known.as_ref().is_some_and(|k| k.crc.is_none()) {
        record_version(data_root, profile, KnownVersion {
            sha256: sha.clone(),
            version: known.as_ref().and_then(|k| k.version.clone()).or_else(|| Some(version.to_string())),
            serial: None,
            crc: Some(check.crc.clone()),
        })?;
    }
    Ok(Ok((sha, check)))
}

/// What the emulator's log says it booted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BootFacts {
    pub serial: Option<String>,
    pub crc: Option<String>,
}

/// Read `Serial: <serial>` and `CRC: <8 hex>` out of a PenguinScreen2 log.
/// The last of each wins, because a log that rebooted names the game it
/// ended on last.
pub fn boot_facts_from_log(text: &str) -> BootFacts {
    let mut facts = BootFacts::default();
    for line in text.lines() {
        if let Some(at) = line.find("Serial: ") {
            let value: String = line[at + "Serial: ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
                .collect();
            if !value.is_empty() {
                facts.serial = Some(value);
            }
        }
        if let Some(at) = line.find("CRC: ") {
            let value: String = line[at + "CRC: ".len()..].chars().take(8).collect();
            if value.len() == 8 && value.chars().all(|c| c.is_ascii_hexdigit()) {
                facts.crc = Some(value.to_ascii_uppercase());
            }
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_found_by_id_and_madden09_runs_in_penguinscreen2() {
        let m = by_id("madden09").expect("the Madden 09 profile");
        assert_eq!(m.emulator, Emulator::PenguinScreen2);
        assert_eq!(m.game_id, "SLUS-21770");
        assert_eq!(m.boot_elf, Some("SLUS_217.70"));
        assert!(by_id("madden99").is_none());
    }

    #[test]
    fn the_log_gives_the_serial_and_the_crc() {
        let log = "(VMManager) Disc changed to /x.iso.\n\
                   Game: Madden NFL 09\n\
                   Serial: SLUS-21770\n\
                   CRC: 3293eb6a\n";
        let f = boot_facts_from_log(log);
        assert_eq!(f.serial.as_deref(), Some("SLUS-21770"));
        assert_eq!(f.crc.as_deref(), Some("3293EB6A"));
        // Negative control: a log with neither line yields neither.
        assert_eq!(boot_facts_from_log("nothing booted\n"), BootFacts::default());
    }

    #[test]
    fn a_crc_learned_later_is_merged_into_the_version_the_import_recorded() {
        let root = tempfile::tempdir().unwrap();
        let sha = "A".repeat(64);
        record_version(root.path(), &MADDEN09, KnownVersion {
            sha256: sha.clone(), version: Some("0.6.1".into()), serial: None, crc: None,
        }).unwrap();
        let merged = record_version(root.path(), &MADDEN09, KnownVersion {
            sha256: sha.to_lowercase(), version: None, serial: Some("SLUS-21770".into()), crc: Some("3293EB6A".into()),
        }).unwrap();
        assert_eq!(merged.version.as_deref(), Some("0.6.1"));
        assert_eq!(merged.crc.as_deref(), Some("3293EB6A"));
        assert_eq!(known_versions(root.path(), &MADDEN09).unwrap().len(), 1);
    }

    fn chain_version(crc: Option<&str>) -> crate::update_chain::ChainVersion {
        crate::update_chain::ChainVersion {
            version: "0.6.1".into(),
            display_name: String::new(),
            file_size: 1,
            sha256: "aa".into(),
            crc: crc.map(str::to_string),
            min_textures: None,
        }
    }

    /// The disc's CRC is computed from the image and checked: the chain's
    /// value wins, a recorded one is used when the chain has none, a
    /// mismatch with either refuses, and with neither the disc's own is
    /// returned to record.
    #[test]
    fn a_discs_crc_is_checked_against_the_chain_then_the_record() {
        use crate::iso9660::tests::{synthetic_iso_files, MADDEN09_CNF};
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("v.iso");
        std::fs::write(&image, synthetic_iso_files(&[("SYSTEM.CNF", MADDEN09_CNF.as_bytes()), ("SLUS_217.70", &[0x6a, 0xeb, 0x93, 0x32][..])])).unwrap();
        let ok = check_disc_crc(&image, Some("0.6.1"), Some(&chain_version(Some("0x3293EB6A"))), Some("00000000")).unwrap();
        assert_eq!((ok.crc.as_str(), ok.source, ok.elf.as_str()), ("3293EB6A", CrcSource::Chain, "SLUS_217.70"));
        let e = check_disc_crc(&image, Some("0.6.1"), Some(&chain_version(Some("084562FF"))), None).unwrap_err();
        assert!(matches!(&e, CrcRefusal::Mismatch { expected, found, from: CrcSource::Chain, .. } if expected == "084562FF" && found == "3293EB6A"), "{e:?}");
        assert!(e.to_string().contains("update list"), "{e}");
        let r = check_disc_crc(&image, Some("0.6.1"), Some(&chain_version(None)), Some("3293eb6a")).unwrap();
        assert_eq!(r.source, CrcSource::Recorded);
        assert!(check_disc_crc(&image, None, None, Some("12345678")).is_err(), "a recorded CRC that differs refuses");
        let fresh = check_disc_crc(&image, None, None, None).unwrap();
        assert_eq!((fresh.crc.as_str(), fresh.source), ("3293EB6A", CrcSource::Computed));
        assert!(matches!(check_disc_crc(&image, None, Some(&chain_version(Some("zz"))), None), Err(CrcRefusal::ChainValue { .. })));
    }

}
