//! Controllers: the pad family, and PenguinScreen2's pads.
//!
//! [`ps2`] writes `[Pad1]`/`[Pad2]` for PenguinScreen2 from the launcher's own
//! view of the pads ([`crate::devices::sdl`]). [`DeviceFamily`] is recorded by
//! first run; [`Tuning`] is the per-device tuning the pad navigation reads.

use serde::{Deserialize, Serialize};

/// The family of a connected device.
///
/// Decides how a pad is named and which device backend reads it, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceFamily {
    Xbox,
    PlayStation,
    Nintendo,
    SteamDeck,
    GameCubeAdapter,
    Generic,
    Keyboard,
}

impl DeviceFamily {
    pub fn label(self) -> &'static str {
        match self {
            DeviceFamily::Xbox => "Xbox controller",
            DeviceFamily::PlayStation => "PlayStation controller",
            DeviceFamily::Nintendo => "Nintendo controller",
            DeviceFamily::SteamDeck => "Steam Deck",
            DeviceFamily::GameCubeAdapter => "GameCube adapter",
            DeviceFamily::Generic => "Controller",
            DeviceFamily::Keyboard => "Keyboard",
        }
    }

    /// Classify from an SDL controller name.
    ///
    /// Deliberately generous. A device we cannot place still works; it is just
    /// named generically.
    pub fn from_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        // Xbox is tested FIRST and deliberately. SDL reports Sony pads as the
        // bare string "Wireless Controller", so that phrase has to count as a
        // PlayStation signal, but it also appears inside "Xbox Wireless
        // Controller". Testing PlayStation first classified every modern Xbox
        // pad as a PlayStation one, which showed the wrong button art on the
        // most common controller there is. Found by a test, not by inspection.
        if n.contains("xbox") || n.contains("xinput") {
            DeviceFamily::Xbox
        } else if Self::looks_playstation(&n) {
            DeviceFamily::PlayStation
        } else if n.contains("steam deck") {
            DeviceFamily::SteamDeck
        } else if n.contains("nintendo")
            || n.contains("switch")
            || n.contains("joy-con")
            || n.contains("pro controller")
        {
            DeviceFamily::Nintendo
        } else if n.contains("gamecube") || n.contains("wup-028") {
            DeviceFamily::GameCubeAdapter
        } else {
            DeviceFamily::Generic
        }
    }

    /// Whether a lowercased device name looks like a Sony pad.
    ///
    /// Shared by [`DeviceFamily::from_name`] and the conflict detector so the
    /// two cannot drift apart and disagree about the same device.
    fn looks_playstation(lower: &str) -> bool {
        if lower.contains("xbox") {
            return false;
        }
        lower.contains("dualsense")
            || lower.contains("dualshock")
            || lower.contains("ps5")
            || lower.contains("ps4")
            || lower.contains("playstation")
            || lower.contains("wireless controller")
    }
}

/// Per-device tuning, all of it adjustable at any time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    /// Percentage of stick travel ignored at rest.
    pub deadzone_percent: u8,
    /// How far a trigger must travel before it counts as pressed.
    pub trigger_threshold_percent: u8,
    pub rumble_percent: u8,
    /// Stick sensitivity, 100 being unmodified.
    pub sensitivity_percent: u8,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            deadzone_percent: 15,
            trigger_threshold_percent: 50,
            rumble_percent: 100,
            sensitivity_percent: 100,
        }
    }
}

// ---------------------------------------------------------------------------
// PenguinScreen2 pads
// ---------------------------------------------------------------------------

