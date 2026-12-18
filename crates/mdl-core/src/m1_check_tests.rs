//! The findings of an independent review of the Madden 09 M1 build, one test each.
//!
//! Every test here failed on the M1 build and passes after its fix. The
//! inputs are the ones the check used, all synthetic: crafted disc images, a
//! stand-in for xdelta3 that writes the patch's bytes as its output, shell
//! scripts standing in for the emulator, and a loopback HTTP server.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::game_import::{import_from_stock, version_file, versions_dir, ChainImportError, PatchSupply};
use crate::game_profile::MADDEN09;
use crate::iso9660::tests::{synthetic_iso, MADDEN09_CNF};
use crate::runtime::GameBuild;
use crate::session::{LaunchRequest, Session};
use crate::update_chain::UpdateChain;

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn script(path: &Path, body: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_path_buf()
}

/// A folder under the test's working folder, for the relative-path tests,
/// removed when the test ends however it ends.
struct UnderCwd(PathBuf);
impl UnderCwd {
    fn new(tag: &str) -> Self {
        let rel = PathBuf::from(format!("m1-check-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&rel);
        UnderCwd(rel)
    }
}
impl Drop for UnderCwd {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ps2_request(runtime: &Path, image: &Path, user_dir: Option<PathBuf>, bios: Option<PathBuf>) -> LaunchRequest {
    LaunchRequest {
        runtime_exe: runtime.to_path_buf(),
        game_path: image.to_path_buf(),
        fullscreen: false,
        build: GameBuild::Offline,
        mods_disabled: false,
        user_dir,
        profile: &MADDEN09,
        bios_dir: bios,
    }
}

/// A temporary folder holding a stand-in emulator program and a BIOS folder.
struct Seat {
    _dir: tempfile::TempDir,
    root: PathBuf,
    runtime: PathBuf,
    bios: PathBuf,
}

fn seat() -> Seat {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let runtime = script(&root.join("PenguinScreen2-test.AppImage"), "exit 0");
    let bios = root.join("bios");
    std::fs::create_dir_all(&bios).unwrap();
    Seat { _dir: dir, root, runtime, bios }
}

fn ini_of(user_dir: &Path) -> PathBuf {
    user_dir.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini")
}

// --------------------------------------------------------------- F1, F2

/// F1, F2: a relative image or data folder reached the emulator as given,
/// and the emulator, started in its own folder, looked for both there.
#[test]
fn f01_f02_relative_paths_reach_the_emulator_absolute() {
    let s = seat();
    let platform = crate::platform::imp::platform();
    let cwd = std::env::current_dir().unwrap();
    let user = UnderCwd::new("rel-user");
    let w = Session::prepare(
        &platform,
        &ps2_request(&s.runtime, Path::new("rel/x.iso"), Some(user.0.clone()), Some(s.bios.clone())),
    )
    .unwrap();
    let args: Vec<PathBuf> = w.args.iter().map(PathBuf::from).collect();
    let want: Vec<PathBuf> = vec![
        "-datapath".into(),
        cwd.join(&user.0),
        "-batch".into(),
        "-logfile".into(),
        cwd.join(&user.0).join("launcher-session.log"),
        "--".into(),
        cwd.join("rel/x.iso"),
    ];
    assert_eq!(args, want, "every path the emulator is given is absolute");
    assert!(ini_of(&cwd.join(&user.0)).is_file(), "the settings file is where -datapath points");
}

/// F1 (the program): a relative emulator path was handed to a process
/// started in the emulator's own folder, so the program was looked for
/// there and never started.
#[test]
fn f01_a_relative_emulator_path_still_starts_the_emulator() {
    let s = seat();
    let platform = crate::platform::imp::platform();
    let here = UnderCwd::new("rel-runtime");
    let record = s.root.join("record.txt");
    script(
        &here.0.join("PenguinScreen2-standin.AppImage"),
        &format!("for a in \"$@\"; do echo \"$a\"; done > '{}'", record.display()),
    );
    let launch = crate::runtime::PenguinScreen2Launch {
        data_dir: s.root.join("managed"),
        log_file: s.root.join("managed").join("launcher-session.log"),
        fullscreen: false,
        image: s.root.join("x.iso"),
        pack_args: Vec::new(),
    };
    let handle = crate::runtime::launch_penguinscreen2(&platform, &here.0.join("PenguinScreen2-standin.AppImage"), &launch)
        .expect("the emulator starts from a relative path");
    let _ = platform.processes.wait(handle);
    let got = std::fs::read_to_string(&record).unwrap();
    assert!(got.lines().last() == Some(s.root.join("x.iso").to_str().unwrap()), "{got}");
}

// --------------------------------------------------------------- F3, F18

/// A stand-in for the player's own configuration folder, holding a live
/// PenguinScreen2 and PCSX2 profile, registered as this thread's live
/// profiles for as long as it lives.
struct LiveProfiles {
    config: PathBuf,
    penguin_ini: PathBuf,
    pcsx2_ini: PathBuf,
}
const LIVE_TEXT: &str = "[UI]\nSettingsVersion = 1\nConfirmShutdown = true\nTheme = darkfusion\n[Folders]\nBios = /players/own/bios\n";
impl LiveProfiles {
    fn under(root: &Path) -> Self {
        let config = root.join("home").join(".config");
        let penguin_ini = config.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini");
        let pcsx2_ini = config.join("PCSX2").join("inis").join("PCSX2.ini");
        for f in [&penguin_ini, &pcsx2_ini] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, LIVE_TEXT).unwrap();
        }
        crate::session::set_live_profiles_for_test(Some(vec![config.join("PenguinScreen2"), config.join("PCSX2")]));
        LiveProfiles { config, penguin_ini, pcsx2_ini }
    }
    fn untouched(&self) {
        for f in [&self.penguin_ini, &self.pcsx2_ini] {
            assert_eq!(std::fs::read_to_string(f).unwrap(), LIVE_TEXT, "{} was changed", f.display());
            let dir = f.parent().unwrap();
            let names: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name()).collect();
            assert_eq!(names.len(), 1, "something was added beside {}: {names:?}", f.display());
        }
        assert!(!self.config.join("PenguinScreen2").join("PenguinScreen2").exists());
        assert!(!self.config.join("PCSX2").join("PenguinScreen2").exists());
    }
}
impl Drop for LiveProfiles {
    fn drop(&mut self) {
        crate::session::set_live_profiles_for_test(None);
    }
}

