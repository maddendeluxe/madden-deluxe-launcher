//! The findings of an independent review of the texture code, each as a test that fails on the code
//! before its fix and passes after. The probes these port printed what they
//! saw; these assert what must hold. Entry points that moved out of the CLI
//! and the session are reached through `texc_api`.

use std::path::{Path, PathBuf};

use crate::game_import::{version_file, ChainImport};
use crate::game_profile::{known_versions, record_version, KnownVersion, MADDEN09};
use crate::iso9660::tests::{synthetic_iso_files, MADDEN09_CNF};
use crate::mods::penguinscreen2 as pk;
use crate::mods::ps2_conversion as conv;
use crate::texc_api as api;

const SERIAL: &str = "SLUS-21770";
const CRC: u32 = 0x3293_EB6A;
/// The executable word whose CRC is 3293EB6A, and one whose CRC is 084562FF.
const ELF_3293: [u8; 4] = [0x6a, 0xeb, 0x93, 0x32];
const ELF_0845: [u8; 4] = [0xff, 0x62, 0x45, 0x08];

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn listing(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if e.file_type().unwrap().is_dir() {
                    stack.push(e.path());
                } else {
                    out.push(e.path().strip_prefix(root).unwrap().to_string_lossy().into_owned());
                }
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- F1 / F1b

fn disc(path: &Path, elf: &[u8]) {
    put(path, &synthetic_iso_files(&[("SYSTEM.CNF", MADDEN09_CNF.as_bytes()), ("SLUS_217.70", elf)]));
}

fn chain_for(sha: &str, crc: &str) -> crate::update_chain::UpdateChain {
    let text = format!(
        r#"{{"schemaVersion":2,"productName":"T","latestVersion":"0.6.1","outputFileName":"t.iso","versions":[
            {{"version":"original","fileSize":1,"sha256":"{}"}},
            {{"version":"0.6.1","fileSize":1,"sha256":"{sha}","crc":"{crc}"}}],"updates":[]}}"#,
        "0".repeat(64)
    );
    crate::update_chain::UpdateChain::parse(text.as_bytes()).unwrap()
}

/// F1 (probe P13): the import refuses a disc whose CRC is not the chain's.
/// Before the fix it recorded the version with no CRC and left the image,
/// and the next launch computed that wrong CRC, recorded it and started the
/// disc. Now no launch starts it: the image the import built is removed,
/// and one it reused is refused by the chain's CRC kept for that image.
#[test]
fn f1_a_disc_the_import_refused_is_never_started() {
    for reused in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let image = version_file(&data, &MADDEN09, "0.6.1");
        disc(&image, &ELF_0845);
        let sha = crate::game_import::hash(&image).unwrap();
        let done = ChainImport { path: image.clone(), version: "0.6.1".into(), sha256: sha.clone(), reused, applied: Vec::new() };
        let at_import = api::finish_import(&data, &MADDEN09, &chain_for(&sha, "3293EB6A"), &done).unwrap();
        assert!(at_import.is_err(), "reused {reused}: the import refuses 084562FF for 0.6.1");
        let started = image.exists() && matches!(api::check_launch_crc(&data, &MADDEN09, &image, "0.6.1"), Ok(Ok(_)));
        assert!(!started, "reused {reused}: a launch started the disc the import refused; store {:?}", known_versions(&data, &MADDEN09));
        assert!(
            known_versions(&data, &MADDEN09).unwrap().iter().all(|k| k.crc.as_deref() != Some("084562FF")),
            "reused {reused}: the refused CRC was recorded"
        );
    }
}

/// Positive control for F1: a disc whose CRC is the chain's is recorded at
/// import and started at launch (from the kept hash, the chain's CRC).
#[test]
fn f1_control_a_matching_disc_is_recorded_and_started() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    let image = version_file(&data, &MADDEN09, "0.6.1");
    disc(&image, &ELF_3293);
    let sha = crate::game_import::hash(&image).unwrap();
    let done = ChainImport { path: image.clone(), version: "0.6.1".into(), sha256: sha.clone(), reused: false, applied: Vec::new() };
    let c = api::finish_import(&data, &MADDEN09, &chain_for(&sha, "3293EB6A"), &done).unwrap().unwrap();
    assert_eq!(c.crc, "3293EB6A");
    let (_, launch) = api::check_launch_crc(&data, &MADDEN09, &image, "0.6.1").unwrap().unwrap();
    assert_eq!(launch.crc, "3293EB6A");
    assert!(image.exists());
}