/// `[Pad1]` and `[Pad2]` for PenguinScreen2, written from the launcher's own
/// view of the pads ([`crate::devices::sdl`]).
///
/// PenguinScreen2 binds nothing by itself when a pad is connected, so without
/// this the game boots with no controller. The table is PenguinScreen2's own
/// automatic mapping for an SDL gamepad (`SDLInputSource`'s generic button and
/// axis tables, applied to the DualShock 2's binding names in
/// `PadDualshock2.cpp`), so a pad bound here behaves as if the player had
/// pressed "Automatic Mapping" in PenguinScreen2's controller window. One
/// exception: for a PlayStation 3 pad that SDL drives through its Sixaxis
/// driver, PenguinScreen2's Automatic Mapping binds the pressure-sensitive
/// buttons to the pad's pressure axes (`FullJoyAxisN`); the launcher cannot
/// tell that driver from its device listing and writes the plain table, so
/// such a pad has no pressure until the player presses Automatic Mapping.
///
/// # Whose a port is
///
/// The launcher keeps a record beside the settings file
/// ([`RECORD_FILE`]) of exactly what it wrote to each port. A port is the
/// launcher's only while it still holds exactly that. Anything else is the
/// player's and is left as it is, with a sentence: bindings the player changed,
/// the launcher's own table for another pad number (what Automatic Mapping
/// writes when the player swaps the pads), a controller type other than a
/// DualShock 2 (a Guitar, or a port switched off), and a port with no record.
/// A port with no record and no DualShock 2 binding is empty, and the launcher
/// fills it. A pad a port the player kept uses is never given to the other port.
///
/// Ports are read as PenguinScreen2 reads its settings file: section and key
/// names in any case, a repeated section merged into one, a byte-order mark
/// skipped. The launcher writes only to a port held in one `[PadN]` section
/// spelled exactly so; a port spread over several sections or spelled another
/// way is left, with a sentence.
pub mod bind;

pub mod ps2 {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use serde::{Deserialize, Serialize};

    use crate::devices::sdl::{Pad, Source, View};
    use crate::ini::{IniDocument, Overlay};

    /// DualShock 2 binding name, then the SDL control it takes.
    pub const DUALSHOCK2: &[(&str, &str)] = &[
        ("Up", "DPadUp"),
        ("Right", "DPadRight"),
        ("Down", "DPadDown"),
        ("Left", "DPadLeft"),
        ("Triangle", "FaceNorth"),
        ("Circle", "FaceEast"),
        ("Cross", "FaceSouth"),
        ("Square", "FaceWest"),
        ("Select", "Back"),
        ("Start", "Start"),
        ("L1", "LeftShoulder"),
        ("L2", "+LeftTrigger"),
        ("R1", "RightShoulder"),
        ("R2", "+RightTrigger"),
        ("L3", "LeftStick"),
        ("R3", "RightStick"),
        ("LUp", "-LeftY"),
        ("LRight", "+LeftX"),
        ("LDown", "+LeftY"),
        ("LLeft", "-LeftX"),
        ("RUp", "-RightY"),
        ("RRight", "+RightX"),
        ("RDown", "+RightY"),
        ("RLeft", "-RightX"),
        ("LargeMotor", "LargeMotor"),
        ("SmallMotor", "SmallMotor"),
    ];

    /// PenguinScreen2 has two ports without a multitap.
    pub const PORTS: u8 = 2;

    /// The controller type PenguinScreen2 names a DualShock 2.
    pub const DUALSHOCK2_TYPE: &str = "DualShock2";
    /// The type of an empty port.
    pub const NOT_CONNECTED_TYPE: &str = "None";
    /// The key that holds a port's controller type.
    pub const TYPE_KEY: &str = "Type";

    /// The record of what the launcher wrote, kept next to `PenguinScreen2.ini`
    /// (PenguinScreen2 reads `.ini` files only).
    pub const RECORD_FILE: &str = "launcher-pads.json";

    /// `Pad1` for port 1.
    pub fn section(port: u8) -> String {
        format!("Pad{port}")
    }

    /// The bindings for one pad, `SDL-<number>`.
    pub fn bindings(number: u32) -> Vec<(&'static str, String)> {
        DUALSHOCK2.iter().map(|(key, control)| (*key, format!("SDL-{number}/{control}"))).collect()
    }

    /// What the launcher wrote to one port.
    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PortRecord {
        /// `SDL-0`, or empty when no pad was bound.
        #[serde(default)]
        pub device: String,
        /// The pad's name, for a person reading the file.
        #[serde(default)]
        pub name: String,
        /// Every key the launcher manages on the port (`Type` and the
        /// DualShock 2 bindings), as written, in the launcher's order.
        pub keys: Vec<(String, String)>,
    }

    /// What the launcher wrote to the ports, by port number.
    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Record {
        pub ports: BTreeMap<u8, PortRecord>,
    }

    impl Record {
        /// The record beside a settings file. A missing or unreadable record is
        /// an empty one, so every bound port counts as the player's: the safe
        /// side.
        pub fn load(path: &Path) -> Record {
            std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }

        /// Write the record, unless the file already holds exactly it.
        pub fn save(&self, path: &Path) -> std::io::Result<bool> {
            if Record::load(path) == *self && path.exists() {
                return Ok(false);
            }
            let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
            std::fs::write(path, text + "\n")?;
            Ok(true)
        }
    }

