//! Editing an INI file without destroying the parts we do not own.
//!
//! # The bug this exists to fix
//!
//! The launcher generated whole configuration files from scratch on every
//! launch, on the stated theory that regenerating means the launcher stays the
//! single source of truth. That theory holds for the dozen keys the launcher
//! actually decides and is destructive for everything else.
//!
//! An emulator's settings file holds many sections the launcher has no opinion
//! about, among them the player's tuned settings and the paths to their own
//! game images. Replacing the file would silently delete them.
//!
//! So the launcher no longer writes files. It writes **keys**, and everything
//! it has no opinion about survives byte for byte.
//!
//! # What is preserved
//!
//! Comments, blank lines, section order, key order, and unusual spelling of
//! the original. A merge that changes nothing rewrites nothing: the round trip
//! of an untouched document is byte identical, which matters because a
//! launcher that reformats a config on every start looks like it is corrupting
//! it.

use std::collections::BTreeMap;

/// One line of an INI document, kept in its original form.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// `[Section]`
    Section { name: String, raw: String },
    /// `key = value`
    Pair {
        key: String,
        raw: String,
        /// The exact separator used, so `a=b` is not rewritten as `a = b`.
        sep: String,
    },
    /// A comment, a blank line, or anything unparsed. Never touched.
    Other(String),
}

/// An INI document that can be edited in place.
#[derive(Debug, Clone)]
pub struct IniDocument {
    lines: Vec<Line>,
    /// The newline the file used, so a CRLF file stays CRLF.
    newline: String,
    /// Whether the original ended with a newline.
    trailing_newline: bool,
}

/// The keys a caller wants set, as section then key then value.
pub type Overlay = BTreeMap<String, BTreeMap<String, String>>;

/// What a merge changed, so a caller can report it honestly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Keys whose value was changed.
    pub updated: Vec<String>,
    /// Keys that did not exist and were added.
    pub added: Vec<String>,
    /// Sections that did not exist and were created.
    pub sections_created: Vec<String>,
    /// Keys already holding the wanted value, so nothing was written.
    pub unchanged: Vec<String>,
}

impl MergeReport {
    /// Whether the document actually needs writing back.
    ///
    /// Used to skip the write entirely when nothing changed, which is what
    /// keeps timestamps and file contents stable across launches.
    pub fn is_noop(&self) -> bool {
        self.updated.is_empty() && self.added.is_empty() && self.sections_created.is_empty()
    }
}

impl IniDocument {
    /// Parse a document. Never fails: anything unrecognised is preserved
    /// verbatim as an untouched line, because refusing to load a config the
    /// player has hand edited would be worse than not understanding part of it.
    pub fn parse(text: &str) -> Self {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let trailing_newline = text.ends_with('\n');

        let lines = text
            .split_inclusive('\n')
            .map(|raw| Self::classify(raw.trim_end_matches(['\r', '\n'])))
            .collect();

        Self {
            lines,
            newline: newline.to_string(),
            trailing_newline,
        }
    }

    /// One line of text, read the way `parse` reads it.
    fn classify(stripped: &str) -> Line {
        // A UTF-8 byte-order mark before the first line is not part of it:
        // readers that understand INI files (PenguinScreen2's among them)
        // skip it, so a file that starts with one still starts with its
        // first section. The raw line keeps it, so the file is written back
        // byte for byte.
        let trimmed = stripped.trim_start_matches('\u{feff}').trim();

        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            return Line::Section {
                name: trimmed[1..trimmed.len() - 1].trim().to_string(),
                raw: stripped.to_string(),
            };
        }

        // A comment must never be read as a pair, or a commented-out
        // setting would be silently activated by a merge.
        if trimmed.starts_with('#') || trimmed.starts_with(';') || trimmed.is_empty() {
            return Line::Other(stripped.to_string());
        }

        if let Some(eq) = stripped.find('=') {
            let key = stripped[..eq].trim().to_string();
            if !key.is_empty() {
                // Capture the separator exactly, so `a=b` stays `a=b`.
                let left_pad: String = stripped[..eq]
                    .chars()
                    .rev()
                    .take_while(|c| c.is_whitespace())
                    .collect();
                let right_pad: String = stripped[eq + 1..]
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .collect();
                return Line::Pair {
                    key,
                    raw: stripped.to_string(),
                    sep: format!("{left_pad}={right_pad}"),
                };
            }
        }