/// F3: `--user-dir` naming the player's configuration folder (or either
/// profile folder in it) rewrote the live PenguinScreen2.ini.
#[test]
fn f03_a_user_dir_into_the_players_own_profile_is_refused() {
    let s = seat();
    let live = LiveProfiles::under(&s.root);
    let platform = crate::platform::imp::platform();
    for chosen in [live.config.clone(), live.config.join("PenguinScreen2"), live.config.join("PCSX2")] {
        let r = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(chosen.clone()), Some(s.bios.clone())));
        let e = r.err().unwrap_or_else(|| panic!("--user-dir {} was accepted", chosen.display()));
        assert!(e.player_message().contains("your own PenguinScreen2 or PCSX2 settings"), "{e}");
        live.untouched();
    }
    // Reached through a link: a chosen folder that is a link to the
    // configuration folder.
    let link = s.root.join("looks-like-mine");
    std::os::unix::fs::symlink(&live.config, &link).unwrap();
    assert!(Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(link), Some(s.bios.clone()))).is_err());
    live.untouched();
    // Positive control: an ordinary folder beside it is still accepted.
    let own = s.root.join("managed");
    Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(own.clone()), Some(s.bios.clone())))
        .expect("an ordinary folder is accepted");
    assert!(ini_of(&own).is_file());
}

/// F18: the managed settings file was a link to the live profile's file and
/// the launch wrote through it.
#[test]
fn f18_a_settings_file_linked_into_the_live_profile_is_refused() {
    let s = seat();
    let live = LiveProfiles::under(&s.root);
    let platform = crate::platform::imp::platform();
    let managed = s.root.join("managed");
    std::fs::create_dir_all(ini_of(&managed).parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&live.penguin_ini, ini_of(&managed)).unwrap();
    let r = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(managed.clone()), Some(s.bios.clone())));
    assert!(r.is_err(), "a settings file linked into the live profile was written through");
    live.untouched();
    // The folder holding the settings file is the link this time.
    let managed2 = s.root.join("managed2");
    std::fs::create_dir_all(managed2.join("PenguinScreen2")).unwrap();
    std::os::unix::fs::symlink(live.penguin_ini.parent().unwrap(), managed2.join("PenguinScreen2").join("inis")).unwrap();
    assert!(Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(managed2), Some(s.bios.clone()))).is_err());
    live.untouched();
    assert!(!managed.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini.launcher-original").exists());
}