    /// A port as PenguinScreen2 reads it.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Port {
        /// How many section headers name this port, in any case.
        pub headers: usize,
        /// Whether one header names it, spelled `PadN` exactly.
        pub writable: bool,
        /// Every pair in every section naming the port, in file order.
        pub pairs: Vec<(String, String)>,
    }

    impl Port {
        /// Read port `port` from the settings file.
        pub fn read(doc: &IniDocument, port: u8) -> Port {
            let name = section(port);
            let names = doc.section_names();
            let headers = names.iter().filter(|n| n.eq_ignore_ascii_case(&name)).count();
            let writable = headers == 1 && names.iter().any(|n| *n == name);
            let pairs = doc.pairs_in(&|s: &str| s.eq_ignore_ascii_case(&name));
            Port { headers, writable, pairs }
        }

        /// The controller type, as PenguinScreen2 reads it: the first value,
        /// key in any case.
        pub fn controller_type(&self) -> Option<&str> {
            self.pairs.iter().find(|(k, _)| k.eq_ignore_ascii_case(TYPE_KEY)).map(|(_, v)| v.as_str())
        }

        /// The pairs the launcher manages: `Type` and the DualShock 2 keys.
        fn managed(&self) -> Vec<(String, String)> {
            self.pairs
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(TYPE_KEY) || DUALSHOCK2.iter().any(|(d, _)| d.eq_ignore_ascii_case(k)))
                .cloned()
                .collect()
        }

        /// Whether any DualShock 2 binding is set.
        fn has_bindings(&self) -> bool {
            self.pairs.iter().any(|(k, v)| !v.is_empty() && DUALSHOCK2.iter().any(|(d, _)| d.eq_ignore_ascii_case(k)))
        }

        /// Whether the port holds exactly what the record says the launcher
        /// wrote.
        fn holds(&self, record: &PortRecord) -> bool {
            let mut have = self.managed();
            let mut want = record.keys.clone();
            have.sort();
            want.sort();
            have == want
        }

        /// The `<n>` of every `SDL-<n>/` the port's bindings use.
        pub fn pads_used(&self) -> BTreeSet<u32> {
            let mut out = BTreeSet::new();
            for (_, v) in &self.pairs {
                let mut rest = v.as_str();
                while let Some(at) = rest.find("SDL-") {
                    rest = &rest[at + 4..];
                    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                    if !digits.is_empty() && rest[digits.len()..].starts_with('/') {
                        if let Ok(n) = digits.parse() {
                            out.insert(n);
                        }
                    }
                }
            }
            out
        }
    }

    /// Who a port belongs to now.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Owner {
        /// No DualShock 2 binding is set, the type is a DualShock 2 or unset,
        /// and the launcher has no record of it.
        Empty,
        /// It holds exactly what the record says the launcher wrote.
        Launcher,
        /// The launcher bound a pad here before (the record says so), and the
        /// port now has no DualShock 2 binding: the player cleared it in
        /// PenguinScreen2. It stays empty.
        Cleared,
        /// The player set a controller type other than a DualShock 2.
        OtherType(String),
        /// Anything else: the player set it in PenguinScreen2.
        Player,
    }

    /// Whose the port is, given the record of what the launcher wrote.
    pub fn owner(port: &Port, record: Option<&PortRecord>) -> Owner {
        if record.is_some_and(|r| port.holds(r)) {
            return Owner::Launcher;
        }
        match port.controller_type() {
            Some(t) if !t.is_empty() && t != DUALSHOCK2_TYPE => return Owner::OtherType(t.to_string()),
            _ => {}
        }
        if port.has_bindings() {
            return Owner::Player;
        }
        let bound_before = record.is_some_and(|r| {
            r.keys.iter().any(|(k, v)| !v.is_empty() && DUALSHOCK2.iter().any(|(d, _)| d.eq_ignore_ascii_case(k)))
        });
        if bound_before { Owner::Cleared } else { Owner::Empty }
    }

    /// What `pads reset` did to one port.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Reset {
        /// The launcher forgot it had bound the port, so the next launch fills it.
        Forgotten,
        /// The port holds exactly what the launcher wrote: it is already the
        /// launcher's, and forgetting the record would turn it into the player's.
        AlreadyLauncher,
        /// The port is empty and was never the launcher's.
        NothingToReset,
    }

    /// Hand port `port` back to the launcher: forget the record of a port the
    /// player cleared. Refused (with a sentence) for a port the player bound or
    /// gave another controller type, and for a port that is not 1 or 2.
    pub fn reset_port(doc: &IniDocument, record: &mut Record, port: u8) -> Result<Reset, String> {
        if port == 0 || port > PORTS {
            return Err(format!("Port {port} does not exist: PenguinScreen2 has ports 1 and {PORTS}."));
        }
        let p = Port::read(doc, port);
        match owner(&p, record.ports.get(&port)) {
            Owner::Cleared => {
                record.ports.remove(&port);
                Ok(Reset::Forgotten)
            }
            Owner::Launcher => Ok(Reset::AlreadyLauncher),
            Owner::Empty => Ok(Reset::NothingToReset),
            Owner::Player | Owner::OtherType(_) => Err(format!(
                "Port {port} keeps controls set in PenguinScreen2, so nothing was changed. To give it back to the \
                 launcher, clear it in PenguinScreen2's controller settings first."
            )),
        }
    }

    /// [`reset_port`] on the files in the emulator's `inis` folder: the record
    /// is written only when it changed.
    pub fn reset_in(inis: &Path, port: u8) -> Result<Reset, String> {
        let doc = std::fs::read_to_string(inis.join("PenguinScreen2.ini"))
            .map(|t| IniDocument::parse(&t))
            .unwrap_or_else(|_| IniDocument::parse(""));
        let path = inis.join(RECORD_FILE);
        let mut record = Record::load(&path);
        let out = reset_port(&doc, &mut record, port)?;
        if out == Reset::Forgotten {
            record
                .save(&path)
                .map_err(|e| format!("The launcher could not save its record of the ports ({e}). Nothing was changed."))?;
        }
        Ok(out)
    }

    /// The `[SDLHints]` pairs as PenguinScreen2 hands them to `SDL_SetHint`:
    /// every section of that name in any case, in file order, a key spelled
    /// as its first appearance (the reader ignores the case of key names).
    pub fn sdl_hints(doc: &IniDocument) -> Vec<(String, String)> {
        let mut first: Vec<String> = Vec::new();
        doc.pairs_in(&|s: &str| s.eq_ignore_ascii_case("SDLHints"))
            .into_iter()
            .map(|(k, v)| {
                let key = match first.iter().find(|f| f.eq_ignore_ascii_case(&k)) {
                    Some(f) => f.clone(),
                    None => {
                        first.push(k.clone());
                        k
                    }
                };
                (key, v)
            })
            .collect()
    }

    /// What a launch does to the two ports, worked out before anything is
    /// written.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Plan {
        pub set: Overlay,
        pub remove: Vec<(String, String)>,
        /// `(port, what it holds)` for every bound port.
        pub pads: Vec<(u8, String)>,
        /// Sentences for the player, in order.
        pub notes: Vec<String>,
        /// The record to keep after the plan is applied.
        pub record: Record,
    }

    impl Plan {
        /// Whether no port has a controller.
        pub fn no_controller(&self) -> bool {
            self.pads.is_empty()
        }
    }

    const BIND_BY_HAND: &str = "Bind it by hand in PenguinScreen2's controller settings.";

    /// Decide the two ports with no record of an earlier launch: every bound
    /// port counts as the player's.
    pub fn plan(view: &View, doc: &IniDocument) -> Plan {
        plan_with_record(view, doc, &Record::default())
    }

    /// Decide the two ports from the view, the settings file as it is and the
    /// record of what the launcher wrote last time, with no saved tables.
    pub fn plan_with_record(view: &View, doc: &IniDocument, record: &Record) -> Plan {
        plan_with_saved(view, doc, record, &super::bind::Saved::default())
    }

    /// Decide the two ports, also using the tables the player saved with
    /// press-to-bind ([`super::bind`]).
    ///
    /// A pad with a saved table gets it instead of the automatic table, and a
    /// joystick SDL has no layout for becomes bindable once it has one. The
    /// rule that keeps the player's own PenguinScreen2 edits is unchanged: a
    /// table is written only into a port that is empty or still holds exactly
    /// what the record says the launcher wrote; a port set in PenguinScreen2
    /// is kept, and a saved table that could not be used is named.
    pub fn plan_with_saved(view: &View, doc: &IniDocument, record: &Record, saved: &super::bind::Saved) -> Plan {
        let mut plan = Plan::default();
        match &view.source {
            Source::Sdl | Source::Kernel => {}
            Source::File(p) => plan.notes.push(format!(
                "Controllers were read from {} (a test override), not from this machine.",
                p.display()
            )),
            Source::Unsupported(why) => plan.notes.push(format!(
                "The launcher did not set up controllers: {why}. {BIND_BY_HAND}"
            )),
        }
        // Port 1 takes SDL's lowest numbered gamepad, port 2 the next: SDL
        // numbers its pads as players (a Steam pad's number is its Steam slot).
        let mut gamepads: Vec<&Pad> =
            view.pads.iter().filter(|p| p.recognised || saved.for_pad(p).is_some()).collect();
        gamepads.sort_by_key(|p| p.number);

        let ports: Vec<(u8, Port, Owner)> = (1..=PORTS)
            .map(|n| {
                let port = Port::read(doc, n);
                let owner = owner(&port, record.ports.get(&n));
                (n, port, owner)
            })
            .collect();
        // A pad a kept port uses is not offered to the other port.
        let mut taken: BTreeSet<u32> = ports
            .iter()
            .filter(|(_, port, owner)| matches!(owner, Owner::Player | Owner::OtherType(_)) || !port.writable && port.headers > 0)
            .flat_map(|(_, port, _)| port.pads_used())
            .collect();

        for (n, port, owner) in &ports {
            let n = *n;
            let name = section(n);
            match owner {
                Owner::Player => {
                    let cross = port
                        .pairs
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("Cross"))
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default();
                    plan.notes.push(format!(
                        "Port {n} keeps the controls set in PenguinScreen2 (Cross = {}).",
                        if cross.is_empty() { "unbound" } else { &cross }
                    ));
                    plan.pads.push((n, format!("kept: set in PenguinScreen2 (Cross = {cross})")));
                    continue;
                }
                Owner::OtherType(t) => {
                    plan.notes.push(format!(
                        "Port {n} keeps the controller type set in PenguinScreen2 ({t}); the launcher left it alone."
                    ));
                    if t != NOT_CONNECTED_TYPE {
                        plan.pads.push((n, format!("kept: {t}, set in PenguinScreen2")));
                    }
                    continue;
                }
                Owner::Cleared => {
                    plan.notes.push(format!(
                        "Port {n} was cleared in PenguinScreen2, so the launcher left it empty."
                    ));
                    // Kept, so the next launch still knows the launcher bound
                    // it once and the player cleared it.
                    if let Some(r) = record.ports.get(&n) {
                        plan.record.ports.insert(n, r.clone());
                    }
                    continue;
                }
                Owner::Launcher | Owner::Empty => {}
            }
            if !port.writable && port.headers > 0 {
                plan.notes.push(format!(
                    "Port {n}'s settings are in {} sections, or not spelled [{name}], so the launcher left them. {BIND_BY_HAND}",
                    port.headers
                ));
                continue;
            }
            // This port's pad: its place in SDL's numbering, or the next pad no
            // other port uses.
            let target = gamepads
                .get(usize::from(n - 1))
                .copied()
                .filter(|p| !taken.contains(&p.number))
                .or_else(|| {
                    gamepads
                        .get(usize::from(n - 1))
                        .and_then(|_| gamepads.iter().copied().find(|p| !taken.contains(&p.number)))
                });
            let mut keys: Vec<(String, String)> = Vec::new();
            match target {
                Some(pad) => {
                    taken.insert(pad.number);
                    keys.push((TYPE_KEY.into(), DUALSHOCK2_TYPE.into()));
                    let table = saved.for_pad(pad);
                    let pad_keys = match table {
                        Some(t) => t.bindings(pad.number),
                        None => bindings(pad.number),
                    };
                    keys.extend(pad_keys.into_iter().map(|(k, v)| (k.to_string(), v)));
                    let whose = if table.is_some() { ", your saved controls" } else { "" };
                    plan.pads.push((n, format!("{} ({}{whose})", pad.device(), pad.name)));
                    plan.record.ports.insert(n, PortRecord { device: pad.device(), name: pad.name.clone(), keys: keys.clone() });
                }
                None => {
                    if *owner == Owner::Launcher {
                        for (k, _) in DUALSHOCK2 {
                            plan.remove.push((name.clone(), (*k).to_string()));
                        }
                    }
                    if n == 1 {
                        keys.push((TYPE_KEY.into(), DUALSHOCK2_TYPE.into()));
                    } else if *owner == Owner::Launcher {
                        keys.push((TYPE_KEY.into(), NOT_CONNECTED_TYPE.into()));
                    }
                    if !keys.is_empty() {
                        plan.record.ports.insert(n, PortRecord { keys: keys.clone(), ..Default::default() });
                    }
                }
            }
            if !keys.is_empty() {
                let entry = plan.set.entry(name.clone()).or_default();
                for (k, v) in keys {
                    entry.insert(k, v);
                }
            }
        }
        let unused: Vec<&Pad> =
            view.pads.iter().filter(|p| saved.for_pad(p).is_some() && !taken_by_launcher(&plan, p)).collect();
        for pad in unused {
            plan.notes.push(format!(
                "Your controls saved for \"{}\" were not used, because the port it would take keeps controls set in \
                 PenguinScreen2 or both ports are in use. To use them, clear that port in PenguinScreen2's controller \
                 settings.",
                pad.name
            ));
        }
        for pad in view.pads.iter().filter(|p| !p.recognised && saved.for_pad(p).is_none()) {
            plan.notes.push(format!(
                "\"{}\" ({:04x}:{:04x}) was found, but SDL has no layout for it, so the launcher cannot tell \
                 which control is which and left it unbound. {BIND_BY_HAND}",
                pad.name, pad.vendor, pad.product
            ));
        }
        if !plan.pads.iter().any(|(port, _)| *port == 1) && ports[0].2 != Owner::Cleared {
            plan.notes.push("Port 1 has no controller. Connect one and press Play again.".into());
        }
        if gamepads.len() > usize::from(PORTS) {
            plan.notes.push(format!(
                "{} controllers were found; ports 1 and 2 use the first two and the rest are not bound.",
                gamepads.len()
            ));
        }
        if gamepads.len() >= 2 || (!gamepads.is_empty() && gamepads.len() < view.pads.len()) {
            plan.notes.push(
                "With more than one device, which controller is port 1 follows the system's device order. \
                 If the wrong one is, swap them in PenguinScreen2's controller settings; the launcher keeps a swap."
                    .into(),
            );
        }
        plan
    }

    /// Whether the plan wrote `pad` into a port.
    fn taken_by_launcher(plan: &Plan, pad: &Pad) -> bool {
        plan.record.ports.values().any(|r| r.device == pad.device())
    }

    /// Apply a plan to the settings file. Returns how many keys changed.
    pub fn apply(doc: &mut IniDocument, plan: &Plan) -> usize {
        let mut changed = 0;
        for (s, k) in &plan.remove {
            if doc.remove(s, k) {
                changed += 1;
            }
        }
        let report = doc.merge(&plan.set);
        changed + report.updated.len() + report.added.len()
    }
}