        Line::Other(stripped.to_string())
    }

    /// Where one section's body sits: the index of its header, and the index
    /// one past its last line. Blank lines that trail the body up to the next
    /// header are the gap between sections, not part of the body.
    fn section_span(&self, section: &str) -> Option<(usize, usize)> {
        let start = self
            .lines
            .iter()
            .position(|l| matches!(l, Line::Section { name, .. } if name == section))?;
        let mut end = self.lines[start + 1..]
            .iter()
            .position(|l| matches!(l, Line::Section { .. }))
            .map(|i| start + 1 + i)
            .unwrap_or(self.lines.len());
        while end > start + 1 && matches!(&self.lines[end - 1], Line::Other(s) if s.trim().is_empty()) {
            end -= 1;
        }
        Some((start, end))
    }

    /// Every line inside one section, in order, without the header. Blank
    /// lines and comments included, because they are part of the body and a
    /// caller putting the body back should be able to put it back whole.
    ///
    /// Some sections hold bare lines rather than `key = value` pairs, and this
    /// is how those are read.
    pub fn raw_lines(&self, section: &str) -> Vec<String> {
        let Some((start, end)) = self.section_span(section) else {
            return Vec::new();
        };
        self.lines[start + 1..end]
            .iter()
            .map(|l| match l {
                Line::Section { raw, .. } | Line::Pair { raw, .. } | Line::Other(raw) => raw.clone(),
            })
            .collect()
    }

    /// Put a whole body under one section header, creating the section at the
    /// end of the document when it is absent and removing it, header included,
    /// when `lines` is empty. Nothing outside the section is touched. Returns
    /// whether the document changed at all.
    pub fn replace_raw_lines(&mut self, section: &str, lines: &[String]) -> bool {
        match self.section_span(section) {
            Some((start, end)) => {
                if self.raw_lines(section) == lines {
                    return false;
                }
                if lines.is_empty() {
                    // The section goes, and so does the one blank line that
                    // separated it from what came before, which is the gap a
                    // create put there. The blanks after it stay: they are now
                    // the gap before the next section.
                    let from = if start > 0 && matches!(&self.lines[start - 1], Line::Other(s) if s.trim().is_empty()) {
                        start - 1
                    } else {
                        start
                    };
                    self.lines.drain(from..end);
                    return true;
                }
                // Keep the original header spelling when the section stays.
                let replacement: Vec<Line> = std::iter::once(self.lines[start].clone())
                    .chain(lines.iter().map(|l| Self::classify(l)))
                    .collect();
                self.lines.splice(start..end, replacement);
                true
            }
            None => {
                if lines.is_empty() {
                    return false;
                }
                let needs_gap = !self.lines.is_empty()
                    && !matches!(self.lines.last(), Some(Line::Other(s)) if s.trim().is_empty());
                if needs_gap {
                    self.lines.push(Line::Other(String::new()));
                }
                self.lines.push(Line::Section {
                    name: section.to_string(),
                    raw: format!("[{section}]"),
                });
                self.lines.extend(lines.iter().map(|l| Self::classify(l)));
                self.trailing_newline = true;
                true
            }
        }
    }

    /// Every section header's name, in file order, duplicates included.
    pub fn section_names(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Section { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    /// Every `key = value` pair, both trimmed, in every section whose name
    /// `matches`, in file order. This is how a reader that merges repeated
    /// sections and keeps repeated keys sees them.
    pub fn pairs_in(&self, matches: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
        let mut inside = false;
        let mut out = Vec::new();
        for line in &self.lines {
            match line {
                Line::Section { name, .. } => inside = matches(name),
                Line::Pair { key, raw, .. } if inside => {
                    let value = raw.split_once('=').map(|(_, v)| v.trim()).unwrap_or("");
                    out.push((key.clone(), value.to_string()));
                }
                _ => {}
            }
        }
        out
    }

    /// Every `key = value` pair with the section it sits in (`""` before
    /// the first header), in file order, the value trimmed. A reader that
    /// ignores case or merges repeated sections is built on this.
    pub fn all_pairs(&self) -> Vec<(String, String, String)> {
        let mut section = String::new();
        let mut out = Vec::new();
        for line in &self.lines {
            match line {
                Line::Section { name, .. } => section = name.clone(),
                Line::Pair { key, raw, .. } => {
                    let value = raw.split_once('=').map(|(_, v)| v.trim()).unwrap_or("");
                    out.push((section.clone(), key.clone(), value.to_string()));
                }
                Line::Other(_) => {}
            }
        }
        out
    }

    /// Take out every pair for which `drop(section, key, value)` is true,
    /// the value trimmed. Everything else stays exactly as it was. Returns
    /// how many pairs went.
    pub fn remove_pairs(&mut self, drop: &dyn Fn(&str, &str, &str) -> bool) -> usize {
        let mut section = String::new();
        let before = self.lines.len();
        self.lines.retain(|line| match line {
            Line::Section { name, .. } => {
                section = name.clone();
                true
            }
            Line::Pair { key, raw, .. } => {
                let value = raw.split_once('=').map(|(_, v)| v.trim()).unwrap_or("");
                !drop(&section, key, value)
            }
            Line::Other(_) => true,
        });
        before - self.lines.len()
    }

    /// Read a value, if it is set.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let mut current: Option<&str> = None;
        for line in &self.lines {
            match line {
                Line::Section { name, .. } => current = Some(name),
                Line::Pair { key: k, raw, sep } if current == Some(section) && k == key => {
                    let idx = raw.find(sep.trim_end())?;
                    let after = &raw[idx + sep.len()..];
                    return Some(after);
                }
                _ => {}
            }
        }
        None
    }

    /// Set the keys in `overlay`, leaving everything else exactly as it was.
    pub fn merge(&mut self, overlay: &Overlay) -> MergeReport {
        let mut report = MergeReport::default();

        for (section, keys) in overlay {
            for (key, value) in keys {
                let label = format!("{section}/{key}");
                match self.set_existing(section, key, value) {
                    SetResult::Updated => report.updated.push(label),
                    SetResult::AlreadyCorrect => report.unchanged.push(label),
                    SetResult::NoSuchKey => {
                        if self.append_to_section(section, key, value) {
                            report.added.push(label);
                        } else {
                            self.create_section(section, key, value);
                            if !report.sections_created.contains(section) {
                                report.sections_created.push(section.clone());
                            }
                            report.added.push(label);
                        }
                    }
                }
            }
        }

        report
    }

    /// Set the keys in `overlay`, but **only where the key is not already
    /// there**. A key the file already carries is left exactly as it is,
    /// whatever its value.
    ///
    /// This is how the launcher states a default without taking the key away
    /// from the player. `merge` says "this value, always"; `merge_absent` says
    /// "this value, if nobody has said otherwise". The difference is the whole
    /// reason a player's graphics and controller choices used to be reverted on
    /// every launch: the launcher had only the first verb.
    ///
    /// `MergeReport::updated` is therefore always empty. Nothing this function
    /// does can overwrite a value.
    pub fn merge_absent(&mut self, overlay: &Overlay) -> MergeReport {
        let mut report = MergeReport::default();

        for (section, keys) in overlay {
            for (key, value) in keys {
                let label = format!("{section}/{key}");
                if self.get(section, key).is_some() {
                    report.unchanged.push(label);
                    continue;
                }
                if self.append_to_section(section, key, value) {
                    report.added.push(label);
                } else {
                    self.create_section(section, key, value);
                    if !report.sections_created.contains(section) {
                        report.sections_created.push(section.clone());
                    }
                    report.added.push(label);
                }
            }
        }

        report
    }

    /// Take one key out of one section. Everything else, comments and blank
    /// lines included, stays exactly as it was. Returns whether a pair was
    /// removed.
    pub fn remove(&mut self, section: &str, key: &str) -> bool {
        let mut current: Option<String> = None;
        let mut index = None;
        for (i, line) in self.lines.iter().enumerate() {
            match line {
                Line::Section { name, .. } => current = Some(name.clone()),
                Line::Pair { key: k, .. } if current.as_deref() == Some(section) && k == key => {
                    index = Some(i);
                    break;
                }
                _ => {}
            }
        }
        match index {
            Some(i) => {
                self.lines.remove(i);
                true
            }
            None => false,
        }
    }

    fn set_existing(&mut self, section: &str, key: &str, value: &str) -> SetResult {
        let mut current: Option<String> = None;
        for line in self.lines.iter_mut() {
            match line {
                Line::Section { name, .. } => current = Some(name.clone()),
                Line::Pair {
                    key: k, raw, sep, ..
                } if current.as_deref() == Some(section) && k == key => {
                    let wanted = format!("{k}{sep}{value}");
                    if *raw == wanted {
                        return SetResult::AlreadyCorrect;
                    }
                    *raw = wanted;
                    return SetResult::Updated;
                }
                _ => {}
            }
        }
        SetResult::NoSuchKey
    }

    /// Append a key to an existing section. Returns false if the section is
    /// absent.
    fn append_to_section(&mut self, section: &str, key: &str, value: &str) -> bool {
        let start = self
            .lines
            .iter()
            .position(|l| matches!(l, Line::Section { name, .. } if name == section));
        let Some(start) = start else { return false };

        // Insert after the last pair in this section, before any trailing
        // blank lines, so a new key does not land after a comment that belongs
        // to the next section.
        let mut insert_at = start + 1;
        let mut last_pair = start;
        for (i, line) in self.lines.iter().enumerate().skip(start + 1) {
            match line {
                Line::Section { .. } => break,
                Line::Pair { .. } => {
                    last_pair = i;
                    insert_at = i + 1;
                }
                Line::Other(_) => {}
            }
        }
        if last_pair > start {
            insert_at = last_pair + 1;
        }

        self.lines.insert(
            insert_at,
            Line::Pair {
                key: key.to_string(),
                raw: format!("{key} = {value}"),
                sep: " = ".to_string(),
            },
        );
        true
    }

    fn create_section(&mut self, section: &str, key: &str, value: &str) {
        // A blank line before a new section, unless the document is empty or
        // already ends blank.
        let needs_gap = !self.lines.is_empty()
            && !matches!(self.lines.last(), Some(Line::Other(s)) if s.trim().is_empty());
        if needs_gap {
            self.lines.push(Line::Other(String::new()));
        }
        self.lines.push(Line::Section {
            name: section.to_string(),
            raw: format!("[{section}]"),
        });
        self.lines.push(Line::Pair {
            key: key.to_string(),
            raw: format!("{key} = {value}"),
            sep: " = ".to_string(),
        });
    }

    /// Serialise back. An untouched document round trips byte for byte.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            let text = match line {
                Line::Section { raw, .. } => raw,
                Line::Pair { raw, .. } => raw,
                Line::Other(raw) => raw,
            };
            out.push_str(text);
            let last = i + 1 == self.lines.len();
            if !last || self.trailing_newline {
                out.push_str(&self.newline);
            }
        }
        out
    }
}

