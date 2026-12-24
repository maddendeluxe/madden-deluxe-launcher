//! Walk the texture pack's folder change and its move on real folders, through
//! the same functions Settings and Play call.
//!
//! The tests prove the rules with small folders on one drive, and stand in for
//! a second drive. This makes real folders where it is told to and moves a
//! pack between them, so it can be run on any system, and across two real
//! drives:
//!
//!     cargo run -p mdl-core --example folder_move_walk -- <scratch folder> [<folder on another drive>] [--mb N] [--keep]
//!
//! It works inside a new `folder-move-walk-<number>` folder it makes in each
//! folder given, and removes those again unless `--keep` is given. The
//! "player's PenguinScreen2 folder" here is one it makes and chooses. Choosing
//! it is a real folder change, so the launcher's code would move a pack it
//! finds in the usual PenguinScreen2 folder (on Windows
//! `Documents\PenguinScreen2`) into the walk's folder: the walk therefore
//! refuses to start while the usual folder holds anything for the game, and
//! keeps its folders if a move names a folder outside them. `--mb` is the size
//! of the pack's one big file (default 64).
//!
//! What it walks:
//! 1. A textures folder that holds only a pack in the layout PCSX2 uses:
//!    choosing another folder takes effect at once and moves nothing.
//! 2. A textures folder shared with PCSX2 (its pack, a named pack and a file
//!    of the player's own, and beside them the launcher's pack): choosing
//!    another folder moves the launcher's pack at the next Play, and nothing
//!    else. With a second folder given, that move is across the two drives.
//! 3. The pack then moves into a folder that holds a PCSX2-layout pack: it
//!    goes in beside it, and that pack is untouched.
//!
//! Each check prints PASS or FAIL; the exit status is 0 only when all passed.

use mdl_core::mods::penguinscreen2 as pack;
use mdl_core::player_ps2 as own;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SERIAL: &str = "SLUS-21770";
const PACK: &str = "madden09deluxe-0-7--v20261214-d30a1d5-main";
const BASE: &str = "madden09deluxe-0-7";

struct Walk {
    failed: u32,
    /// A move named a folder outside the walk's own folders.
    outside: bool,
}

impl Walk {
    fn check(&mut self, ok: bool, what: &str) {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed += 1;
        }
    }
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    std::fs::write(path, bytes).expect("a file");
}

/// Every file under a folder: its path relative to it (with `/`), its size
/// and the sha256 of its bytes.
fn listing(dir: &Path) -> BTreeMap<String, (u64, String)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let bytes = std::fs::read(&p).expect("a readable file");
                let rel = p.strip_prefix(dir).expect("inside").to_string_lossy().replace('\\', "/");
                out.insert(rel, (bytes.len() as u64, format!("{:x}", Sha256::digest(&bytes))));
            }
        }
    }
    out
}

/// A pack in the layout the texture downloader installs for PCSX2.
fn pcsx2_layout_pack(serial_dir: &Path) {
    put(&serial_dir.join("09JSGME.exe"), b"exe");
    put(&serial_dir.join("replacements").join("loose.png"), b"pcsx2 pack");
    put(&serial_dir.join("replacements").join("- uniforms").join("u.png"), b"pcsx2 uniforms");
    put(&serial_dir.join("MODS").join("OldMod").join("replacements").join("user-customs").join("o.png"), b"pcsx2 mod");
}

/// The launcher's pack as the downloader installs it for PenguinScreen2: the
/// pack folder with one big file, the side folder with a mod and the install
/// record, and a folder a version prune set aside.
fn launchers_pack(serial_dir: &Path, megabytes: usize) {
    let pack_dir = serial_dir.join("replacements").join(PACK);
    put(&pack_dir.join("a.png"), b"pack");
    let block: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
    let mut big = Vec::with_capacity(megabytes * block.len());
    for n in 0..megabytes {
        big.extend_from_slice(&block);
        let at = big.len() - 1;
        big[at] = n as u8;
    }
    put(&pack_dir.join("teams").join("big.bin"), &big);
    put(&serial_dir.join(BASE).join("MODS").join("Field").join("replacements").join("user-customs").join("field.png"), b"mod");
    put(&serial_dir.join(BASE).join(".pack-install.json"), b"{}");
    put(&serial_dir.join("launcher-kept_madden09deluxe-0-6--v1").join("pack folder").join("k.png"), b"kept");
}