#[cfg(test)]
mod ps2_tests {
    use super::ps2::*;
    use crate::devices::sdl::{Pad, Source, View};
    use crate::ini::IniDocument;

    fn pad(number: u32, name: &str, recognised: bool) -> Pad {
        Pad { number, name: name.into(), vendor: 0x045e, product: 0x028e, recognised, uniq: String::new(), event_node: None }
    }

    fn view(pads: Vec<Pad>) -> View {
        View { pads, source: Source::Kernel }
    }

    fn run(view: &View, text: &str) -> (IniDocument, Plan) {
        let mut doc = IniDocument::parse(text);
        let plan = plan(view, &doc);
        apply(&mut doc, &plan);
        (doc, plan)
    }

    /// A port the launcher bound and the player then cleared in
    /// PenguinScreen2 (no binding left, or only a deadzone) stays empty, with
    /// a sentence, launch after launch; a port the launcher never wrote that
    /// is empty is still filled.
    #[test]
    fn a_port_the_player_cleared_stays_cleared() {
        let two = view(vec![pad(0, "Xbox 360 pad", true), pad(1, "Second pad", true)]);
        let mut doc = IniDocument::parse("[UI]\nSettingsVersion = 1\n");
        let first = plan_with_record(&two, &doc, &Record::default());
        apply(&mut doc, &first);
        assert!(first.record.ports[&1].keys.iter().any(|(k, v)| k == "Cross" && v == "SDL-0/FaceSouth"));
        for cleared in [
            "[Pad1]\nType = DualShock2\n",
            "[Pad1]\nType = DualShock2\nDeadzone = 0.1\nCross = \nCircle = \n",
        ] {
            let text = doc.render();
            let start = text.find("[Pad1]").unwrap();
            let end = text[start..].find("[Pad2]").map(|e| start + e).unwrap_or(text.len());
            let edited = format!("{}{cleared}\n{}", &text[..start], &text[end..]);
            let mut after = IniDocument::parse(&edited);
            let next = plan_with_record(&two, &after, &first.record);
            apply(&mut after, &next);
            let port1 = Port::read(&after, 1);
            assert!(!port1.pairs.iter().any(|(k, v)| k == "Cross" && !v.is_empty()), "port 1 was written: {:?}", port1.pairs);
            assert!(next.notes.iter().any(|n| n == "Port 1 was cleared in PenguinScreen2, so the launcher left it empty."));
            assert!(!next.notes.iter().any(|n| n.starts_with("Port 1 has no controller")));
            assert_eq!(next.record.ports.get(&1), first.record.ports.get(&1), "kept for the next launch");
            // The launch after that still leaves it.
            let again = plan_with_record(&two, &after, &next.record);
            assert!(!again.pads.iter().any(|(n, _)| *n == 1));
            // Port 2 is still the launcher's.
            assert!(next.pads.iter().any(|(n, _)| *n == 2));
            for note in &next.notes {
                crate::player_sentence::assert_player_safe(note);
            }
        }
        // Never written by the launcher and empty: filled.
        let fresh = IniDocument::parse("[Pad1]\nType = DualShock2\nDeadzone = 0.1\n");
        let p = plan_with_record(&two, &fresh, &Record::default());
        assert!(p.pads.iter().any(|(n, _)| *n == 1));
    }