/// Provided so `to_string()` exists in the ordinary way, rather than as an
/// inherent method shadowing it.
impl std::fmt::Display for IniDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.render())
    }
}

enum SetResult {
    Updated,
    AlreadyCorrect,
    NoSuchKey,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_takes_one_key_out_and_leaves_everything_else_byte_for_byte() {
        let text = "[General]\r\nLoadPath = User/Load///\r\nGDBPort = -1\r\n[Core]\r\nSlotA = 255\r\n";
        let mut doc = IniDocument::parse(text);
        assert!(doc.remove("General", "LoadPath"));
        assert!(!doc.remove("General", "LoadPath"), "gone already");
        assert!(!doc.remove("Nope", "GDBPort"), "wrong section");
        assert_eq!(doc.render(), "[General]\r\nGDBPort = -1\r\n[Core]\r\nSlotA = 255\r\n");
        let untouched = IniDocument::parse(text);
        assert_eq!(untouched.render(), text);
    }

    fn overlay(items: &[(&str, &str, &str)]) -> Overlay {
        let mut o = Overlay::new();
        for (s, k, v) in items {
            o.entry(s.to_string())
                .or_default()
                .insert(k.to_string(), v.to_string());
        }
        o
    }

    /// The verb that lets the launcher state a default without owning the key.
    ///
    /// A key already in the file keeps its value whatever that value is, and
    /// the document is not rewritten at all. A key that is absent is added, so
    /// a fresh install still gets the tuned default.
    #[test]
    fn merge_absent_never_updates_an_existing_key() {
        let text = "[Settings]\r\nInternalResolution = 4\r\nMSAA = 0x00000008\r\n\r\n; mine\r\n[Hacks]\r\nDeferEFBCopies = False\r\n";
        let mut doc = IniDocument::parse(text);
        let report = doc.merge_absent(&overlay(&[
            ("Settings", "InternalResolution", "3"),
            ("Settings", "MSAA", "1"),
            ("Hacks", "DeferEFBCopies", "True"),
        ]));

        assert!(report.updated.is_empty(), "merge_absent must never update: {report:?}");
        assert!(report.added.is_empty(), "nothing was absent");
        assert_eq!(
            doc.render(),
            text,
            "a document where every key was already present must come back byte for byte"
        );
        assert_eq!(doc.get("Settings", "InternalResolution"), Some("4"));
        assert_eq!(doc.get("Settings", "MSAA"), Some("0x00000008"));
        assert_eq!(doc.get("Hacks", "DeferEFBCopies"), Some("False"));
    }