// --------------------------------------------------------------- F5, F16, F17

/// F5: a BIOS folder whose name held line breaks and `[UI]` lines was
/// written raw, giving the settings file a second `[UI]` section.
#[test]
fn f05_a_bios_folder_name_with_a_line_break_is_refused() {
    let s = seat();
    let platform = crate::platform::imp::platform();
    for name in ["b\n[UI]\nSettingsVersion = 9\nSetupWizardIncomplete = true", "tab\there", "bell\u{7}"] {
        let evil = s.root.join(name);
        std::fs::create_dir_all(&evil).unwrap();
        let user = s.root.join(format!("managed-{}", name.len()));
        let r = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(user.clone()), Some(evil)));
        assert!(r.is_err(), "a BIOS folder named {name:?} was written into the settings");
        assert!(!ini_of(&user).exists(), "nothing is written for a refused launch");
    }
}

/// F17: `--bios` naming a regular file was written as the BIOS folder.
#[test]
fn f17_a_bios_that_is_not_a_folder_is_refused() {
    let s = seat();
    let platform = crate::platform::imp::platform();
    let file = s.root.join("bios.bin");
    std::fs::write(&file, b"x").unwrap();
    let user = s.root.join("managed");
    let r = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(user.clone()), Some(file)));
    let e = r.err().expect("a BIOS file was accepted as the BIOS folder");
    assert!(e.player_message().contains("not a folder"), "{e}");
    assert!(!ini_of(&user).exists());
}

/// F16: settings already holding a relative `Bios`, with no `--bios`, were
/// accepted, although the launcher only ever writes an absolute one. The
/// launcher refuses it (it does not guess what the emulator reads it
/// against) and a chosen folder replaces it.
#[test]
fn f16_an_existing_relative_bios_is_refused_and_a_chosen_folder_replaces_it() {
    let s = seat();
    let platform = crate::platform::imp::platform();
    let user = s.root.join("managed");
    std::fs::create_dir_all(ini_of(&user).parent().unwrap()).unwrap();
    std::fs::write(ini_of(&user), "[Folders]\nBios = bios\n").unwrap();
    let r = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(user.clone()), None));
    let e = r.err().expect("a relative Bios was accepted");
    assert!(e.player_message().contains("without its full location"), "{e}");
    assert_eq!(std::fs::read_to_string(ini_of(&user)).unwrap(), "[Folders]\nBios = bios\n", "a refused launch writes nothing");
    // A folder chosen this time replaces it with the absolute folder.
    let w = Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(user.clone()), Some(s.bios.clone())))
        .expect("a chosen folder replaces the relative one");
    let doc = crate::ini::IniDocument::parse(&w.emulator_settings.unwrap().1);
    assert_eq!(doc.get("Folders", "Bios"), Some(std::fs::canonicalize(&s.bios).unwrap().to_str().unwrap()));
    // Positive control: an existing absolute folder is kept with no --bios.
    assert!(Session::prepare(&platform, &ps2_request(&s.runtime, Path::new("/g/x.iso"), Some(user), None)).is_ok());
}

// --------------------------------------------------------------- the import

/// A stock disc, one target version, its patch in a patch folder, and a
/// chain naming both. `url` is the patch's download address.
struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    stock: PathBuf,
    stock_bytes: Vec<u8>,
    patches: PathBuf,
    target: Vec<u8>,
    xdelta: PathBuf,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let stock_bytes = synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, b"stock");
    let stock = root.join("Madden NFL 09 (USA).iso");
    std::fs::write(&stock, &stock_bytes).unwrap();
    let target = synthetic_iso("SYSTEM.CNF", MADDEN09_CNF, b"deluxe 1");
    let patches = root.join("patches");
    std::fs::create_dir_all(&patches).unwrap();
    std::fs::write(patches.join("o-1.xdelta"), &target).unwrap();
    let xdelta = script(&root.join("fake-xdelta3"), r#"cat "$4" > "$5""#);
    World { root: root.clone(), data: root.join("data"), _dir: dir, stock, stock_bytes, patches, target, xdelta }
}