    /// The table is PenguinScreen2's automatic mapping for an SDL gamepad,
    /// key for key.
    #[test]
    fn one_pad_binds_port_1_with_penguinscreen2s_own_names() {
        let (doc, plan) = run(&view(vec![pad(0, "Xbox 360 pad", true)]), "[UI]\nSettingsVersion = 1\n");
        assert_eq!(doc.get("Pad1", "Type"), Some(DUALSHOCK2_TYPE));
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
        assert_eq!(doc.get("Pad1", "Circle"), Some("SDL-0/FaceEast"));
        assert_eq!(doc.get("Pad1", "Start"), Some("SDL-0/Start"));
        assert_eq!(doc.get("Pad1", "L2"), Some("SDL-0/+LeftTrigger"));
        assert_eq!(doc.get("Pad1", "LUp"), Some("SDL-0/-LeftY"));
        assert_eq!(doc.get("Pad1", "RRight"), Some("SDL-0/+RightX"));
        assert_eq!(doc.get("Pad2", "Cross"), None);
        assert_eq!(plan.pads, vec![(1, "SDL-0 (Xbox 360 pad)".to_string())]);
        assert!(!plan.no_controller());
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        assert_eq!(DUALSHOCK2.len(), 26);
    }

    #[test]
    fn two_pads_take_both_ports_and_the_order_is_mentioned() {
        let (doc, plan) = run(&view(vec![pad(0, "A", true), pad(1, "B", true), pad(2, "C", true)]), "");
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
        assert_eq!(doc.get("Pad2", "Cross"), Some("SDL-1/FaceSouth"));
        assert_eq!(doc.get("Pad2", "Type"), Some(DUALSHOCK2_TYPE));
        assert!(plan.notes.iter().any(|n| n.contains("3 controllers")));
        assert!(plan.notes.iter().any(|n| n.contains("device order")));
    }