    /// The other half: an absent key is still seeded, so the launcher's tuned
    /// defaults reach a fresh user folder.
    #[test]
    fn merge_absent_still_seeds_a_key_that_is_not_there() {
        let mut doc = IniDocument::parse("[Settings]\nInternalResolution = 2\n");
        let report = doc.merge_absent(&overlay(&[
            ("Settings", "InternalResolution", "3"),
            ("Settings", "MaxAnisotropy", "4"),
            ("Enhancements", "ArbitraryMipmapDetection", "False"),
        ]));

        assert!(report.updated.is_empty());
        assert_eq!(doc.get("Settings", "InternalResolution"), Some("2"), "the player's value stands");
        assert_eq!(doc.get("Settings", "MaxAnisotropy"), Some("4"), "absent, so seeded");
        assert_eq!(doc.get("Enhancements", "ArbitraryMipmapDetection"), Some("False"));
        assert_eq!(report.sections_created, vec!["Enhancements".to_string()]);
    }

    /// The whole reason this module exists. A real settings file has sections
    /// the launcher has no opinion about, and losing them loses the player's
    /// tuned emulation settings and the paths to their own game images.
    #[test]
    fn sections_we_do_not_touch_survive_exactly() {
        let src = "[Core]\nCPUThread = True\nSyncGPU = False\n\n\
                   [GameList]\nISOPath0 = D:\\games\n\n\
                   [Display]\nFullscreen = False\n";
        let mut d = IniDocument::parse(src);
        d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        let out = d.render();

        assert!(out.contains("CPUThread = True"), "{out}");
        assert!(out.contains("SyncGPU = False"), "{out}");
        assert!(out.contains("ISOPath0 = D:\\games"), "{out}");
        assert!(out.contains("Fullscreen = True"), "{out}");
        assert!(!out.contains("Fullscreen = False"), "{out}");
    }

