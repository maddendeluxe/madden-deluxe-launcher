//! The one pack folder in the states it meets in the field: a pack the
//! downloader installed and syncs, the player's own files in it, a mod the
//! player applied by hand, locks, links, damaged records, and the folder an
//! earlier launcher build composed. Each test states the safe outcome:
//! nothing the launcher did not place or hide is removed, renamed or
//! overwritten, and turning a mod off gives the pack back exactly.

use super::*;
use std::collections::BTreeMap;

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

const FIELD: &str = "1 - Fields Replacements/f1-f1-00006214.png";
const FIELD_DDS: &str = "1 - Fields Replacements/f1-f1-00002214.dds";
const MOD_FIELD: &str = "- 1 2 user-customs/- 1 wild card/f1-f1-00006214.png";

struct Fx {
    _dir: tempfile::TempDir,
    emu: PathBuf,
    mods: PathBuf,
}

impl Fx {
    fn repl(&self) -> PathBuf {
        replacements_dir(&self.emu, "SLUS-21770")
    }
    fn pack(&self) -> PathBuf {
        self.repl().join("madden09deluxe-0-6-1--v1")
    }
    fn lock(&self) -> PathBuf {
        pack_lock_path(&self.repl(), "madden09deluxe-0-6-1")
    }
    fn req(&self, mods: &[&str]) -> ModsRequest {
        ModsRequest { pack: self.pack(), mods_root: self.mods.clone(), mods: mods.iter().map(|s| s.to_string()).collect() }
    }
}

/// The pack as the downloader installs it (both TCC spellings of a field
/// occur in real packs), one Deluxe JSGME mod beside it, the player's own
/// texture under user-customs and the emulator's dumps.
fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let emu = dir.path().join("managed/PenguinScreen2");
    let pack = replacements_dir(&emu, "SLUS-21770").join("madden09deluxe-0-6-1--v1");
    put(&pack, "teams/a-a-00000001.png", b"team a");
    put(&pack, FIELD, b"stock field");
    put(&pack, FIELD_DDS, b"stock field, other spelling");
    put(&pack, "scorebug/s-s-00000002.png", b"scorebug");
    put(&pack, "user-customs/mine-mine-00000003.png", b"the player's own");
    put(&emu, "textures/SLUS-21770/dumps/d-d-00000004.png", b"an emulator dump");
    let mods = emu.join("textures/SLUS-21770/madden09deluxe-0-6-1/MODS");
    put(&mods, &format!("Wild Card Field/replacements/{MOD_FIELD}"), b"wild card field");
    put(&mods, "Wild Card Field/readme.txt", b"readme");
    Fx { _dir: dir, emu, mods }
}