    /// The negative control: a device SDL has no layout for comes up unbound,
    /// and the launcher says so by name.
    #[test]
    fn an_unrecognised_device_is_left_unbound_and_named() {
        let (doc, plan) = run(&view(vec![pad(0, "Lane Test Stick", false)]), "");
        assert_eq!(doc.get("Pad1", "Cross"), None);
        assert_eq!(doc.get("Pad1", "Type"), Some(DUALSHOCK2_TYPE));
        assert!(plan.no_controller());
        assert!(plan.notes.iter().any(|n| n.contains("\"Lane Test Stick\"") && n.contains("left it unbound")));
        assert!(plan.notes.iter().any(|n| n.starts_with("Port 1 has no controller")));
    }

    /// A plain joystick announced first holds SDL-0, so the gamepad behind it
    /// is SDL-1 and port 1 must say SDL-1.
    #[test]
    fn a_gamepad_behind_a_joystick_is_bound_by_its_own_number() {
        let (doc, _) = run(&view(vec![pad(0, "Stick", false), pad(1, "Pad", true)]), "");
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-1/FaceSouth"));
    }

    fn run_with(view: &View, text: &str, record: &Record) -> (IniDocument, Plan) {
        let mut doc = IniDocument::parse(text);
        let plan = plan_with_record(view, &doc, record);
        apply(&mut doc, &plan);
        (doc, plan)
    }

