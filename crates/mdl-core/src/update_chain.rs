//! A game team's machine-readable update chain (`schemaVersion` 2).
//!
//! The Madden Deluxe team publishes one JSON file per game: every version of
//! the disc image with its size and SHA-256, and every xdelta between two
//! versions with the patch's own size, SHA-256 and download address. The
//! launcher reads that file; it never writes a hash into its own code.
//!
//! The chain is a graph, not a list: the team publishes a direct patch from
//! the stock disc to the newest version beside the step patches. [`UpdateChain::route`]
//! takes the fewest steps, and among routes with as many steps the fewest
//! patch bytes.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

/// The schema this module reads.
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChain {
    pub schema_version: u32,
    #[serde(default)]
    pub product_name: String,
    pub latest_version: String,
    #[serde(default)]
    pub output_file_name: Option<String>,
    pub versions: Vec<ChainVersion>,
    #[serde(default)]
    pub updates: Vec<ChainUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainVersion {
    pub version: String,
    #[serde(default)]
    pub display_name: String,
    pub file_size: u64,
    pub sha256: String,
    /// The CRC PenguinScreen2 computes for this version's boot executable,
    /// when the chain lists it (`"3293EB6A"` or `"0x3293EB6A"`). A version's
    /// vr-mods conversion is chosen by it.
    #[serde(default)]
    pub crc: Option<String>,
    /// The oldest texture release this version works with, as a commit on the
    /// texture repository's `main` (`"d30a1d5"`), when the team sets one. Any
    /// newer commit counts as compatible (texture-release design D2). Once the
    /// version is not the newest, it is also the release its textures are
    /// synced to ([`UpdateChain::min_textures_for`]).
    #[serde(default)]
    pub min_textures: Option<String>,
}

impl ChainVersion {
    /// [`ChainVersion::crc`] as a number. `Err` holds the text when the chain
    /// lists something that is not eight hex digits, which is never taken as
    /// "no CRC".
    pub fn crc_value(&self) -> Result<Option<u32>, String> {
        let Some(text) = &self.crc else { return Ok(None) };
        let t = text.trim();
        let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
        if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(text.clone());
        }
        if crate::mods::penguinscreen2::seeded("chain-crc-none") {
            return Ok(None);
        }
        u32::from_str_radix(hex, 16).map(Some).map_err(|_| text.clone())
    }

    /// [`ChainVersion::min_textures`], checked: 7 to 40 hex digits, lowercased.
    /// `Err` holds the text when the chain lists something else, which is never
    /// taken as "no minimum".
    pub fn min_textures_commit(&self) -> Result<Option<String>, String> {
        let Some(text) = &self.min_textures else { return Ok(None) };
        let t = text.trim();
        if (7..=40).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Some(t.to_ascii_lowercase()))
        } else {
            Err(text.clone())
        }
    }
}



impl UpdateChain {
    /// The `minTextures` commit the chain gives `version`, when it gives one the
    /// launcher can read. For a version that is not the newest it is also that
    /// version's texture release: the commit its textures went in at, which a
    /// tag cannot be trusted to mark (the team cut v0.1, v0.5 and v0.7 before
    /// their textures were pushed).
    pub fn min_textures_for(&self, version: &str) -> Option<String> {
        self.versions.iter().find(|c| c.version.trim() == version.trim())?.min_textures_commit().ok().flatten()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainUpdate {
    pub from_version: String,
    pub to_version: String,
    pub patch_file_name: String,
    pub patch_size: u64,
    pub patch_sha256: String,
    pub download_url: String,
}

/// Why a chain could not be read or walked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainError {
    /// Not JSON, or not this shape.
    Unreadable(String),
    /// A schema this build does not read.
    UnsupportedSchema(u32),
    /// The image's SHA-256 is not any version in the chain.
    UnknownImage { sha256: String },
    /// The chain names no version by this name.
    UnknownVersion(String),
    /// No sequence of patches leads from one version to the other.
    NoRoute { from: String, to: String },
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChainError::Unreadable(why) => write!(f, "The update list could not be read ({why})."),
            ChainError::UnsupportedSchema(n) => write!(
                f,
                "The update list uses version {n} of its format, and this launcher reads version {SCHEMA_VERSION}. Update the launcher."
            ),
            ChainError::UnknownImage { sha256 } => write!(
                f,
                "This image is not a version the update list knows (SHA-256 {sha256}). Choose an unmodified copy of the game."
            ),
            ChainError::UnknownVersion(v) => write!(f, "The update list has no version called {v:?}."),
            ChainError::NoRoute { from, to } => {
                write!(f, "The update list has no patches leading from version {from} to version {to}.")
            }
        }
    }
}