/// F1b (probe Q1): a wrong CRC was recorded for an earlier image of 0.6.1;
/// the player then rebuilt 0.6.1 correctly (another image, the chain's CRC).
/// The launch looked the record up by version name, found the earlier
/// image's wrong CRC, and refused the correct disc. The record is now keyed
/// by the image's own SHA-256.
#[test]
fn f1b_a_correct_rebuild_is_never_refused_for_an_earlier_images_record() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    record_version(&data, &MADDEN09, KnownVersion { sha256: "aa".repeat(32), version: Some("0.6.1".into()), serial: None, crc: Some("084562FF".into()) }).unwrap();
    let image = version_file(&data, &MADDEN09, "0.6.1");
    disc(&image, &ELF_3293);
    let sha = crate::game_import::hash(&image).unwrap();
    let done = ChainImport { path: image.clone(), version: "0.6.1".into(), sha256: sha.clone(), reused: false, applied: Vec::new() };
    api::finish_import(&data, &MADDEN09, &chain_for(&sha, "3293EB6A"), &done).unwrap().unwrap();
    let launch = api::check_launch_crc(&data, &MADDEN09, &image, "0.6.1").unwrap();
    assert!(launch.is_ok(), "the correct rebuild was refused: {:?}", launch.err().map(|e| e.to_string()));
    // Negative control: a disc that really differs from its own record is refused.
    let other = version_file(&data, &MADDEN09, "0.6");
    disc(&other, &ELF_0845);
    let other_sha = crate::game_import::hash(&other).unwrap();
    record_version(&data, &MADDEN09, KnownVersion { sha256: other_sha, version: Some("0.6".into()), serial: None, crc: Some("3293EB6A".into()) }).unwrap();
    assert!(matches!(api::check_launch_crc(&data, &MADDEN09, &other, "0.6"), Ok(Err(_))), "a disc unlike its own record is refused");
}

// ------------------------------------------------------------ F2 / F2b / F3

// The shipped files name the versions they cover in `mod.version` (newer PenguinScreen2 builds).
const SHIPPED_TEXT: &[u8] = b"SLUS-21770:\n  kind: conversion\n  version: \"1\"\n  enabled: true\n  mod: { name: \"Madden 09 Deluxe\", version: \"0.6 / 0.6.1\", by: \"the Madden Deluxe team\" }\n  crcs: [0x3293EB6A, 0x084562FF]\n";