impl World {
    fn chain_json(&self, url: &str, extra_versions: &str) -> String {
        format!(
            r#"{{"schemaVersion":2,"latestVersion":"1","versions":[{extra_versions}
{{"version":"original","fileSize":{},"sha256":"{}"}},
{{"version":"1","fileSize":{},"sha256":"{}"}}],
"updates":[{{"fromVersion":"original","toVersion":"1","patchFileName":"o-1.xdelta","patchSize":{},"patchSha256":"{}","downloadUrl":"{url}"}}]}}"#,
            self.stock_bytes.len(),
            sha(&self.stock_bytes),
            self.target.len(),
            sha(&self.target),
            self.target.len(),
            sha(&self.target)
        )
    }
    fn chain(&self, url: &str) -> UpdateChain {
        UpdateChain::parse(self.chain_json(url, "").as_bytes()).unwrap()
    }
    fn supply(&self, dir: bool, download: bool) -> PatchSupply {
        PatchSupply { dir: dir.then(|| self.patches.clone()), download, xdelta: Some(self.xdelta.clone()) }
    }
    fn import(&self, chain: &UpdateChain, supply: &PatchSupply) -> Result<crate::game_import::ChainImport, ChainImportError> {
        import_from_stock(&MADDEN09, chain, &self.stock, None, supply, &self.data, |_| {})
    }
    fn patch_cache(&self) -> PathBuf {
        self.data.join("cache").join("patches").join("madden09")
    }
}

// --------------------------------------------------------------- F13

/// F13: a chain listing a bogus "original" before the real one told the
/// player their stock disc was "already patched (version original)".
#[test]
fn f13_a_chain_naming_a_version_twice_is_refused_for_what_it_is() {
    let w = world();
    let bogus = format!(r#"{{"version":"original","fileSize":1,"sha256":"{}"}},"#, sha(b"bogus"));
    let r = UpdateChain::parse(w.chain_json("https://example.invalid/o-1.xdelta", &bogus).as_bytes());
    let e = r.err().expect("a chain naming \"original\" twice was accepted");
    let said = e.to_string();
    assert!(said.contains("\"original\"") && said.contains("more than once"), "{said}");
    assert!(!said.contains("already patched"), "{said}");
    // Positive control: the same chain without the bogus entry imports.
    w.import(&w.chain("https://example.invalid/o-1.xdelta"), &w.supply(true, false)).expect("the plain chain imports");
}

// --------------------------------------------------------------- F15

/// F15: a corrupt patch in the patch folder was refused although a good copy
/// sat in the launcher's cache.
#[test]
fn f15_a_mismatched_patch_folder_copy_falls_back_to_the_cached_copy() {
    let w = world();
    std::fs::create_dir_all(w.patch_cache()).unwrap();
    std::fs::write(w.patch_cache().join("o-1.xdelta"), &w.target).unwrap();
    std::fs::write(w.patches.join("o-1.xdelta"), b"not the published patch").unwrap();
    let done = w.import(&w.chain("https://example.invalid/o-1.xdelta"), &w.supply(true, false)).expect("the cached copy is used");
    assert_eq!(std::fs::read(&done.path).unwrap(), w.target);
    // Negative control: with no good copy anywhere it is still a mismatch.
    std::fs::remove_file(w.patch_cache().join("o-1.xdelta")).unwrap();
    std::fs::remove_file(&done.path).unwrap();
    assert_eq!(
        w.import(&w.chain("https://example.invalid/o-1.xdelta"), &w.supply(true, false)).unwrap_err(),
        ChainImportError::PatchMismatch { file: "o-1.xdelta".into() }
    );
}

// --------------------------------------------------------------- downloads

/// A loopback HTTP server answering one request with `body` followed by
/// `extra` more bytes, all announced in its Content-Length. Returns the
/// address and a handle giving how many body bytes it managed to send (0
/// when nobody connected within three seconds).
fn serve_once(body: Vec<u8>, extra: u64) -> (String, std::thread::JoinHandle<u64>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/o-1.xdelta", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut stream = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(_) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(_) => return 0,
            }
        };
        stream.set_nonblocking(false).unwrap();
        let mut seen = Vec::new();
        let mut byte = [0u8; 1];
        while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
            seen.push(byte[0]);
        }
        let total = body.len() as u64 + extra;
        if stream
            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n").as_bytes())
            .is_err()
        {
            return 0;
        }
        let mut sent = 0u64;
        if stream.write_all(&body).is_err() {
            return sent;
        }
        sent += body.len() as u64;
        let chunk = vec![0u8; 64 * 1024];
        while sent < total {
            let n = chunk.len().min((total - sent) as usize);
            if stream.write_all(&chunk[..n]).is_err() {
                break;
            }
            sent += n as u64;
        }
        sent
    });
    (url, handle)
}

