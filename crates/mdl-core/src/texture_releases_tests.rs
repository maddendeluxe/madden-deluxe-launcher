//! Tests for [`super`]: carrying a pack to another version's name, the minimum
//! check and the update check, against real folders and a stand-in GitHub.

use super::*;
use crate::net::HttpResponse;
use std::collections::HashMap;
use std::sync::Mutex;

/// GitHub as a table of URL -> (status, body); counts the requests.
struct FakeGitHub {
    answers: HashMap<String, (u16, String)>,
    asked: Mutex<Vec<String>>,
}

impl FakeGitHub {
    fn new(answers: &[(&str, u16, &str)]) -> Self {
        FakeGitHub {
            answers: answers.iter().map(|(u, s, b)| (u.to_string(), (*s, b.to_string()))).collect(),
            asked: Mutex::new(Vec::new()),
        }
    }
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl Http for FakeGitHub {
    fn get_text(&self, url: &str) -> Result<HttpResponse> {
        self.asked.lock().unwrap().push(url.to_string());
        let (status, body) = self.answers.get(url).cloned().unwrap_or((404, "{}".into()));
        Ok(HttpResponse { status, body })
    }
    fn get_to_file(&self, url: &str, _to: &Path) -> Result<u64> {
        Err(refused(format!("no downloads here: {url}")))
    }
    fn post_json(&self, url: &str, _body: &[u8], _bearer: Option<&str>) -> Result<HttpResponse> {
        Err(refused(format!("no posts here: {url}")))
    }
}

const OLD: &str = "0a171c87a3c926986e335d232d46bd11938a7077";
const NEW: &str = "d30a1d5d7f8e80aebb531234cce516bfcbf58c2b";

fn compare_url(base: &str, head: &str) -> String {
    format!("https://api.github.com/repos/maddendeluxe/madden09deluxe/compare/{base}...{head}")
}
const MAIN_URL: &str = "https://api.github.com/repos/maddendeluxe/madden09deluxe/commits/main";

fn compare_body(status: &str, files: &[&str]) -> String {
    let files: Vec<String> = files.iter().map(|f| format!("{{\"filename\":\"{f}\"}}")).collect();
    format!("{{\"status\":\"{status}\",\"ahead_by\":3,\"behind_by\":0,\"files\":[{}]}}", files.join(","))
}

/// An installed pack: its folder with one texture, and its side folder with the
/// downloader's install record.
fn install(serial: &Path, base: &str, release: &str) {
    let folder = serial.join("replacements").join(format!("{base}--v{release}"));
    std::fs::create_dir_all(folder.join("teams")).unwrap();
    std::fs::write(folder.join("teams/a.png"), base).unwrap();
    std::fs::create_dir_all(serial.join(base).join("MODS/m")).unwrap();
    std::fs::write(serial.join(base).join("MODS/m/x.png"), "mod").unwrap();
    std::fs::write(
        serial.join(base).join(crate::kept_versions::PACK_INSTALL_RECORD),
        format!("{{\"base\":\"{base}\",\"gitRef\":\"main\",\"commit\":\"{NEW}\",\"version\":\"{release}\",\"folder\":\"{base}--v{release}\"}}"),
    )
    .unwrap();
}

#[test]
fn the_one_other_pack_is_carried_to_the_new_versions_name() {
    let dir = tempfile::tempdir().unwrap();
    let serial = dir.path().join("SLUS-21770");
    install(&serial, "madden09deluxe-0-7", "20261214-d30a1d5-main");
    // A player's own pack beside it is not a Deluxe pack and never counts.
    std::fs::create_dir_all(serial.join("replacements/my-pack--v1")).unwrap();
    assert_eq!(installed_packs(&serial), vec!["madden09deluxe-0-7".to_string()]);
    assert_eq!(carry_source(&serial, "madden09deluxe-0-8").as_deref(), Some("madden09deluxe-0-7"));
    assert_eq!(carry_source(&serial, "madden09deluxe-0-7"), None, "a version that has its pack needs no carry");

    let moved = carry_pack(&serial, "madden09deluxe-0-7", "madden09deluxe-0-8").unwrap();
    assert_eq!(moved, serial.join("replacements/madden09deluxe-0-8--v20261214-d30a1d5-main"));
    assert_eq!(std::fs::read_to_string(moved.join("teams/a.png")).unwrap(), "madden09deluxe-0-7");
    assert!(serial.join("madden09deluxe-0-8/MODS/m/x.png").is_file(), "the side folder moves with the pack");
    let (commit, release) = crate::kept_versions::installed_release(&serial.join("madden09deluxe-0-8")).unwrap();
    assert_eq!((commit.as_str(), release.as_str()), (NEW, "main"), "the install record moves with it, for Sync to start from");
    assert!(!serial.join("replacements/madden09deluxe-0-7--v20261214-d30a1d5-main").exists());
    assert!(!serial.join("madden09deluxe-0-7").exists());
    assert!(serial.join("replacements/my-pack--v1").is_dir());
    // Carrying back (D5) is the same move the other way.
    assert_eq!(carry_source(&serial, "madden09deluxe-0-7").as_deref(), Some("madden09deluxe-0-8"));
}

#[test]
fn a_carry_is_refused_with_nothing_changed() {
    let dir = tempfile::tempdir().unwrap();
    let serial = dir.path().join("SLUS-21770");
    install(&serial, "madden09deluxe-0-6-1", "0.6.1-beta");
    install(&serial, "madden09deluxe-0-7", "20261214-d30a1d5-main");
    // Two packs: which one to move is the player's to say.
    assert_eq!(carry_source(&serial, "madden09deluxe-0-8"), None);
    // The target already has a pack.
    assert!(carry_pack(&serial, "madden09deluxe-0-6-1", "madden09deluxe-0-7").is_err());
    // Not Deluxe names, or the same name.
    assert!(carry_pack(&serial, "my-pack", "madden09deluxe-0-8").is_err());
    assert!(carry_pack(&serial, "madden09deluxe-0-7", "madden09deluxe-0-7").is_err());
    // No pack to carry.
    assert!(carry_pack(&serial, "madden09deluxe-0-5", "madden09deluxe-0-8").is_err());
    // A side folder already there for the target, with no pack folder.
    std::fs::create_dir_all(serial.join("madden09deluxe-0-9")).unwrap();
    assert_eq!(carry_source(&serial, "madden09deluxe-0-9"), None);
    assert!(carry_pack(&serial, "madden09deluxe-0-7", "madden09deluxe-0-9").is_err());
    // Held by a running program (this test's own process): refused. Seed
    // `carry-ignore-lock` must turn this RED.
    std::fs::write(
        serial.join("replacements/.madden09deluxe-0-7.lock"),
        format!("{{\"holder\":\"PS2 Textures Downloader\",\"pid\":{}}}", std::process::id()),
    )
    .unwrap();
    let held = carry_pack(&serial, "madden09deluxe-0-7", "madden09deluxe-0-8");
    assert!(held.is_err(), "a carry while the downloader holds the pack's lock must be refused");
    assert!(held.unwrap_err().to_string().contains("PS2 Textures Downloader"));
    // Nothing moved by any refusal.
    for kept in ["replacements/madden09deluxe-0-7--v20261214-d30a1d5-main", "madden09deluxe-0-7", "replacements/madden09deluxe-0-6-1--v0.6.1-beta", "madden09deluxe-0-6-1"] {
        assert!(serial.join(kept).is_dir(), "{kept} was moved");
    }
    assert!(!serial.join("replacements/madden09deluxe-0-8--v20261214-d30a1d5-main").exists());
}

#[test]
fn a_pack_without_the_downloaders_record_is_not_carried() {
    let dir = tempfile::tempdir().unwrap();
    let serial = dir.path().join("SLUS-21770");
    std::fs::create_dir_all(serial.join("replacements/madden09deluxe-0-7--v1/teams")).unwrap();
    assert_eq!(installed_packs(&serial), Vec::<String>::new());
    assert_eq!(carry_source(&serial, "madden09deluxe-0-8"), None);
    assert!(carry_pack(&serial, "madden09deluxe-0-7", "madden09deluxe-0-8").is_err());
    assert!(serial.join("replacements/madden09deluxe-0-7--v1").is_dir());
}

#[test]
fn the_minimum_is_met_by_the_same_or_a_newer_commit() {
    let gh = FakeGitHub::new(&[
        (&compare_url("0a171c8", NEW), 200, &compare_body("ahead", &["textures/SLUS-21770/replacements/a.png"])),
        (&compare_url("d30a1d5", OLD), 200, &compare_body("behind", &[])),
    ]);
    assert_eq!(standing(&gh, "0a171c8", NEW).unwrap(), Standing::NewEnough);
    assert_eq!(standing(&gh, "d30a1d5", OLD).unwrap(), Standing::Below, "an older commit is below the minimum");
    assert_eq!(gh.asked(), 2);
    // The same commit, short or long: no request.
    assert_eq!(standing(&gh, "d30a1d5", NEW).unwrap(), Standing::NewEnough);
    assert_eq!(gh.asked(), 2);
    // A refusal is an error, never taken as new enough or below.
    let limited = FakeGitHub::new(&[(&compare_url("d30a1d5", OLD), 403, "{\"message\":\"API rate limit exceeded for 1.2.3.4\"}")]);
    let e = standing(&limited, "d30a1d5", OLD).unwrap_err().to_string();
    assert!(e.contains("60 requests an hour"), "{e}");
    // Anything but a commit id is never sent to GitHub.
    assert!(standing(&gh, "../../x", NEW).is_err());
}

#[test]
fn an_update_counts_only_changes_to_the_packs_files() {
    let main = format!("{{\"sha\":\"{NEW}\"}}");
    // main moved on and changed a texture: an update.
    let gh = FakeGitHub::new(&[
        (MAIN_URL, 200, &main),
        (&compare_url(OLD, NEW), 200, &compare_body("ahead", &["README.md", "textures/SLUS-21770/replacements/browns/f.png"])),
    ]);
    let found = check_update(&gh, OLD, "main").unwrap();
    assert_eq!(found, UpdateCheck::Available { newest: NEW.into(), files: 1, listed_in_full: true });
    assert!(update_sentence(&found).unwrap().contains("(1 texture file changed)"));
    assert_eq!(gh.asked(), 2);
    // main moved on with only a README edit: no update. Seed `tex-any-file`
    // (every file counts) must turn this RED.
    let readme = FakeGitHub::new(&[(MAIN_URL, 200, &main), (&compare_url(OLD, NEW), 200, &compare_body("ahead", &["README.md"]))]);
    assert_eq!(check_update(&readme, OLD, "main").unwrap(), UpdateCheck::NoTextureChange { newest: NEW.into() });
    // Already the newest: one request.
    let same = FakeGitHub::new(&[(MAIN_URL, 200, &main)]);
    assert_eq!(check_update(&same, NEW, "main").unwrap(), UpdateCheck::UpToDate);
    assert_eq!(same.asked(), 1);
    // A list GitHub cut short counts as an update even when no listed file is the pack's.
    let many: Vec<String> = (0..300).map(|i| format!("docs/{i}.md")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let long = FakeGitHub::new(&[(MAIN_URL, 200, &main), (&compare_url(OLD, NEW), 200, &compare_body("ahead", &many))]);
    let cut = check_update(&long, OLD, "main").unwrap();
    assert!(matches!(cut, UpdateCheck::Available { listed_in_full: false, .. }));
    // A cut list can say "299 texture files changed" for about 1,400. No count then.
    let said = update_sentence(&cut).unwrap();
    assert!(said.contains("(many texture files changed)") && !said.chars().any(|c| c.is_ascii_digit()), "{said}");
    assert_eq!(update_sentence(&UpdateCheck::UpToDate), None);
    // Only the players' branch, and only commit ids.
    assert!(check_update(&gh, OLD, "dev").is_err());
    assert!(check_update(&gh, "main", "main").is_err());
    // A refused request is an error.
    let down = FakeGitHub::new(&[(MAIN_URL, 500, "")]);
    assert!(check_update(&down, OLD, "main").is_err());
}

#[test]
fn the_update_chain_reads_a_minimum_and_refuses_a_malformed_one() {
    let v = |m: Option<&str>| crate::update_chain::ChainVersion {
        version: "0.8".into(),
        display_name: String::new(),
        file_size: 1,
        sha256: "aa".into(),
        crc: None,
        min_textures: m.map(str::to_string),
    };
    assert_eq!(v(None).min_textures_commit(), Ok(None));
    assert_eq!(v(Some(" D30A1D5 ")).min_textures_commit(), Ok(Some("d30a1d5".to_string())));
    assert!(v(Some("v0.7-beta")).min_textures_commit().is_err(), "a tag is not a minimum: tags are cut before their textures");
    assert!(v(Some("abc")).min_textures_commit().is_err());
    // An older launcher's chain parse ignores the field; this one reads it.
    let chain: crate::update_chain::ChainVersion =
        serde_json::from_str("{\"version\":\"0.8\",\"fileSize\":1,\"sha256\":\"aa\",\"minTextures\":\"d30a1d5\"}").unwrap();
    assert_eq!(chain.min_textures.as_deref(), Some("d30a1d5"));
}