    /// A merge that changes nothing must rewrite nothing. A launcher that
    /// reformats a config on every start looks like it is corrupting it.
    #[test]
    fn an_untouched_document_round_trips_byte_for_byte() {
        let src = "; a comment\n[Core]\nCPUThread=True\n\n\n[Display]\n  Fullscreen  =  False  \n";
        let d = IniDocument::parse(src);
        assert_eq!(d.render(), src);
    }

    #[test]
    fn setting_a_value_that_is_already_correct_is_a_noop() {
        let src = "[Display]\nFullscreen = True\n";
        let mut d = IniDocument::parse(src);
        let r = d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        assert!(r.is_noop(), "{r:?}");
        assert_eq!(d.render(), src);
    }

    /// Updating must replace in place, never append, or the file grows a
    /// duplicate key every launch and which one wins becomes parser-dependent.
    #[test]
    fn updating_replaces_in_place_and_never_duplicates() {
        let src = "[Display]\nFullscreen = False\nRenderToMain = True\n";
        let mut d = IniDocument::parse(src);
        for _ in 0..5 {
            d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        }
        let out = d.render();
        assert_eq!(out.matches("Fullscreen").count(), 1, "{out}");
        assert!(out.contains("RenderToMain = True"), "{out}");
    }

    #[test]
    fn a_new_key_joins_the_existing_section() {
        let src = "[Display]\nFullscreen = True\n\n[Core]\nCPUThread = True\n";
        let mut d = IniDocument::parse(src);
        let r = d.merge(&overlay(&[("Display", "RenderToMain", "True")]));
        assert_eq!(r.added, vec!["Display/RenderToMain"]);
        let out = d.render();
        // It must land inside [Display], not after [Core].
        let disp = out.find("[Display]").unwrap();
        let core = out.find("[Core]").unwrap();
        let added = out.find("RenderToMain").unwrap();
        assert!(
            disp < added && added < core,
            "landed in the wrong section:\n{out}"
        );
    }