/// F4: a link planted at the download's `.part` name was followed, so the
/// player's file it pointed at was overwritten with the patch's bytes.
#[test]
fn f04_a_link_at_the_part_name_is_never_written_through() {
    let w = world();
    let (url, server) = serve_once(w.target.clone(), 0);
    std::fs::create_dir_all(w.patch_cache()).unwrap();
    let victim = w.root.join("players-memory-card.ps2");
    std::fs::write(&victim, b"PLAYER SAVE DATA").unwrap();
    std::os::unix::fs::symlink(&victim, w.patch_cache().join("o-1.xdelta.part")).unwrap();
    let r = w.import(&w.chain(&url), &w.supply(false, true));
    let _ = server.join();
    assert_eq!(std::fs::read(&victim).unwrap(), b"PLAYER SAVE DATA", "the player's file was written through the link");
    assert!(r.is_err(), "the import went on past a link at the download's name");
    assert!(std::fs::symlink_metadata(w.patch_cache().join("o-1.xdelta.part")).unwrap().file_type().is_symlink(), "the link is left as it was");
    // Positive control: a stale plain .part file is replaced and the import
    // succeeds.
    std::fs::remove_file(w.patch_cache().join("o-1.xdelta.part")).unwrap();
    std::fs::write(w.patch_cache().join("o-1.xdelta.part"), b"half a download").unwrap();
    let (url, server) = serve_once(w.target.clone(), 0);
    let done = w.import(&w.chain(&url), &w.supply(false, true)).expect("a stale .part file does not stop a download");
    assert!(server.join().unwrap() > 0);
    assert_eq!(std::fs::read(&done.path).unwrap(), w.target);
}

// --------------------------------------------------------------- F19

/// F19: a download was not capped at the chain's `patchSize`, so a wrong
/// address could fill the disk before the size check.
#[test]
fn f19_a_download_stops_at_the_chains_patch_size() {
    let w = world();
    const EXTRA: u64 = 64 * 1024 * 1024;
    let (url, server) = serve_once(w.target.clone(), EXTRA);
    let r = w.import(&w.chain(&url), &w.supply(false, true));
    let sent = server.join().unwrap();
    assert_eq!(r.unwrap_err(), ChainImportError::PatchMismatch { file: "o-1.xdelta".into() });
    // The launcher stopped reading at the patch's size; what the server got
    // out beyond that is what the loopback buffers held, far below the
    // whole answer.
    assert!(sent < w.target.len() as u64 + EXTRA / 2, "the whole {sent}-byte answer was read");
    assert!(!w.patch_cache().join("o-1.xdelta.part").exists() && !w.patch_cache().join("o-1.xdelta").exists());
    // Positive control: an answer of exactly the patch is used.
    let (url, server) = serve_once(w.target.clone(), 0);
    w.import(&w.chain(&url), &w.supply(false, true)).expect("the right-sized answer imports");
    assert_eq!(server.join().unwrap(), w.target.len() as u64);
}

// --------------------------------------------------------------- F12