/// A PenguinScreen2 data folder of the player's, chosen for this launcher
/// folder, so nothing here reads a real one.
fn players_folder(w: &mut Walk, root: &Path, emu: &Path) -> PathBuf {
    let folder = root.join("player").join("PenguinScreen2");
    put(&folder.join("inis").join("PenguinScreen2.ini"), b"[UI]\nSettingsVersion = 1\n");
    std::fs::create_dir_all(emu).expect("the launcher's folder");
    match own::choose(emu, Some(&folder), SERIAL) {
        Ok(said) => println!("     chose the player's PenguinScreen2 folder: {said}"),
        Err(e) => w.check(false, &format!("choosing the player's PenguinScreen2 folder: {e}")),
    }
    own::own_data_root(emu).expect("the folder just chosen")
}

fn new_folder(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).expect("a folder");
    dir.to_path_buf()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let keep = args.iter().any(|a| a == "--keep");
    let megabytes: usize = args.iter().position(|a| a == "--mb").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(64);
    let folders: Vec<&String> = {
        let mut skip_next = false;
        args.iter()
            .filter(|a| {
                if skip_next {
                    skip_next = false;
                    return false;
                }
                if *a == "--mb" {
                    skip_next = true;
                    return false;
                }
                !a.starts_with("--")
            })
            .collect()
    };
    let Some(scratch) = folders.first() else {
        eprintln!("usage: folder_move_walk <scratch folder> [<folder on another drive>] [--mb N] [--keep]");
        std::process::exit(2);
    };
    // The usual PenguinScreen2 folder is the "previous" folder of every
    // folder change below: a pack there would be moved into the walk.
    if let Some(usual) = own::usual_data_root() {
        let game = own::textures_root_of(&usual).join(SERIAL);
        if game.exists() {
            eprintln!(
                "REFUSED: {} exists. A folder change here would move a texture pack from it into this walk's folders. Run the walk as a user whose usual PenguinScreen2 folder holds nothing for {SERIAL}.",
                game.display()
            );
            std::process::exit(2);
        }
    }
    let name = format!("folder-move-walk-{}", std::process::id());
    let root = Path::new(scratch.as_str()).join(&name);
    let far = folders.get(1).map(|f| Path::new(f.as_str()).join(&name));
    for r in std::iter::once(&root).chain(far.iter()) {
        if r.exists() {
            eprintln!("REFUSED: {} is already there.", r.display());
            std::process::exit(2);
        }
        std::fs::create_dir_all(r).expect("the walk's folder");
    }
    println!("Walk folder {}", root.display());
    match &far {
        Some(f) => println!("Second drive {}", f.display()),
        None => println!("Second drive (none given: every move stays on one drive)"),
    }
    let mut w = Walk { failed: 0, outside: false };
    let roots: Vec<String> = std::iter::once(&root).chain(far.iter()).map(|r| r.display().to_string()).collect();
    let note = |w: &mut Walk, said: &Option<String>| {
        if let Some(s) = said {
            // Every path a move sentence names follows "before " or "chose, ".
            for marker in ["before ", "chose, "] {
                if let Some(at) = s.find(marker) {
                    let path = &s[at + marker.len()..];
                    if !roots.iter().any(|r| path.starts_with(r.as_str())) {
                        w.outside = true;
                    }
                }
            }
        }
    };

    // 1. Only a PCSX2-layout pack: nothing to move.
    println!("\n1. A textures folder that holds only a PCSX2-layout pack");
    let emu1 = root.join("one").join("launcher").join("PenguinScreen2");
    let theirs1 = players_folder(&mut w, &root.join("one"), &emu1).join("textures");
    pcsx2_layout_pack(&theirs1.join(SERIAL));
    let before = listing(&theirs1.join(SERIAL));
    w.check(own::same_folder(&pack::textures_root_in_use(&emu1, SERIAL), &theirs1), "the folder in use is the player's PenguinScreen2 textures folder");
    let dest1 = new_folder(&far.clone().unwrap_or_else(|| root.clone()).join("one-chosen"));
    match own::choose_textures(&emu1, Some(&dest1), SERIAL) {
        Ok(said) => {
            println!("     {said}");
            w.check(!said.contains("next time"), "the choice does not say a pack waits to move");
        }
        Err(e) => w.check(false, &format!("choosing {}: {e}", dest1.display())),
    }
    w.check(own::same_folder(&pack::textures_root_in_use(&emu1, SERIAL), &dest1), "the folder chosen is in use at once");
    w.check(own::pack_waiting(&emu1, SERIAL).is_none(), "no pack waits to move");
    let moved = pack::move_to_own_folder(&emu1, SERIAL);
    note(&mut w, &moved);
    w.check(moved.is_none(), &format!("Play moves nothing ({moved:?})"));
    w.check(listing(&theirs1.join(SERIAL)) == before, "PCSX2's pack is where it was, every file and byte");
    w.check(!dest1.join(SERIAL).exists(), "nothing was put in the folder chosen");

    // 2. Shared with PCSX2: only the launcher's pack moves.
    println!("\n2. A textures folder shared with PCSX2, {megabytes} MB in the launcher's pack");
    let emu2 = root.join("two").join("launcher").join("PenguinScreen2");
    let theirs2 = players_folder(&mut w, &root.join("two"), &emu2).join("textures");
    let shared = theirs2.join(SERIAL);
    pcsx2_layout_pack(&shared);
    put(&shared.join("replacements").join("their-pack--v1").join("t.png"), b"theirs");
    put(&shared.join("my notes.txt"), b"mine");
    let others = listing(&shared);
    launchers_pack(&shared, megabytes);
    let ours: BTreeMap<String, (u64, String)> = listing(&shared).into_iter().filter(|(k, _)| !others.contains_key(k)).collect();
    println!("     {} files of the launcher's, {} of PCSX2's and the player's", ours.len(), others.len());
    let dest2 = new_folder(&far.clone().unwrap_or_else(|| root.clone()).join("two-chosen"));
    match own::choose_textures(&emu2, Some(&dest2), SERIAL) {
        Ok(said) => {
            println!("     {said}");
            w.check(said.contains("next time you press Play"), "the choice says the pack moves at the next Play");
        }
        Err(e) => w.check(false, &format!("choosing {}: {e}", dest2.display())),
    }
    w.check(own::same_folder(&pack::textures_root_in_use(&emu2, SERIAL), &theirs2), "until then the pack is used where it is");
    let started = std::time::Instant::now();
    let moved = pack::move_to_own_folder(&emu2, SERIAL);
    note(&mut w, &moved);
    println!("     the move took {:.1} s and said: {moved:?}", started.elapsed().as_secs_f64());
    let said = moved.unwrap_or_default();
    w.check(said.contains("moved") && !said.contains("stays"), "the move happened");
    if far.is_some() {
        w.check(said.contains("copied to the other drive"), "it was a copy across two drives");
    }
    w.check(listing(&shared) == others, "PCSX2's pack and the player's own pack and file are where they were, every file and byte");
    w.check(listing(&dest2.join(SERIAL)) == ours, "the launcher's pack arrived whole, every file and byte, and nothing else with it");
    w.check(own::same_folder(&pack::textures_root_in_use(&emu2, SERIAL), &dest2), "the folder chosen is in use after the move");
    w.check(pack::move_to_own_folder(&emu2, SERIAL).is_none(), "the next Play has nothing more to move");
    let leftovers: Vec<String> = std::fs::read_dir(dest2.join(SERIAL).join("replacements"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('.')).collect())
        .unwrap_or_default();
    w.check(leftovers.is_empty(), &format!("no copy folder is left behind ({leftovers:?})"));

    // 3. Into a folder that holds a PCSX2-layout pack: beside it.
    println!("\n3. The pack moves on into a folder that holds a PCSX2-layout pack");
    let dest3 = new_folder(&root.join("three-chosen"));
    pcsx2_layout_pack(&dest3.join(SERIAL));
    let loose = listing(&dest3.join(SERIAL));
    match own::choose_textures(&emu2, Some(&dest3), SERIAL) {
        Ok(said) => println!("     {said}"),
        Err(e) => w.check(false, &format!("choosing {}: {e}", dest3.display())),
    }
    let moved = pack::move_to_own_folder(&emu2, SERIAL);
    note(&mut w, &moved);
    println!("     the move said: {moved:?}");
    let said = moved.unwrap_or_default();
    w.check(said.contains("moved") && !said.contains("stays"), "the pack went in beside the PCSX2-layout pack");
    let now = listing(&dest3.join(SERIAL));
    w.check(loose.iter().all(|(k, v)| now.get(k) == Some(v)), "the PCSX2-layout pack there is untouched, every file and byte");
    w.check(ours.iter().all(|(k, v)| now.get(k) == Some(v)), "the launcher's pack arrived whole");
    w.check(now.len() == loose.len() + ours.len(), "and nothing else is there");
    w.check(!dest2.join(SERIAL).join("replacements").join(PACK).exists(), "the folder it left no longer holds the pack");

    if w.outside {
        println!("\nKEPT, NOT REMOVED: a move named a folder outside the walk's own folders, so they may hold files that came from elsewhere: {}", roots.join(", "));
        w.failed += 1;
    } else if keep {
        println!("\nKept: {}", root.display());
    } else {
        for r in std::iter::once(&root).chain(far.iter()) {
            if let Err(e) = std::fs::remove_dir_all(r) {
                println!("NOTE {} could not be removed: {e}", r.display());
            }
        }
    }
    println!("\n{}", if w.failed == 0 { "ALL PASSED".to_string() } else { format!("{} FAILED", w.failed) });
    std::process::exit(if w.failed == 0 { 0 } else { 1 });
}