    #[test]
    fn the_launcher_moves_its_own_bindings_and_never_the_players() {
        // The launcher bound SDL-1 last time and recorded it; the pad is now
        // SDL-0: rewritten.
        let (first, wrote) = run_with(&view(vec![pad(0, "Stick", false), pad(1, "Pad", true)]), "", &Record::default());
        let own = first.render();
        assert_eq!(owner(&Port::read(&first, 1), wrote.record.ports.get(&1)), Owner::Launcher);
        let (doc, _) = run_with(&view(vec![pad(0, "Pad", true)]), &own, &wrote.record);
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));

        // The player swapped Cross and Circle in PenguinScreen2: kept, and said.
        let edited = own.replace("Cross = SDL-1/FaceSouth", "Cross = SDL-1/FaceEast");
        assert_eq!(owner(&Port::read(&IniDocument::parse(&edited), 1), wrote.record.ports.get(&1)), Owner::Player);
        let (doc, plan) = run_with(&view(vec![pad(0, "Pad", true)]), &edited, &wrote.record);
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-1/FaceEast"));
        assert!(plan.notes.iter().any(|n| n.starts_with("Port 1 keeps")));
        assert!(!plan.record.ports.contains_key(&1), "a kept port leaves the record");

        // The same table with no record is the player's too.
        assert_eq!(owner(&Port::read(&first, 1), None), Owner::Player);
        // A keyboard binding is the player's.
        assert_eq!(owner(&Port::read(&IniDocument::parse("[Pad1]\nCross = Keyboard/X\n"), 1), None), Owner::Player);
    }

    /// When the second pad goes away, the launcher takes back only what it
    /// wrote, and port 2 is unplugged again; when it comes back, port 2 is
    /// bound again.
    #[test]
    fn a_pad_that_left_is_unbound_again() {
        let (two, p) = run_with(&view(vec![pad(0, "A", true), pad(1, "B", true)]), "", &Record::default());
        let (doc, plan) = run_with(&view(vec![pad(0, "A", true)]), &two.render(), &p.record);
        assert_eq!(doc.get("Pad2", "Cross"), None);
        assert_eq!(doc.get("Pad2", "Type"), Some(NOT_CONNECTED_TYPE));
        assert_eq!(doc.get("Pad1", "Cross"), Some("SDL-0/FaceSouth"));
        assert_eq!(plan.pads.len(), 1);
        let (back, _) = run_with(&view(vec![pad(0, "A", true), pad(1, "B", true)]), &doc.render(), &plan.record);
        assert_eq!(back.get("Pad2", "Type"), Some(DUALSHOCK2_TYPE));
        assert_eq!(back.get("Pad2", "Cross"), Some("SDL-1/FaceSouth"));
    }

    #[test]
    fn an_unsupported_system_says_why_and_binds_nothing() {
        let v = View { pads: vec![], source: Source::Unsupported("not on this system".into()) };
        let (doc, plan) = run(&v, "");
        assert_eq!(doc.get("Pad1", "Cross"), None);
        assert!(plan.notes[0].contains("not on this system"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_recognized_from_their_names() {
        for (name, expected) in [
            ("DualSense Wireless Controller", DeviceFamily::PlayStation),
            ("Sony DualShock 4", DeviceFamily::PlayStation),
            ("Xbox Series X Controller", DeviceFamily::Xbox),
            ("Nintendo Switch Pro Controller", DeviceFamily::Nintendo),
            ("Steam Deck Built-in Controller", DeviceFamily::SteamDeck),
            ("Mayflash GameCube Adapter", DeviceFamily::GameCubeAdapter),
            ("Some Unknown Pad", DeviceFamily::Generic),
        ] {
            assert_eq!(DeviceFamily::from_name(name), expected, "{name}");
        }
    }

    #[test]
    fn an_unrecognized_device_is_generic() {
        let f = DeviceFamily::from_name("Brand New Pad 9000");
        assert_eq!(f, DeviceFamily::Generic);
        assert_eq!(f.label(), "Controller");
    }
}