/// F2b (probe P5): the emulator ships a conversion for the CRC after the
/// launcher wrote its own. The emulator reads the user tier first, so the
/// launcher's file hid the team's. Now the launcher's own file is removed
/// when the shipped file's `mod.version` covers its version (here "0.6 /
/// 0.6.1" for 0.6.1); one that does not cover it is overridden instead
/// (`ps2_conversion` tests).
#[test]
fn f2b_the_launchers_file_goes_when_the_emulator_ships_one() {
    for shipped_name in ["madden09-deluxe-0-6-1--v1.yaml", "madden09-deluxe-0-6--v1.yaml"] {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("PenguinScreen2");
        let exe = t.path().join("bin/pscreen2-qt");
        put(&exe, b"#!/bin/sh\n");
        let first = conv::ensure_conversion(&data, &api::shipped_vrmods(&exe, SERIAL), SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        assert!(matches!(first, conv::ConversionOutcome::Written(_)), "{first:?}");
        put(&t.path().join("bin/resources/vr-mods/public/SLUS-21770").join(shipped_name), SHIPPED_TEXT);
        let second = conv::ensure_conversion(&data, &api::shipped_vrmods(&exe, SERIAL), SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        assert!(matches!(second, conv::ConversionOutcome::Listed { ours: false, .. }), "{second:?}");
        assert!(listing(&data.join("vrmods")).is_empty(), "{shipped_name}: the launcher's own file is still in the user tier: {:?}", listing(&data.join("vrmods")));
    }
}

/// F2 (an AppImage): the emulator bundles its vr-mods inside its AppImage,
/// where the launcher did not look, so it wrote a second file for a CRC the
/// AppImage already lists. Now it reads them inside the AppImage (data
/// blocks and compressed fragments both).
#[test]
fn f2_a_conversion_bundled_in_the_appimage_gets_no_second_file() {
    for fragments in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("PenguinScreen2");
        let app = t.path().join("PenguinScreen2.AppImage");
        let files: [(&str, &[u8]); 2] =
            [("usr/bin/pscreen2-qt", b"\x7fELF"), ("usr/bin/resources/vr-mods/public/SLUS-21770/madden09-deluxe-0-6-1--v1.yaml", SHIPPED_TEXT)];
        put(&app, &crate::appimage::stand_in_appimage_with(&files, b"", fragments));
        let out = conv::ensure_conversion(&data, &api::shipped_vrmods(&app, SERIAL), SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        assert!(matches!(out, conv::ConversionOutcome::Listed { ours: false, .. }), "fragments {fragments}: {out:?}");
        assert!(listing(&data.join("vrmods")).is_empty(), "fragments {fragments}: a second file was written: {:?}", listing(&data.join("vrmods")));
        // Negative control: an AppImage that bundles none for this CRC gets the launcher's file.
        let other: [(&str, &[u8]); 2] =
            [("usr/bin/pscreen2-qt", b"\x7fELF"), ("usr/bin/resources/vr-mods/public/SLUS-21770/other--v1.yaml", b"SLUS-21770:\n  crcs: [0x11112222]\n")];
        put(&app, &crate::appimage::stand_in_appimage_with(&other, b"", fragments));
        let out = conv::ensure_conversion(&data, &api::shipped_vrmods(&app, SERIAL), SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        assert!(matches!(out, conv::ConversionOutcome::Written(_)), "fragments {fragments}: {out:?}");
    }
}

/// F3 (probes P6, P7): the player's own conversion lists the CRC in a block
/// list, in a lower-case serial folder, one folder deeper, or as a list
/// item's key; the emulator reads each, and the launcher wrote a second file
/// beside it. Now none gets a second file.
#[test]
fn f3_a_players_conversion_in_any_form_gets_no_second_file() {
    let cases: [(&str, &str); 5] = [
        ("vrmods/SLUS-21770/my-deluxe--v1.yaml", "SLUS-21770:\n  kind: conversion\n  crcs:\n    - 0x3293EB6A\n"),
        ("vrmods/SLUS-21770/my-deluxe--v1.yaml", "SLUS-21770:\n  kind: conversion\n  crcs: [\n    0x084562FF,\n    0x3293EB6A ]\n"),
        ("vrmods/slus-21770/my-deluxe--v1.yaml", "SLUS-21770:\n  kind: conversion\n  crcs: [0x3293EB6A]\n"),
        ("vrmods/SLUS-21770/mine/my-deluxe--v1.yaml", "SLUS-21770:\n  kind: conversion\n  crcs: [0x3293EB6A]\n"),
        ("vrmods/SLUS-21770/my-deluxe--v1.yaml", "SLUS-21770:\n  - crcs: [3293eb6a]\n    kind: conversion\n"),
    ];
    for (rel, text) in cases {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("PenguinScreen2");
        put(&data.join(rel), text.as_bytes());
        let out = conv::ensure_conversion(&data, &[], SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
        assert!(matches!(out, conv::ConversionOutcome::Listed { ours: false, .. }), "{rel}: {out:?}");
        assert_eq!(listing(&data.join("vrmods")).len(), 1, "{rel}: {:?}", listing(&data.join("vrmods")));
    }
    // Negative control: a file listing other CRCs, or naming the CRC only in a comment, lists nothing.
    for text in ["SLUS-21770:\n  crcs:\n    - 0x084562FF\n  other: 3293EB6A\n", "# crcs: [0x3293EB6A]\nSLUS-21770:\n  crcs: [0x1]\n"] {
        assert!(!conv::lists_crc(text, CRC), "{text}");
    }
}

/// F12 (probe Q2): PenguinScreen2's Mods menu turns the launcher's
/// conversion off by rewriting `enabled: false`; the next launch rewrote it
/// `enabled: true`. The player's switch now stays, also when the file is
/// rewritten for a new pack name.
#[test]
fn f12_the_players_enabled_switch_on_the_launchers_conversion_stays() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("PenguinScreen2");
    conv::ensure_conversion(&data, &[], SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
    let path = data.join("vrmods/SLUS-21770/madden09-deluxe-launcher-0-6-1--v1.yaml");
    let off = std::fs::read_to_string(&path).unwrap().replace("  enabled: true\n", "  enabled: false\n");
    std::fs::write(&path, &off).unwrap();
    conv::ensure_conversion(&data, &[], SERIAL, "0.6.1", CRC, "madden09deluxe-0-6-1").unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("  enabled: false\n"), "the same launch turned it back on");
    conv::ensure_conversion(&data, &[], SERIAL, "0.6.1", CRC, "madden09deluxe-shared").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("  enabled: false\n") && text.contains("pack: \"madden09deluxe-shared\""), "{text}");
}

// ------------------------------------------------------------- the mods

const K: &str = "aaaa0000bbbb1111-00000d14.png";

struct Fx {
    _t: tempfile::TempDir,
    pack: PathBuf,
    mods: PathBuf,
}

impl Fx {
    fn req(&self, mods: &[&str]) -> pk::ModsRequest {
        pk::ModsRequest { pack: self.pack.clone(), mods_root: self.mods.clone(), mods: mods.iter().map(|s| s.to_string()).collect() }
    }
    fn apply(&self, mods: &[&str]) -> Result<pk::ModsReport, String> {
        let plan = pk::plan_mods(&self.req(mods)).map_err(|e| format!("PLAN: {e}"))?;
        pk::apply_mods_unlocked(&plan).map_err(|e| format!("APPLY: {e}"))
    }
    /// Visible (not dash-hidden) files of key K.
    fn visible_k(&self) -> Vec<String> {
        listing(&self.pack)
            .into_iter()
            .filter(|r| {
                let name = r.rsplit('/').next().unwrap();
                !name.starts_with('-') && !name.starts_with('.') && pk::texture_key(r) == pk::texture_key(K)
            })
            .collect()
    }
    fn placed(&self) -> PathBuf {
        self.pack.join(format!("- 1 2 user-customs/A/{K}"))
    }
}

fn fx() -> Fx {
    let t = tempfile::tempdir().unwrap();
    let emu = t.path().join("PenguinScreen2");
    let pack = pk::replacements_dir(&emu, SERIAL).join("madden09deluxe-0-6-1--v0.6.1");
    put(&pack.join(format!("field/{K}")), b"PACK-FIELD");
    put(&pack.join("other/cccc-00000001.png"), b"PACK-OTHER");
    let mods = emu.join("textures/SLUS-21770/madden09deluxe-0-6-1/MODS");
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/A/{K}")), b"MOD-A-FIELD");
    Fx { _t: t, pack, mods }
}

/// The record as an apply leaves it when it stops after its claim: each
/// placed path claimed, with no size or time yet.
fn claim_only(f: &Fx) {
    let p = f.pack.join(pk::MODS_RECORD);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    for (_, e) in v["placed"].as_object_mut().unwrap().iter_mut() {
        let o = e.as_object_mut().unwrap();
        for k in ["bytes", "modified_ns", "source_bytes", "source_modified_ns"] {
            o.remove(k);
        }
    }
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let _ = std::fs::remove_file(f.pack.join(".launcher-mods.copy.json"));
}

/// F4 (probe P2): an apply stopped after its claim. A claimed path holding
/// the mod file's exact bytes was never the launcher's again (orphaned for
/// good, the mod never turned off); a partial copy stayed and counted as
/// applied. Now the exact copy is adopted, a partial copy is removed, and
/// the mod can always be turned off.
#[test]
fn f4_an_interrupted_apply_never_strands_its_own_files() {
    // The whole copy was made: adopted, then turned off.
    let f = fx();
    f.apply(&["Mod A"]).unwrap();
    claim_only(&f);
    f.apply(&["Mod A"]).unwrap();
    let record = pk::read_record(&f.pack).unwrap().unwrap();
    assert!(record.placed.values().all(|p| p.bytes.is_some()), "the exact copy was not adopted: {record:?}");
    f.apply(&[]).unwrap();
    assert!(!f.placed().exists(), "the mod could not be turned off: its file stayed");

    // Turned off straight after the stop.
    let f = fx();
    f.apply(&["Mod A"]).unwrap();
    claim_only(&f);
    f.apply(&[]).unwrap();
    assert!(!f.placed().exists(), "turning the mod off after the stop left its file");

    // A partial copy: replaced by the whole file while on, removed when off.
    let f = fx();
    f.apply(&["Mod A"]).unwrap();
    claim_only(&f);
    std::fs::write(f.placed(), b"MOD-A").unwrap();
    f.apply(&["Mod A"]).unwrap();
    assert_eq!(std::fs::read(f.placed()).unwrap(), b"MOD-A-FIELD", "the partial copy stayed as the mod's file");
    let f2 = fx();
    f2.apply(&["Mod A"]).unwrap();
    claim_only(&f2);
    std::fs::write(f2.placed(), b"MOD-A").unwrap();
    f2.apply(&[]).unwrap();
    assert!(!f2.placed().exists(), "the partial copy stayed after the mod was turned off");
    assert_eq!(f2.visible_k(), vec![format!("field/{K}")], "the pack's own file is back");

    // Negative control: a file at a claimed path that is not a copy of the mod's is left.
    let g = fx();
    g.apply(&["Mod A"]).unwrap();
    claim_only(&g);
    std::fs::write(g.placed(), b"THE PLAYER'S OWN").unwrap();
    g.apply(&[]).unwrap();
    assert_eq!(std::fs::read(g.placed()).unwrap(), b"THE PLAYER'S OWN");
}

/// F7 (probe P3): the pack put a hidden file back under its own name (a
/// re-install) while the mod was on. The launcher left both, the pack's own
/// field showed beside the mod's, and the apply after that refused, which
/// stopped the launch. Now the same bytes are repaired (the hidden copy
/// kept); other bytes start the game without mods, said, never blocked.
#[test]
fn f7_a_pack_file_beside_its_hidden_copy_never_blocks_the_launch() {
    let f = fx();
    f.apply(&["Mod A"]).unwrap();
    put(&f.pack.join(format!("field/{K}")), b"PACK-FIELD");
    let launch = api::launch_mods(&f.req(&["Mod A"]));
    assert!(launch.is_ok(), "the launch was stopped: {launch:?}");
    assert_eq!(f.visible_k(), vec![format!("- 1 2 user-customs/A/{K}")], "the pack's own field shows beside the mod's");
    assert!(api::launch_mods(&f.req(&["Mod A"])).is_ok(), "the next launch was stopped");
    f.apply(&[]).unwrap();
    assert_eq!(listing(&f.pack), vec![format!("field/{K}"), "other/cccc-00000001.png".to_string()]);

    // Both present with different bytes and no record of the hide: the game starts, nothing changes.
    let g = fx();
    put(&g.pack.join(format!("field/-{K}")), b"ANOTHER FIELD");
    let before = listing(&g.pack);
    let launch = api::launch_mods(&g.req(&["Mod A"]));
    assert!(launch.is_ok(), "the launch was stopped: {launch:?}");
    let (report, notes) = launch.unwrap();
    assert!(report.is_none() && notes.len() == 1, "{report:?} {notes:?}");
    assert_eq!(listing(&g.pack), before, "a file was changed");
}

/// F8 (probe Q4): one list of turned-on mods serves every kept version, and
/// each version's MODS folder is its own; a mod missing from this version's
/// folder refused the plan and stopped the launch. Now it is skipped with a
/// sentence.
#[test]
fn f8_a_turned_on_mod_this_version_lacks_is_skipped_with_a_sentence() {
    let f = fx();
    let plan = pk::plan_mods(&f.req(&["Mod A", "Wild Card Field"]));
    let plan = plan.unwrap_or_else(|e| panic!("the plan was refused: {e}"));
    assert_eq!(plan.mods, vec!["Mod A".to_string()]);
    assert!(plan.notes.iter().any(|n| n.contains("Wild Card Field") && n.contains("skipped")), "{:?}", plan.notes);
    pk::apply_mods_unlocked(&plan).unwrap();
    assert_eq!(f.visible_k(), vec![format!("- 1 2 user-customs/A/{K}")], "the mod that is there was applied");
    // Negative control: a bad mod name is still refused.
    assert!(pk::plan_mods(&f.req(&["../x"])).is_err());
}

/// F9 (probe Q3): a damaged record lost the launcher's hides, so turning
/// the mod off left the pack's own file hidden for good. Now the record's
/// copy is read; with both damaged, a hidden pack file whose texture a mod
/// in the mods folder replaces is found again and given back.
#[test]
fn f9_a_damaged_record_never_leaves_a_pack_file_hidden_for_good() {
    for both in [false, true] {
        let f = fx();
        f.apply(&["Mod A"]).unwrap();
        // A file disabled by someone else, of a texture no mod has: stays disabled.
        put(&f.pack.join("other/-dddd-00000009.png"), b"DISABLED BY THE PLAYER");
        std::fs::write(f.pack.join(pk::MODS_RECORD), b"{ not json").unwrap();
        if both {
            std::fs::write(f.pack.join(".launcher-mods.copy.json"), b"{ not json either").unwrap();
        }
        let r = f.apply(&[]);
        assert!(r.is_ok(), "both {both}: {r:?}");
        assert!(f.pack.join(format!("field/{K}")).exists(), "both {both}: the pack's own file is still hidden: {:?}", listing(&f.pack));
        assert!(!f.pack.join(format!("field/-{K}")).exists(), "both {both}");
        assert!(f.pack.join("other/-dddd-00000009.png").exists(), "both {both}: a file the launcher did not hide was given its name");
    }
}

// --------------------------------------------------------------- prune

struct PruneFx {
    _t: tempfile::TempDir,
    data: PathBuf,
    emu: PathBuf,
}

impl PruneFx {
    fn textures(&self) -> PathBuf {
        self.emu.join("textures/SLUS-21770")
    }
    fn pack(&self) -> PathBuf {
        pk::replacements_dir(&self.emu, SERIAL).join("madden09deluxe-0-6-1--v1")
    }
    fn plan(&self) -> crate::kept_versions::PrunePlan {
        let kept = crate::kept_versions::kept_versions(&self.data, &MADDEN09, &crate::settings::Settings::default(), &self.emu).unwrap();
        crate::kept_versions::plan_prune(&kept, &["0.6.1".into()], None, None).unwrap()
    }
}

fn prune_fx() -> PruneFx {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    let emu = t.path().join("emu/PenguinScreen2");
    for v in ["0.6", "0.6.1"] {
        put(&version_file(&data, &MADDEN09, v), b"ISO");
    }
    let repl = pk::replacements_dir(&emu, SERIAL);
    put(&repl.join("madden09deluxe-0-6--v1/a.png"), b"P");
    put(&repl.join(format!("madden09deluxe-0-6-1--v1/field/{K}")), b"PACK-FIELD");
    put(&emu.join("textures/SLUS-21770/madden09deluxe-0-6-1/.pack-install.json"), b"{}");
    PruneFx { _t: t, data, emu }
}

/// F5 (probe P9): prune removed the pack folder and its MODS folder whole,
/// with the player's own textures in the pack's user-customs and the
/// player's own mods in MODS. Now those are moved aside, named, before
/// anything is removed, and the question says so; what the launcher placed
/// and the pack's own files go.
#[test]
fn f5_prune_never_deletes_the_players_own_files() {
    let f = prune_fx();
    let mods = f.textures().join("madden09deluxe-0-6-1/MODS");
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/A/{K}")), b"MOD-A-FIELD");
    put(&mods.join("My Own Mod/replacements/- 1 2 user-customs/q.png"), b"PLAYER-MOD");
    put(&f.pack().join("- 1 2 user-customs/my own/zzzz-00000001.png"), b"PLAYER-OWN");
    let req = pk::ModsRequest { pack: f.pack(), mods_root: mods.clone(), mods: vec!["Mod A".into()] };
    pk::apply_mods_unlocked(&pk::plan_mods(&req).unwrap()).unwrap();
    assert!(f.pack().join(format!("- 1 2 user-customs/A/{K}")).exists(), "fixture: the launcher placed its mod file");

    let plan = f.plan();
    let question = plan.question();
    crate::kept_versions::apply_prune_unlocked(&plan).unwrap();
    assert!(!f.pack().exists() && !version_file(&f.data, &MADDEN09, "0.6.1").exists(), "the disc and the pack go");
    let all = listing(&f.textures());
    let kept_own = all.iter().any(|p| p.starts_with("launcher-kept_") && p.ends_with("my own/zzzz-00000001.png"));
    let kept_mod = all.iter().any(|p| p.starts_with("launcher-kept_") && p.ends_with("My Own Mod/replacements/- 1 2 user-customs/q.png"));
    assert!(kept_own && kept_mod, "the player's files were deleted; left under textures: {all:?}");
    assert!(question.contains("Kept") && question.contains("launcher-kept_"), "the question does not say what is kept:\n{question}");
    // Positive control: the file the launcher placed is removed, not kept.
    assert!(!all.iter().any(|p| p.ends_with(&format!("A/{K}")) && !p.contains("/MODS/")), "the launcher's own placed file was kept: {all:?}");
}

/// F5b: a placed
/// copy edited in the pack, at the same size and with its time put back,
/// passed the size-and-time check and the prune deleted it. Now a placed
/// file is the launcher's only while its bytes are its source's in MODS/;
/// the edited copy is kept, the unedited one (the positive control) goes.
/// Seed `placed-size-and-time-only` (the old check) must turn this RED.
#[test]
fn f5b_prune_keeps_a_placed_copy_edited_at_the_same_size_and_time() {
    let f = prune_fx();
    let mods = f.textures().join("madden09deluxe-0-6-1/MODS");
    const K2: &str = "cccc2222dddd3333-00000d14.png";
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/A/{K}")), b"MOD-A-FIELD");
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/B/{K2}")), b"MOD-A-OTHER");
    let req = pk::ModsRequest { pack: f.pack(), mods_root: mods.clone(), mods: vec!["Mod A".into()] };
    pk::apply_mods_unlocked(&pk::plan_mods(&req).unwrap()).unwrap();
    let edited = f.pack().join(format!("- 1 2 user-customs/A/{K}"));
    let untouched = f.pack().join(format!("- 1 2 user-customs/B/{K2}"));
    assert!(edited.exists() && untouched.exists(), "fixture: the launcher placed both mod files");
    // The player's edit: same size, time put back.
    let when = std::fs::metadata(&edited).unwrap().modified().unwrap();
    std::fs::write(&edited, b"MOD-A-EDIT!").unwrap();
    std::fs::OpenOptions::new().write(true).open(&edited).unwrap().set_modified(when).unwrap();
    assert_eq!(std::fs::metadata(&edited).unwrap().modified().unwrap(), when, "fixture: the time was put back");

    let plan = f.plan();
    let question = plan.question();
    crate::kept_versions::apply_prune_unlocked(&plan).unwrap();
    let all = listing(&f.textures());
    let kept_edit: Vec<&String> =
        all.iter().filter(|p| p.starts_with("launcher-kept_") && !p.contains("/MODS/") && p.ends_with(&format!("A/{K}"))).collect();
    assert_eq!(kept_edit.len(), 1, "the player's edited copy was deleted; left under textures: {all:?}\n{question}");
    assert_eq!(std::fs::read(f.textures().join(kept_edit[0])).unwrap(), b"MOD-A-EDIT!");
    // Positive control: the unedited placed copy is the launcher's and goes.
    assert!(!all.iter().any(|p| p.ends_with(&format!("B/{K2}")) && !p.contains("/MODS/")), "the unedited placed file was kept: {all:?}");
}

/// F5c: a placed copy
/// the player edits WHILE the prune runs (after the placed set is read, at
/// the same size with its time put back) was deleted. Now each placed copy
/// is hashed when the set is read and deleted only if its bytes are still
/// those; the edited copy stays, the unedited one (the positive control)
/// goes. Seed `prune-placed-by-name` (the old delete by name) turns it RED.
#[cfg(any(unix, windows))]
#[test]
fn f5c_prune_keeps_a_placed_copy_edited_while_it_runs() {
    let f = prune_fx();
    let mods = f.textures().join("madden09deluxe-0-6-1/MODS");
    const K2: &str = "cccc2222dddd3333-00000d14.png";
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/A/{K}")), b"MOD-A-FIELD");
    put(&mods.join(format!("Mod A/replacements/- 1 2 user-customs/B/{K2}")), b"MOD-A-OTHER");
    let req = pk::ModsRequest { pack: f.pack(), mods_root: mods.clone(), mods: vec!["Mod A".into()] };
    pk::apply_mods_unlocked(&pk::plan_mods(&req).unwrap()).unwrap();
    let edited = f.pack().join(format!("- 1 2 user-customs/A/{K}"));
    let untouched = f.pack().join(format!("- 1 2 user-customs/B/{K2}"));
    assert!(edited.exists() && untouched.exists(), "fixture: the launcher placed both mod files");
    let plan = f.plan();
    // The player's edit lands between the hash and the delete.
    let target = edited.clone();
    crate::kept_versions::hook_between_hash_and_delete(Some(Box::new(move |root: &Path, rel: &str| {
        if root.join(rel) == target {
            let when = std::fs::metadata(&target).unwrap().modified().unwrap();
            std::fs::write(&target, b"MOD-A-EDIT!").unwrap();
            std::fs::OpenOptions::new().write(true).open(&target).unwrap().set_modified(when).unwrap();
        }
    })));
    let r = crate::kept_versions::apply_prune_unlocked(&plan);
    crate::kept_versions::hook_between_hash_and_delete(None);
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(std::fs::read(&edited).ok().as_deref(), Some(&b"MOD-A-EDIT!"[..]), "the player's edit was deleted: {:?}", listing(&f.textures()));
    assert!(!untouched.exists(), "the unedited placed copy was kept");
    assert!(!version_file(&f.data, &MADDEN09, "0.6.1").exists(), "the disc stayed");
}

/// F5d: the disc is
/// replaced between the question and the apply, by a file of another size,
/// then by one of the same size with another time: refused, nothing moved,
/// the new file kept. Control: the disc as listed goes. Seed
/// `prune-disc-no-compare` turns it RED.
#[test]
fn f5d_prune_refuses_a_disc_swapped_for_another_file() {
    let f = prune_fx();
    let disc = version_file(&f.data, &MADDEN09, "0.6.1");
    let when = std::fs::metadata(&disc).unwrap().modified().unwrap();
    let before = listing(&f.emu);
    let plan = f.plan();
    for (what, bytes, time) in [("another size", &b"ISO-2"[..], when), ("same size, another time", &b"OSI"[..], when + std::time::Duration::from_secs(7))] {
        std::fs::remove_file(&disc).unwrap();
        put(&disc, bytes);
        std::fs::OpenOptions::new().write(true).open(&disc).unwrap().set_modified(time).unwrap();
        let e = crate::kept_versions::apply_prune_unlocked(&plan).expect_err(what).to_string();
        assert!(e.contains("is not the file listed"), "{what}: {e}");
        assert_eq!(std::fs::read(&disc).unwrap(), bytes, "{what}: the new file went");
        assert_eq!(listing(&f.emu), before, "{what}: something moved");
    }
    std::fs::remove_file(&disc).unwrap();
    put(&disc, b"ISO");
    std::fs::OpenOptions::new().write(true).open(&disc).unwrap().set_modified(when).unwrap();
    crate::kept_versions::apply_prune_unlocked(&plan).expect("the disc as listed did not go");
    assert!(!disc.exists() && !f.pack().exists());
}

/// F15 (probe P9b): a pack lock whose process is gone blocked prune for
/// good, while an apply takes such a lock over. Now prune takes it over too;
/// a live holder still refuses.
#[test]
fn f15_prune_takes_over_a_dead_lock_as_an_apply_does() {
    let f = prune_fx();
    let lock = pk::pack_lock_path(&pk::replacements_dir(&f.emu, SERIAL), "madden09deluxe-0-6-1");
    put(&lock, b"{\"holder\":\"textures-downloader\",\"pid\":2147483646}");
    let r = crate::kept_versions::apply_prune_unlocked(&f.plan());
    assert!(r.is_ok(), "a dead lock blocked the prune: {r:?}");
    assert!(!f.pack().exists() && !lock.exists());
    // Negative control: a live holder refuses, and nothing is removed.
    let g = prune_fx();
    let lock = pk::pack_lock_path(&pk::replacements_dir(&g.emu, SERIAL), "madden09deluxe-0-6-1");
    put(&lock, format!("{{\"holder\":\"textures-downloader\",\"pid\":{}}}", std::process::id()).as_bytes());
    assert!(crate::kept_versions::apply_prune_unlocked(&g.plan()).is_err());
    assert!(g.pack().exists() && version_file(&g.data, &MADDEN09, "0.6.1").exists());
}

// ---------------------------------------------------------------- F17

/// F17: the launch said "the disc's CRC first: a mismatch refuses before
/// anything changes" but checked it after writing the emulator's settings.
/// The check now comes first in the PenguinScreen2 start.
#[test]
fn f17_the_disc_crc_is_checked_before_anything_is_written() {
    let src = include_str!("session.rs");
    let start = src.find("fn run_penguinscreen2(").expect("the PenguinScreen2 start");
    let body = &src[start..];
    let crc = body.find("check_image_crc(").expect("the CRC check");
    let write = body.find("prepare_penguinscreen2(").expect("the settings write");
    assert!(crc < write, "the CRC is checked after the emulator's settings are written");
}