/// F12: a dangling link at the version file's name was refused with "File
/// exists (os error 17)" instead of the sentence that says what to do.
#[test]
fn f12_a_dangling_link_at_the_version_name_gets_the_plain_sentence() {
    let w = world();
    let destination = version_file(&w.data, &MADDEN09, "1");
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(w.root.join("nothing-here"), &destination).unwrap();
    let e = w.import(&w.chain("https://example.invalid/o-1.xdelta"), &w.supply(true, false)).unwrap_err();
    assert_eq!(e, ChainImportError::VersionFileChanged { path: destination.clone() });
    assert!(e.to_string().contains("move it aside"), "{e}");
    assert!(std::fs::symlink_metadata(&destination).unwrap().file_type().is_symlink(), "the link is left as it was");
    assert!(!w.root.join("nothing-here").exists(), "nothing was written through the link");
    let left: Vec<_> = std::fs::read_dir(versions_dir(&w.data, &MADDEN09)).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "only the link is in the versions folder: {left:?}");
}

// --------------------------------------------------------------- F6, F7

/// F6, F7: an import killed part way left a full-size `.building-<n>.iso` in
/// the versions folder and a `cache/chain-import-<n>` folder (with a partial
/// `step-0.iso`), and later imports never removed them. Now the next import
/// sweeps exactly those, and nothing else.
#[test]
fn f06_f07_the_next_import_sweeps_its_own_leftovers_and_nothing_else() {
    let w = world();
    let versions = versions_dir(&w.data, &MADDEN09);
    let cache = w.data.join("cache");
    std::fs::create_dir_all(&versions).unwrap();
    // What a killed import leaves (F6: after the result took its temporary
    // name; F7: during the xdelta step).
    std::fs::write(versions.join(".building-1.iso"), b"a whole built image").unwrap();
    std::fs::create_dir_all(cache.join("chain-import-1")).unwrap();
    std::fs::write(cache.join("chain-import-1").join("xdelta-0.log"), b"").unwrap();
    std::fs::create_dir_all(cache.join("chain-import-2")).unwrap();
    std::fs::write(cache.join("chain-import-2").join("step-0.iso"), b"half a step").unwrap();
    // An import that is still running in this very process: kept.
    std::fs::create_dir_all(cache.join("chain-import-3")).unwrap();
    std::fs::write(cache.join("chain-import-3").join("import.pid"), std::process::id().to_string()).unwrap();
    std::fs::write(versions.join(".building-3.iso"), b"still being built").unwrap();
    // Everything else: kept.
    let victim = w.root.join("players-folder");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("save.ps2"), b"PLAYER").unwrap();
    let player_file = w.root.join("players-file.iso");
    std::fs::write(&player_file, b"PLAYER").unwrap();
    let keep = [
        versions.join(".building-notes.iso"),
        versions.join(".building-9000000000000000000.iso"),
        versions.join("building-4.iso"),
        cache.join("chain-import-keep"),
        cache.join("chain-import-5.txt"),
        cache.join("chain-import-9000000000000000000"),
    ];
    for k in &keep {
        if k.extension().is_some() {
            std::fs::write(k, b"not a leftover").unwrap();
        } else {
            std::fs::create_dir_all(k).unwrap();
        }
    }
    std::os::unix::fs::symlink(&player_file, versions.join(".building-6.iso")).unwrap();
    std::os::unix::fs::symlink(&victim, cache.join("chain-import-7")).unwrap();

    w.import(&w.chain("https://example.invalid/o-1.xdelta"), &w.supply(true, false)).expect("the import itself succeeds");

    assert!(!versions.join(".building-1.iso").exists(), "F6: the .building file was left");
    assert!(!cache.join("chain-import-1").exists(), "F6: the work folder was left");
    assert!(!cache.join("chain-import-2").exists(), "F7: the partial step was left");
    assert!(cache.join("chain-import-3").join("import.pid").exists() && versions.join(".building-3.iso").exists(), "a running import's files were removed");
    for k in &keep {
        assert!(k.exists(), "{} was removed", k.display());
    }
    assert!(std::fs::symlink_metadata(versions.join(".building-6.iso")).unwrap().file_type().is_symlink());
    assert!(std::fs::symlink_metadata(cache.join("chain-import-7")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&player_file).unwrap(), b"PLAYER");
    assert_eq!(std::fs::read(victim.join("save.ps2")).unwrap(), b"PLAYER");
    assert!(version_file(&w.data, &MADDEN09, "1").is_file());
}