    #[test]
    fn a_missing_section_is_created() {
        let src = "[Core]\nCPUThread = True\n";
        let mut d = IniDocument::parse(src);
        let r = d.merge(&overlay(&[("Logger", "WriteToFile", "False")]));
        assert_eq!(r.sections_created, vec!["Logger"]);
        let out = d.render();
        assert!(out.contains("[Logger]"), "{out}");
        assert!(out.contains("WriteToFile = False"), "{out}");
        assert!(out.contains("CPUThread = True"), "{out}");
    }

    /// A commented-out setting must not be read as a live one, or a merge would
    /// silently activate something the player deliberately disabled.
    #[test]
    fn a_commented_setting_is_not_treated_as_a_pair() {
        let src = "[Core]\n; CPUThread = False\n# SyncGPU = False\n";
        let mut d = IniDocument::parse(src);
        assert_eq!(d.get("Core", "CPUThread"), None);
        let r = d.merge(&overlay(&[("Core", "CPUThread", "True")]));
        assert_eq!(r.added, vec!["Core/CPUThread"]);
        let out = d.render();
        assert!(out.contains("; CPUThread = False"), "comment lost:\n{out}");
        assert!(out.contains("CPUThread = True"), "{out}");
    }

    /// A CRLF file must stay CRLF. Rewriting line endings on a config makes
    /// every line show as changed in any diff the player looks at.
    #[test]
    fn line_endings_are_preserved() {
        let src = "[Display]\r\nFullscreen = False\r\n";
        let mut d = IniDocument::parse(src);
        d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        let out = d.render();
        assert!(out.contains("\r\n"), "lost CRLF");
        assert!(!out.contains("\n\n"), "mixed endings: {out:?}");
    }

    #[test]
    fn unusual_spacing_is_kept_when_updating() {
        let src = "[Display]\nFullscreen=False\n";
        let mut d = IniDocument::parse(src);
        d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        assert_eq!(d.render(), "[Display]\nFullscreen=True\n");
    }

    #[test]
    fn an_empty_document_gains_what_it_needs() {
        let mut d = IniDocument::parse("");
        d.merge(&overlay(&[("Display", "Fullscreen", "True")]));
        let out = d.render();
        assert!(out.contains("[Display]"), "{out}");
        assert!(out.contains("Fullscreen = True"), "{out}");
    }

    /// The same key in two different sections is two different settings.
    #[test]
    fn keys_are_scoped_to_their_section() {
        let src = "[A]\nEnabled = False\n\n[B]\nEnabled = False\n";
        let mut d = IniDocument::parse(src);
        d.merge(&overlay(&[("B", "Enabled", "True")]));
        let out = d.render();
        let a = out.find("[A]").unwrap();
        let b = out.find("[B]").unwrap();
        assert!(
            out[a..b].contains("Enabled = False"),
            "A was changed:\n{out}"
        );
        assert!(
            out[b..].contains("Enabled = True"),
            "B was not changed:\n{out}"
        );
    }

    #[test]
    fn reading_back_a_value_works() {
        let src = "[Display]\nFullscreen = True\nScale=2\n";
        let d = IniDocument::parse(src);
        assert_eq!(d.get("Display", "Fullscreen"), Some("True"));
        assert_eq!(d.get("Display", "Scale"), Some("2"));
        assert_eq!(d.get("Display", "Absent"), None);
        assert_eq!(d.get("Nope", "Fullscreen"), None);
    }
}