impl std::error::Error for ChainError {}

impl UpdateChain {
    /// Read a chain, refusing a schema this build does not know.
    pub fn parse(bytes: &[u8]) -> Result<Self, ChainError> {
        // The schema first, on its own, so a future shape is refused for what
        // it is rather than for whichever field it renamed.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Head {
            schema_version: u32,
        }
        let head: Head = serde_json::from_slice(bytes).map_err(|e| ChainError::Unreadable(e.to_string()))?;
        if head.schema_version != SCHEMA_VERSION {
            return Err(ChainError::UnsupportedSchema(head.schema_version));
        }
        let chain: UpdateChain = serde_json::from_slice(bytes).map_err(|e| ChainError::Unreadable(e.to_string()))?;
        let mut names = BTreeSet::new();
        for v in &chain.versions {
            if !is_sha256(&v.sha256) {
                return Err(ChainError::Unreadable(format!("version {:?} has no valid SHA-256", v.version)));
            }
            // A name listed twice would be read as whichever entry comes
            // first, so a stock disc could be told it is already patched.
            if !names.insert(v.version.as_str()) {
                return Err(ChainError::Unreadable(format!("version {:?} is listed more than once", v.version)));
            }
        }
        for u in &chain.updates {
            if !is_sha256(&u.patch_sha256) {
                return Err(ChainError::Unreadable(format!("patch {:?} has no valid SHA-256", u.patch_file_name)));
            }
        }
        if chain.version(&chain.latest_version).is_none() {
            return Err(ChainError::UnknownVersion(chain.latest_version.clone()));
        }
        Ok(chain)
    }

    /// The version with this name.
    pub fn version(&self, name: &str) -> Option<&ChainVersion> {
        self.versions.iter().find(|v| v.version == name)
    }

    /// The version whose image hashes to this. Case does not matter: the
    /// published chain mixes upper- and lower-case hex.
    pub fn version_by_sha256(&self, sha256: &str) -> Option<&ChainVersion> {
        self.versions.iter().find(|v| v.sha256.eq_ignore_ascii_case(sha256))
    }

    /// Whether some version has exactly this size, which is the cheap check
    /// before hashing a whole disc image.
    pub fn has_size(&self, bytes: u64) -> bool {
        self.versions.iter().any(|v| v.file_size == bytes)
    }

    /// The patches that lead from `from` to `to`, in order. Empty when the
    /// two are the same version.
    pub fn route(&self, from: &str, to: &str) -> Result<Vec<&ChainUpdate>, ChainError> {
        if self.version(from).is_none() {
            return Err(ChainError::UnknownVersion(from.to_string()));
        }
        if self.version(to).is_none() {
            return Err(ChainError::UnknownVersion(to.to_string()));
        }
        // Dijkstra over (steps, patch bytes). The graph is a dozen edges.
        let mut best: BTreeMap<&str, ((usize, u64), Option<usize>)> = BTreeMap::new();
        let mut done: BTreeSet<&str> = BTreeSet::new();
        best.insert(from, ((0, 0), None));
        loop {
            let next = best
                .iter()
                .filter(|(v, _)| !done.contains(*v))
                .min_by_key(|(_, (cost, _))| *cost)
                .map(|(v, (cost, _))| (*v, *cost));
            let Some((at, cost)) = next else { break };
            if at == to {
                break;
            }
            done.insert(at);
            for (i, u) in self.updates.iter().enumerate() {
                if u.from_version != at || self.version(&u.to_version).is_none() {
                    continue;
                }
                let candidate = (cost.0 + 1, cost.1 + u.patch_size);
                let better = best
                    .get(u.to_version.as_str())
                    .map(|(c, _)| candidate < *c)
                    .unwrap_or(true);
                if better && !done.contains(u.to_version.as_str()) {
                    best.insert(u.to_version.as_str(), (candidate, Some(i)));
                }
            }
        }
        if !best.contains_key(to) {
            return Err(ChainError::NoRoute {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        let mut steps = Vec::new();
        let mut at = to;
        while let Some((_, Some(i))) = best.get(at) {
            let u = &self.updates[*i];
            steps.push(u);
            at = u.from_version.as_str();
        }
        steps.reverse();
        Ok(steps)
    }

    /// The version an image is, and the patches from it to `to`. An image
    /// the chain does not know is refused: nothing is ever patched from an
    /// unknown start.
    pub fn route_from_image(&self, sha256: &str, to: &str) -> Result<(&ChainVersion, Vec<&ChainUpdate>), ChainError> {
        let start = self.version_by_sha256(sha256).ok_or_else(|| ChainError::UnknownImage {
            sha256: sha256.to_ascii_lowercase(),
        })?;
        let steps = self.route(&start.version, to)?;
        Ok((start, steps))
    }
}

/// Sixty-four hex digits.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A chain shaped like the published one: a stock original, three later
    /// versions, step patches between them and one direct patch.
    pub(crate) fn three_step_json(direct: bool) -> String {
        let h = |c: char| c.to_string().repeat(64);
        let mut updates = vec![
            format!(r#"{{"fromVersion":"original","toVersion":"1","patchFileName":"o-1.xdelta","patchSize":10,"patchSha256":"{}","downloadUrl":"https://example.invalid/o-1"}}"#, h('1')),
            format!(r#"{{"fromVersion":"1","toVersion":"2","patchFileName":"1-2.xdelta","patchSize":10,"patchSha256":"{}","downloadUrl":"https://example.invalid/1-2"}}"#, h('2')),
            format!(r#"{{"fromVersion":"2","toVersion":"3","patchFileName":"2-3.xdelta","patchSize":10,"patchSha256":"{}","downloadUrl":"https://example.invalid/2-3"}}"#, h('3')),
        ];
        if direct {
            updates.push(format!(r#"{{"fromVersion":"original","toVersion":"3","patchFileName":"o-3.xdelta","patchSize":99,"patchSha256":"{}","downloadUrl":"https://example.invalid/o-3"}}"#, h('4')));
        }
        format!(
            r#"{{"schemaVersion":2,"productName":"Test","latestVersion":"3","outputFileName":"t.iso","versions":[
                {{"version":"original","displayName":"Stock","fileSize":100,"sha256":"{}"}},
                {{"version":"1","displayName":"One","fileSize":110,"sha256":"{}"}},
                {{"version":"2","displayName":"Two","fileSize":120,"sha256":"{}"}},
                {{"version":"3","displayName":"Three","fileSize":130,"sha256":"{}"}}],
              "updates":[{}]}}"#,
            h('a'), h('b'), h('c'), h('d'), updates.join(",")
        )
    }

    #[test]
    fn a_three_step_chain_walks_to_its_last_version() {
        let chain = UpdateChain::parse(three_step_json(false).as_bytes()).unwrap();
        let steps = chain.route("original", &chain.latest_version).unwrap();
        let names: Vec<_> = steps.iter().map(|u| u.patch_file_name.as_str()).collect();
        assert_eq!(names, ["o-1.xdelta", "1-2.xdelta", "2-3.xdelta"]);
        // From the middle, only the rest of the walk.
        let (start, rest) = chain.route_from_image(&"B".repeat(64), "3").unwrap();
        assert_eq!(start.version, "1");
        assert_eq!(rest.len(), 2);
        // Already there: nothing to apply.
        assert!(chain.route("3", "3").unwrap().is_empty());
    }

    #[test]
    fn a_direct_patch_is_taken_over_three_steps() {
        let chain = UpdateChain::parse(three_step_json(true).as_bytes()).unwrap();
        let steps = chain.route("original", "3").unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].patch_file_name, "o-3.xdelta");
    }

    #[test]
    fn an_unknown_start_is_refused_by_name() {
        let chain = UpdateChain::parse(three_step_json(false).as_bytes()).unwrap();
        let unknown = "e".repeat(64);
        assert_eq!(
            chain.route_from_image(&unknown, "3").unwrap_err(),
            ChainError::UnknownImage { sha256: unknown.clone() }
        );
        // And a version with no patch leading anywhere is no route, not a panic.
        assert_eq!(
            chain.route("3", "original").unwrap_err(),
            ChainError::NoRoute { from: "3".into(), to: "original".into() }
        );
    }

    #[test]
    fn another_schema_is_refused_before_its_fields_are_read() {
        let text = three_step_json(false).replace("\"schemaVersion\":2", "\"schemaVersion\":3");
        assert_eq!(UpdateChain::parse(text.as_bytes()).unwrap_err(), ChainError::UnsupportedSchema(3));
    }

    #[test]
    fn hashes_match_whatever_their_case() {
        let chain = UpdateChain::parse(three_step_json(false).as_bytes()).unwrap();
        assert_eq!(chain.version_by_sha256(&"A".repeat(64)).unwrap().version, "original");
        assert_eq!(chain.version_by_sha256(&"a".repeat(64)).unwrap().version, "original");
    }

    /// A chain version may carry the emulator's CRC; an older chain without
    /// it still reads, and a value that is not a CRC is never read as none.
    #[test]
    fn a_chain_version_reads_its_crc_when_listed() {
        let (a, b, c, d) = ("a".repeat(64), "b".repeat(64), "c".repeat(64), "d".repeat(64));
        let text = format!(
            r#"{{"schemaVersion":2,"latestVersion":"0.6.1","versions":[
            {{"version":"original","fileSize":1,"sha256":"{a}"}},
            {{"version":"0.6","fileSize":1,"sha256":"{b}","crc":"0x0BADF00D"}},
            {{"version":"0.6.1","fileSize":1,"sha256":"{c}","crc":"3293eb6a"}},
            {{"version":"0.5","fileSize":1,"sha256":"{d}","crc":"3293EB6"}}]}}"#
        );
        let chain = UpdateChain::parse(text.as_bytes()).unwrap();
        assert_eq!(chain.version("original").unwrap().crc_value(), Ok(None));
        assert_eq!(chain.version("0.6").unwrap().crc_value(), Ok(Some(0x0BAD_F00D)));
        assert_eq!(chain.version("0.6.1").unwrap().crc_value(), Ok(Some(0x3293_EB6A)));
        assert_eq!(chain.version("0.5").unwrap().crc_value(), Err("3293EB6".to_string()));
    }
}

/// Download and read a profile's chain. A chain is a few kilobytes; more
/// than four megabytes is not one.
pub fn fetch(url: &str) -> Result<UpdateChain, ChainError> {
    let response = crate::net::text_agent().get(url).call().map_err(|e| ChainError::Unreadable(e.to_string()))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(response.into_reader(), 4 * 1024 * 1024), &mut bytes)
        .map_err(|e| ChainError::Unreadable(e.to_string()))?;
    UpdateChain::parse(&bytes)

}