/// Every entry under `root`, never following a link: a file's bytes, or
/// the target a link names.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let t = e.file_type().unwrap();
            if t.is_symlink() {
                out.insert(rel, std::fs::read_link(e.path()).unwrap().to_string_lossy().into_owned().into_bytes());
            } else if t.is_dir() {
                stack.push((e.path(), rel));
            } else {
                out.insert(rel, std::fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

fn apply(req: &ModsRequest) -> Result<ModsReport> {
    apply_mods_unlocked(&plan_mods(req)?)
}

/// The texture downloader's sync as its `sync.rs` is written, over one pack
/// folder: `remote` is the pack repository's files now, `previous` those of
/// the last sync. It skips every path `should_skip_path` skips; deletes a
/// local file the pack put there (its folder is one the pack has, or the
/// last sync shipped it or the file it is a disabled copy of) that the
/// repository no longer has, keeping a
/// disabled copy whose enabled file the repository has; and downloads a
/// missing or changed file, to its disabled name when a disabled copy is
/// there.
fn downloader_sync(pack: &Path, remote: &BTreeMap<&str, &[u8]>, previous: &BTreeMap<&str, &[u8]>) {
    let local: BTreeMap<String, Vec<u8>> = tree(pack);
    let folders: BTreeSet<&str> = remote.keys().map(|k| k.rsplit_once('/').map_or("", |(d, _)| d)).collect();
    let enabled_of = |p: &str| -> Option<String> {
        let (dir, file) = p.rsplit_once('/').unwrap_or(("", p));
        file.strip_prefix('-').map(|f| if dir.is_empty() { f.to_string() } else { format!("{dir}/{f}") })
    };
    for path in local.keys() {
        if downloader_skips(path) || remote.contains_key(path.as_str()) {
            continue;
        }
        let parent = path.rsplit_once('/').map_or("", |(d, _)| d);
        let shipped = previous.contains_key(path.as_str()) || enabled_of(path).is_some_and(|e| previous.contains_key(e.as_str()));
        if !folders.contains(parent) && !shipped {
            continue; // the pack never put it there
        }
        if let Some(enabled) = enabled_of(path) {
            if remote.contains_key(enabled.as_str()) && !local.contains_key(&enabled) {
                continue; // a disabled copy of a pack file
            }
        }
        std::fs::remove_file(pack.join(path)).unwrap();
    }
    for (path, bytes) in remote {
        if downloader_skips(path) {
            continue;
        }
        let disabled = hidden_path(path);
        let target = if local.contains_key(*path) || !local.contains_key(&disabled) { path.to_string() } else { disabled };
        if local.get(&target).map(Vec::as_slice) != Some(*bytes) {
            put(pack, &target, bytes);
        }
    }
}

fn remote_pack(field: &'static [u8]) -> BTreeMap<&'static str, &'static [u8]> {
    BTreeMap::from([
        ("teams/a-a-00000001.png", &b"team a"[..]),
        (FIELD, field),
        (FIELD_DDS, &b"stock field, other spelling"[..]),
        ("scorebug/s-s-00000002.png", &b"scorebug"[..]),
    ])
}

/// The harness sees what the tests rely on: its sync removes a pack-folder
/// file the repository dropped and a non-hidden record, and leaves a
/// user-customs file alone.
#[test]
fn control_the_sync_harness_removes_what_the_pack_dropped() {
    let f = fx();
    put(&f.pack(), "teams/gone-00000009.png", b"dropped from the repo");
    put(&f.pack(), "teams/launcher-mods.json", b"{}");
    downloader_sync(&f.pack(), &remote_pack(b"stock field"), &remote_pack(b"stock field"));
    assert!(!f.pack().join("teams/gone-00000009.png").exists());
    assert!(!f.pack().join("teams/launcher-mods.json").exists());
    assert!(f.pack().join("user-customs/mine-mine-00000003.png").exists());
}

/// On: the mod's file is copied in at its own path, and both pack files of
/// its texture key are hidden by the downloader's `-name` rule. Off: exactly
/// the placed file and the folders it made go, the hidden files get their
/// names back, the record goes, and the folder is byte for byte the pack
/// again; the player's and the emulator's files never change.
#[test]
fn a_mod_is_applied_in_place_and_undone_exactly() {
    let f = fx();
    let before = tree(&f.pack());
    let dumps = tree(&f.emu.join("textures/SLUS-21770/dumps"));
    let r = apply(&f.req(&["Wild Card Field"])).unwrap();
    assert_eq!((r.placed, r.hidden), (1, 2), "{r:?}");
    let on = tree(&f.pack());
    assert_eq!(on.get(MOD_FIELD).map(Vec::as_slice), Some(&b"wild card field"[..]));
    assert!(!on.contains_key(FIELD) && on.contains_key(&hidden_path(FIELD)), "{:?}", on.keys());
    assert!(on.contains_key(&hidden_path(FIELD_DDS)));
    assert!(on.contains_key(MODS_RECORD));
    assert!(!on.contains_key("readme.txt"));
    assert_eq!(on.get("user-customs/mine-mine-00000003.png"), before.get("user-customs/mine-mine-00000003.png"));
    assert!(!f.lock().exists(), "the launcher's lock is gone after");
    let beside: Vec<_> = std::fs::read_dir(f.repl()).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(beside, vec![f.pack()], "one folder, nothing beside it");

    // Applying again changes nothing.
    let again = apply(&f.req(&["Wild Card Field"])).unwrap();
    assert_eq!((again.placed, again.kept, again.hidden), (0, 1, 0), "{again:?}");

    let off = apply(&f.req(&[])).unwrap();
    assert_eq!((off.removed, off.unhidden), (1, 2), "{off:?}");
    assert_eq!(tree(&f.pack()), before);
    assert_eq!(tree(&f.emu.join("textures/SLUS-21770/dumps")), dumps);
}

/// A pack sync while the mod is on (the pack changed the hidden field and
/// dropped a file) and the downloader's folder rename after it: the record
/// survives, the mod file survives, the hidden file stays hidden with the
/// new bytes; turning the mod off then gives back the pack as synced.
#[test]
fn a_pack_sync_and_rename_in_between_keep_the_record() {
    let f = fx();
    apply(&f.req(&["Wild Card Field"])).unwrap();
    let mut remote = remote_pack(b"new stock field");
    remote.remove("scorebug/s-s-00000002.png");
    downloader_sync(&f.pack(), &remote, &remote_pack(b"stock field"));
    let synced = tree(&f.pack());
    assert!(synced.contains_key(MODS_RECORD), "the sync kept the record: {:?}", synced.keys());
    assert_eq!(synced.get(MOD_FIELD).map(Vec::as_slice), Some(&b"wild card field"[..]));
    assert_eq!(synced.get(&hidden_path(FIELD)).map(Vec::as_slice), Some(&b"new stock field"[..]));
    assert!(!synced.contains_key(FIELD), "the sync did not bring the hidden file back");

    // The downloader renames the folder for the new version.
    let renamed = f.repl().join("madden09deluxe-0-6-1--v2");
    std::fs::rename(f.pack(), &renamed).unwrap();
    let mut s = crate::settings::Settings::default();
    let req = session_request(&s, &f.emu, "SLUS-21770", "0.6.1").unwrap().unwrap();
    assert_eq!(req.pack, renamed);
    let off = apply_mods_unlocked(&plan_mods(&req).unwrap()).unwrap();
    assert_eq!((off.removed, off.unhidden), (1, 2), "{off:?}");
    let back = tree(&renamed);
    assert_eq!(back.get(FIELD).map(Vec::as_slice), Some(&b"new stock field"[..]));
    assert!(!back.contains_key(MODS_RECORD) && !back.contains_key(MOD_FIELD) && !back.contains_key("scorebug/s-s-00000002.png"));
}

/// A mod file the player changed is left when the mod goes off; a hidden
/// file the pack dropped meanwhile is said, not invented.
#[test]
fn a_placed_file_the_player_changed_is_left() {
    let f = fx();
    apply(&f.req(&["Wild Card Field"])).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(f.pack().join(MOD_FIELD), b"the player's edit").unwrap();
    std::fs::remove_file(f.pack().join(hidden_path(FIELD_DDS))).unwrap();
    let off = apply(&f.req(&[])).unwrap();
    assert_eq!(off.removed, 0, "{off:?}");
    assert_eq!(off.left_alone, vec![f.pack().join(MOD_FIELD)]);
    assert_eq!(std::fs::read(f.pack().join(MOD_FIELD)).unwrap(), b"the player's edit");
    assert!(off.explain().contains("no longer has"), "{}", off.explain());
    assert!(f.pack().join(FIELD).is_file());
}

/// A mod file outside user-customs (the next sync would remove or replace
/// it), a different file of the player's at a mod path, and the player's
/// own texture of the same key under user-customs: each refuses by name
/// and nothing changes.
#[test]
fn what_the_launcher_may_not_touch_refuses_before_any_change() {
    let f = fx();
    put(&f.mods, "Loose/replacements/teams/a-a-00000001.png", b"loose");
    let before = tree(&f.pack());
    let e = plan_mods(&f.req(&["Loose"])).unwrap_err().to_string();
    assert!(e.contains("user-customs") && e.contains("Loose"), "{e}");

    put(&f.pack(), MOD_FIELD, b"something else");
    let e = plan_mods(&f.req(&["Wild Card Field"])).unwrap_err().to_string();
    assert!(e.contains("never overwritten"), "{e}");
    assert_eq!(std::fs::read(f.pack().join(MOD_FIELD)).unwrap(), b"something else");
    std::fs::remove_dir_all(f.pack().join("- 1 2 user-customs")).unwrap();

    put(&f.pack(), "user-customs/my field/f1-f1-00006214.png", b"my own field");
    let e = plan_mods(&f.req(&["Wild Card Field"])).unwrap_err().to_string();
    assert!(e.contains("not the pack's"), "{e}");
    std::fs::remove_dir_all(f.pack().join("user-customs/my field")).unwrap();
    assert_eq!(tree(&f.pack()), before);

    put(&f.mods, "Other Field/replacements/- 1 2 user-customs/x/f1-f1-00006214.png", b"other");
    let e = plan_mods(&f.req(&["Wild Card Field", "Other Field"])).unwrap_err().to_string();
    assert!(e.contains("both replace"), "{e}");
}

/// A mod the player applied by hand with JSGME (the same bytes at the same
/// path) is used, never recorded, and never removed when the launcher's
/// switch for it goes off.
#[test]
fn a_mod_applied_by_hand_is_never_removed() {
    let f = fx();
    put(&f.pack(), MOD_FIELD, b"wild card field");
    let p = plan_mods(&f.req(&["Wild Card Field"])).unwrap();
    assert_eq!(p.already_there, vec![MOD_FIELD.to_string()]);
    apply_mods_unlocked(&p).unwrap();
    apply(&f.req(&[])).unwrap();
    assert_eq!(std::fs::read(f.pack().join(MOD_FIELD)).unwrap(), b"wild card field");
}

/// While the downloader holds the pack's lock (its own process alive)
/// nothing is changed, at the plan or at the apply; a lock whose process is
/// gone is taken over; the launcher writes and then removes its own.
#[test]
fn the_pack_lock_stops_the_launcher() {
    let f = fx();
    let before = tree(&f.pack());
    let held = format!(r#"{{"holder": "texture-downloader", "pid": {}}}"#, std::process::id());
    std::fs::write(f.lock(), &held).unwrap();
    let e = plan_mods(&f.req(&["Wild Card Field"])).unwrap_err().to_string();
    assert!(e.contains("texture-downloader") && e.contains("lock"), "{e}");
    std::fs::remove_file(f.lock()).unwrap();
    let p = plan_mods(&f.req(&["Wild Card Field"])).unwrap();
    std::fs::write(f.lock(), &held).unwrap();
    assert!(apply_mods_unlocked(&p).is_err(), "the lock is taken at the apply, or nothing changes");
    assert_eq!(tree(&f.pack()), before);
    assert_eq!(std::fs::read_to_string(f.lock()).unwrap(), held, "another holder's lock is never removed");

    std::fs::write(f.lock(), br#"{"holder": "texture-downloader", "pid": 4000000000}"#).unwrap();
    apply_mods_unlocked(&p).unwrap();
    assert!(!f.lock().exists());
    assert!(f.pack().join(MOD_FIELD).exists());
}

/// The pack folder is found by base name: none, one, several (refused), a
/// link (refused); another pack's folder is not this one.
#[test]
fn the_pack_folder_is_the_one_folder_of_its_base_name() {
    let f = fx();
    assert_eq!(find_pack_folder(&f.repl(), "madden09deluxe-0-6-1").unwrap(), Some(f.pack()));
    assert_eq!(find_pack_folder(&f.repl(), "madden09deluxe-0-6").unwrap(), None, "a shorter base is another pack");
    put(&f.repl(), "my-pack--v1/x.png", b"x");
    assert_eq!(find_pack_folder(&f.repl(), "madden09deluxe-0-6-1").unwrap(), Some(f.pack()));
    put(&f.repl(), "madden09deluxe-0-6-1--v2/x.png", b"x");
    assert!(find_pack_folder(&f.repl(), "madden09deluxe-0-6-1").is_err());
    std::fs::remove_dir_all(f.repl().join("madden09deluxe-0-6-1--v2")).unwrap();
    std::os::unix::fs::symlink(f.pack(), f.repl().join("madden09deluxe-0-5--v1")).unwrap();
    assert!(find_pack_folder(&f.repl(), "madden09deluxe-0-5").is_err());
    assert!(find_pack_folder(&f.repl(), "Bad_Name").is_err());

    assert_eq!(version_slug("0.6.1"), "0-6-1");
    assert_eq!(version_slug("0.4 online-fix"), "0-4-online-fix");
    let mut s = crate::settings::Settings::default();
    assert_eq!(pack_base_for(&s, "0.6.1"), "madden09deluxe-0-6-1");
    s.texture_packs.insert("0.6".into(), "madden09deluxe-0-6-1".into());
    assert_eq!(pack_base_for(&s, "0.6"), "madden09deluxe-0-6-1", "a setting names an older version's pack");
    assert!(session_request(&s, &f.emu, "SLUS-21770", "0.4").unwrap().is_none(), "no pack installed: no request");
}

/// A record that names a path outside the folder, or a hidden name that is
/// not the file's disabled name, reaches nothing; a damaged record is set
/// aside and the mod files that are exact copies are adopted, so turning the
/// mod off still removes them.
#[test]
fn a_bad_record_reaches_nothing_and_a_damaged_one_is_rebuilt() {
    let f = fx();
    apply(&f.req(&["Wild Card Field"])).unwrap();
    let rec_path = f.pack().join(MODS_RECORD);
    let good = std::fs::read_to_string(&rec_path).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["placed"]["../../outside.png"] = v["placed"][MOD_FIELD].clone();
    std::fs::write(&rec_path, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(read_record(&f.pack()).is_err());
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["hidden"][FIELD]["hidden"] = serde_json::Value::String("teams/a-a-00000001.png".into());
    std::fs::write(&rec_path, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(read_record(&f.pack()).is_err());

    std::fs::write(&rec_path, b"{ not json").unwrap();
    let on = apply(&f.req(&["Wild Card Field"])).unwrap();
    assert!(on.explain().contains("set aside"), "{}", on.explain());
    let off = apply(&f.req(&[])).unwrap();
    assert_eq!(off.removed, 1, "the adopted copy is removed: {off:?}");
    assert!(!f.pack().join(MOD_FIELD).exists());
    assert!(f.pack().join(format!("{MODS_RECORD}.damaged")).exists(), "the damaged record is kept beside");
}

/// A subfolder of the pack folder that is a link: refused, nothing written.
#[test]
fn a_linked_subfolder_refuses() {
    let f = fx();
    let elsewhere = f.emu.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, f.pack().join("- 1 2 user-customs")).unwrap();
    assert!(plan_mods(&f.req(&["Wild Card Field"])).is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// The folder an earlier launcher build composed (links to an installed
/// pack, its record) is retired; one holding a file it did not place is
/// renamed out of the pack names with the file kept.
#[test]
fn an_earlier_builds_composed_folder_is_retired() {
    let f = fx();
    let installed = f.emu.join("installed/SLUS-21770/replacements");
    put(&installed, "teams/a-a-00000001.png", b"team a");
    let old = f.repl().join("madden09deluxe--v0.0123456789ab");
    let link_in = |old: &Path| {
        std::fs::create_dir_all(old.join("teams")).unwrap();
        std::fs::hard_link(installed.join("teams/a-a-00000001.png"), old.join("teams/a-a-00000001.png")).unwrap();
    };
    let record = serde_json::json!({"schema": "mdl.ps2.composed-pack.v1", "folder_name": "madden09deluxe--v0.0123456789ab",
        "source": installed, "mods": [], "placed": {"teams/a-a-00000001.png": {"source": installed.join("teams/a-a-00000001.png")}}});
    link_in(&old);
    std::fs::write(old.join(PLACED_MARKER), serde_json::to_vec(&record).unwrap()).unwrap();
    let notes = retire_composed_folders(&f.repl());
    assert!(!old.exists() && notes.len() == 1 && notes[0].contains("removed"), "{notes:?}");
    assert!(installed.join("teams/a-a-00000001.png").exists());
    assert!(f.pack().join("teams/a-a-00000001.png").exists(), "the downloader's pack folder is not touched");

    link_in(&old);
    put(&old, "teams/dropped-00000009.png", b"the player's");
    std::fs::write(old.join(PLACED_MARKER), serde_json::to_vec(&record).unwrap()).unwrap();
    let notes = retire_composed_folders(&f.repl());
    let aside = f.repl().join("launcher-kept_madden09deluxe--v0.0123456789ab");
    assert_eq!(std::fs::read(aside.join("teams/dropped-00000009.png")).unwrap(), b"the player's", "{notes:?}");
    assert!(!aside.join("teams/a-a-00000001.png").exists());
}

/// The pack for a launch is chosen by the image's hash: 0.6 and 0.6.1 share
/// one CRC, and each still gets its own pack; a version set to use another
/// version's pack gets that one; an unknown hash or a pack not installed
/// gets none.
#[test]
fn the_launch_pack_is_chosen_by_the_images_hash() {
    let f = fx();
    put(&f.repl(), "madden09deluxe-0-6--v4/x.png", b"x");
    let k = |sha: &str, v: &str| crate::game_profile::KnownVersion {
        sha256: sha.into(),
        version: Some(v.into()),
        serial: None,
        crc: Some("3293EB6A".into()),
    };
    let known = vec![k("aaaa", "0.6"), k("bbbb", "0.6.1"), k("cccc", "0.5.1")];
    let mut s = crate::settings::Settings::default();
    let pick = |s: &crate::settings::Settings, sha: &str| launch_pack_for_image(&known, s, &f.emu, "SLUS-21770", sha).unwrap();
    assert_eq!(pick(&s, "AAAA").as_deref(), Some("madden09deluxe-0-6--v4"));
    assert_eq!(pick(&s, "bbbb").as_deref(), Some("madden09deluxe-0-6-1--v1"));
    assert_eq!(pick(&s, "cccc"), None, "0.5.1's pack is not installed");
    assert_eq!(pick(&s, "dddd"), None, "not a recorded version");
    s.texture_packs.insert("0.6".into(), "madden09deluxe-0-6-1".into());
    assert_eq!(pick(&s, "aaaa").as_deref(), Some("madden09deluxe-0-6-1--v1"));
    assert!(launch_pack_args(Some("madden09deluxe-0-6--v4")).is_empty(), "no launch option exists yet");
}
