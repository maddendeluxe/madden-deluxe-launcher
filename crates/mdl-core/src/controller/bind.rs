//! Press-to-bind for PenguinScreen2, and the tables it saves per device.
//!
//! The player presses each DualShock 2 control in turn on their own pad. The
//! launcher reads the presses through SDL itself ([`crate::sdl_input`]): the
//! SDL release PenguinScreen2 uses, with its hints and its controller
//! database, the device opened as `SDLInputSource::OpenDevice` opens it. Each
//! press arrives as the event PenguinScreen2's handlers act on, so the binding
//! written is the one PenguinScreen2 resolves for that press:
//!
//! - a gamepad button or axis: its gamepad name (`FaceSouth`, `-LeftY`,
//!   `+LeftTrigger`, ...), from whatever mapping SDL chose (its database, the
//!   player's database, or its Linux default);
//! - a joystick button or axis the gamepad mapping does not use, or any on a
//!   plain joystick: `JoyButton<k>`, `+JoyAxis<k>` / `-JoyAxis<k>`, with SDL's
//!   own `k` (PenguinScreen2 drops a raw control the mapping uses, and so does
//!   the reader);
//! - a hat on a plain joystick: `Hat<h><North|East|South|West>` (PenguinScreen2
//!   reads no hat on a gamepad).
//!
//! Nothing here knows an event code: the reader turns SDL's events into
//! [`Signal`]s and the wizard only decides which signal is the press.
//!
//! The table is saved per device ([`Saved`], `launcher-bindings.json` beside
//! `PenguinScreen2.ini`) under [`Pad::identity`]: vendor and product, SDL's
//! joystick name and the kernel's unique id, never the SDL number, which
//! changes with plug order. A binding is saved without its `SDL-<n>/`; the
//! launch writes the pad's number of that day in front of it.
//!
//! The launcher writes a saved table only into a port that is empty or still
//! holds exactly what the launcher wrote there last (the record in
//! [`super::ps2::RECORD_FILE`]); a port the player set in PenguinScreen2, or
//! cleared there, is never written (see [`super::ps2::plan_with_saved`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::devices::sdl::Pad;

/// The save file, beside `PenguinScreen2.ini` (PenguinScreen2 reads `.ini`
/// files only).
pub const SAVED_FILE: &str = "launcher-bindings.json";

/// One thing PenguinScreen2 would act on, as SDL reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// A button, by the name PenguinScreen2 binds (`FaceSouth`, `JoyButton3`).
    Button { control: String, down: bool },
    /// An axis, by name without its sign (`LeftY`, `JoyAxis2`): its value now
    /// and where it rested, both on SDL's -32768..32767 scale.
    Axis { control: String, value: i16, rest: i16 },
    /// A plain joystick's hat: its index and SDL's direction bits (1 up,
    /// 2 right, 4 down, 8 left; 0 centred).
    Hat { hat: u8, value: u8 },
}

/// Where presses come from: SDL, or a list in a test.
pub trait SignalSource {
    /// The next signal, or `None` when none came within `timeout`.
    fn next_signal(&mut self, timeout: Duration) -> std::io::Result<Option<Signal>>;
}

/// A source that plays back a fixed list, then times out.
#[derive(Debug, Clone, Default)]
pub struct FakeSource {
    pub signals: VecDeque<Signal>,
}

impl FakeSource {
    pub fn new(signals: impl IntoIterator<Item = Signal>) -> Self {
        FakeSource { signals: signals.into_iter().collect() }
    }
}

impl SignalSource for FakeSource {
    fn next_signal(&mut self, _timeout: Duration) -> std::io::Result<Option<Signal>> {
        Ok(self.signals.pop_front())
    }
}

/// `PenguinScreen2`'s hat direction names, in SDL's bit order.
const HAT_DIRECTIONS: [&str; 4] = ["North", "East", "South", "West"];

/// An axis is pressed at half its travel (where PenguinScreen2's half-axis
/// binding is half on), and back at rest under an eighth.
const AXIS_PRESS: i32 = 16384;
const AXIS_REST: i32 = 8192;

/// Turns signals into presses. A press starts when a control leaves rest (a
/// button going down, an axis past half its travel from rest, a hat leaving
/// centre) and ends when every control that moved is back at rest; only then
/// is it taken. Of the controls that moved in one press, a gamepad name wins
/// over a raw `JoyButton`/`JoyAxis` one (a trigger that SDL reports as an
/// unmapped button and a mapped axis binds the axis, which carries pressure),
/// otherwise the first. So one press is never taken twice.
#[derive(Debug, Clone, Default)]
pub struct Detector {
    held: BTreeSet<String>,
    moved: Vec<String>,
}

/// Whether a binding is a raw joystick one rather than a gamepad name.
fn is_raw(binding: &str) -> bool {
    let b = binding.trim_start_matches(['+', '-']);
    b.starts_with("JoyButton") || b.starts_with("JoyAxis") || b.starts_with("Hat")
}

impl Detector {
    /// The binding (without `SDL-<n>/`) of the press this signal ends, if any.
    pub fn feed(&mut self, s: &Signal) -> Option<String> {
        match s {
            Signal::Button { control, down } => {
                if *down {
                    if self.held.insert(control.clone()) {
                        self.moved.push(control.clone());
                    }
                    return None;
                }
                self.held.remove(control);
            }
            Signal::Axis { control, value, rest } => {
                let id = format!("axis {control}");
                let (value, travel) = (i32::from(*value), i32::from(*value) - i32::from(*rest));
                if travel.abs() >= AXIS_REST {
                    // Past half travel, on the side PenguinScreen2's `+`/`-`
                    // half-axis reads.
                    if travel.abs() >= AXIS_PRESS && value.abs() >= AXIS_PRESS && (value > 0) == (travel > 0) {
                        if self.held.insert(id) {
                            self.moved.push(format!("{}{control}", if value > 0 { '+' } else { '-' }));
                        }
                    }
                    return None;
                }
                self.held.remove(&id);
            }
            Signal::Hat { hat, value } => {
                let id = format!("hat {hat}");
                if *value != 0 {
                    if self.held.insert(id) {
                        let dir = value.trailing_zeros() as usize;
                        self.moved.push(format!("Hat{hat}{}", HAT_DIRECTIONS.get(dir)?));
                    }
                    return None;
                }
                self.held.remove(&id);
            }
        }
        if !self.held.is_empty() || self.moved.is_empty() {
            return None;
        }
        let moved = std::mem::take(&mut self.moved);
        moved.iter().find(|b| !is_raw(b)).or_else(|| moved.first()).cloned()
    }
}

/// The DualShock 2 controls the player presses, in order, with what the
/// prompt calls them. The two motors are not pressed; a saved table keeps
/// PenguinScreen2's own motor bindings.
pub const PROMPTS: &[(&str, &str)] = &[
    ("Cross", "Cross"),
    ("Circle", "Circle"),
    ("Square", "Square"),
    ("Triangle", "Triangle"),
    ("Up", "D-pad up"),
    ("Down", "D-pad down"),
    ("Left", "D-pad left"),
    ("Right", "D-pad right"),
    ("Start", "Start"),
    ("Select", "Select"),
    ("L1", "L1"),
    ("R1", "R1"),
    ("L2", "L2"),
    ("R2", "R2"),
    ("L3", "L3 (press the left stick in)"),
    ("R3", "R3 (press the right stick in)"),
    ("LUp", "Left stick up"),
    ("LDown", "Left stick down"),
    ("LLeft", "Left stick left"),
    ("LRight", "Left stick right"),
    ("RUp", "Right stick up"),
    ("RDown", "Right stick down"),
    ("RLeft", "Right stick left"),
    ("RRight", "Right stick right"),
];

/// A finished table for one device: every DualShock 2 key with its binding
/// (without `SDL-<n>/`; empty when the player skipped it).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTable {
    /// The pad's name, for a person reading the file.
    #[serde(default)]
    pub name: String,
    /// Whether SDL opened it as a gamepad when it was bound. The table is
    /// used only while that still holds.
    pub gamepad: bool,
    pub keys: Vec<(String, String)>,
}

impl SavedTable {
    /// The table's bindings for the pad numbered `number` today, for every
    /// DualShock 2 key PenguinScreen2 has, in the launcher's order.
    pub fn bindings(&self, number: u32) -> Vec<(&'static str, String)> {
        super::ps2::DUALSHOCK2
            .iter()
            .map(|&(key, default)| {
                let saved = self.keys.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| v.as_str());
                let control = match saved {
                    Some(v) => v,
                    None if key.ends_with("Motor") => default,
                    None => "",
                };
                (key, if control.is_empty() { String::new() } else { format!("SDL-{number}/{control}") })
            })
            .collect()
    }
}

/// Every saved table, by [`Pad::identity`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub devices: BTreeMap<String, SavedTable>,
}

impl Saved {
    /// The tables beside a settings file. A missing or unreadable file holds
    /// none.
    pub fn load(path: &Path) -> Saved {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text + "\n")?;
        std::fs::rename(&tmp, path)
    }

    /// This pad's table, if it has one that fits how SDL sees it today.
    pub fn for_pad(&self, pad: &Pad) -> Option<&SavedTable> {
        self.devices.get(&pad.identity()).filter(|t| t.gamepad == pad.recognised)
    }

    pub fn remember(&mut self, pad: &Pad, mut table: SavedTable) {
        table.name = pad.name.clone();
        table.gamepad = pad.recognised;
        self.devices.insert(pad.identity(), table);
    }
}

/// What one signal did to the wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The control was bound; the next prompt follows.
    Took { key: &'static str, binding: String },
    /// The press was not used; the same prompt stays.
    Refused { key: &'static str, why: String },
}

/// The press-to-bind wizard for one device: one DualShock 2 control at a
/// time, [`PROMPTS`] order.
#[derive(Debug, Clone)]
pub struct Wizard {
    gamepad: bool,
    detector: Detector,
    at: usize,
    keys: Vec<(String, String)>,
    used: BTreeMap<String, &'static str>,
}

impl Wizard {
    /// `gamepad`: whether SDL opened the device as a gamepad ([`Pad::recognised`]).
    pub fn new(gamepad: bool) -> Self {
        Wizard { gamepad, detector: Detector::default(), at: 0, keys: Vec::new(), used: BTreeMap::new() }
    }

    /// The control to press now: its DualShock 2 key and what to call it.
    pub fn current(&self) -> Option<(&'static str, &'static str)> {
        PROMPTS.get(self.at).copied()
    }

    pub fn done(&self) -> bool {
        self.at >= PROMPTS.len()
    }

    /// Leave the current control unbound.
    pub fn skip(&mut self) {
        if let Some((key, _)) = self.current() {
            self.keys.push((key.to_string(), String::new()));
            self.at += 1;
        }
    }

    pub fn feed(&mut self, signal: &Signal) -> Option<Step> {
        let (key, _) = self.current()?;
        let binding = self.detector.feed(signal)?;
        if let Some(other) = self.used.get(&binding) {
            return Some(Step::Refused { key, why: format!("That control is already {other}. Press another one.") });
        }
        let label = PROMPTS[self.at].1;
        self.used.insert(binding.clone(), label);
        self.keys.push((key.to_string(), binding.clone()));
        self.at += 1;
        Some(Step::Took { key, binding })
    }

    /// The table, with every control not yet pressed left unbound.
    pub fn finish(mut self) -> SavedTable {
        while !self.done() {
            self.skip();
        }
        SavedTable { name: String::new(), gamepad: self.gamepad, keys: self.keys }
    }
}

/// Run the wizard on a source: `say` gets each prompt and each refusal;
/// a control with no press within `per_control` is left unbound.
pub fn run(
    source: &mut dyn SignalSource,
    gamepad: bool,
    per_control: Duration,
    say: &mut dyn FnMut(&str),
) -> std::io::Result<SavedTable> {
    let mut wizard = Wizard::new(gamepad);
    while let Some((_, label)) = wizard.current() {
        say(&format!("Press {label}."));
        let deadline = std::time::Instant::now() + per_control;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let Some(signal) = source.next_signal(left)? else {
                say(&format!("{label} was left unbound."));
                wizard.skip();
                break;
            };
            match wizard.feed(&signal) {
                Some(Step::Took { .. }) => break,
                Some(Step::Refused { why, .. }) => say(&why),
                None => {}
            }
            if std::time::Instant::now() >= deadline {
                say(&format!("{label} was left unbound."));
                wizard.skip();
                break;
            }
        }
    }
    Ok(wizard.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(control: &str, down: bool) -> Signal {
        Signal::Button { control: control.into(), down }
    }
    fn axis(control: &str, value: i16) -> Signal {
        Signal::Axis { control: control.into(), value, rest: 0 }
    }
    fn hat(value: u8) -> Signal {
        Signal::Hat { hat: 0, value }
    }

    /// Press and release, as the wizard sees one control.
    fn tap(w: &mut Wizard, down: Signal, up: Signal) -> Option<Step> {
        assert_eq!(w.feed(&down), None, "nothing is taken before the release");
        w.feed(&up)
    }

    /// The name SDL reports is the binding: the wizard adds only the sign of
    /// an axis and a hat's direction, and takes a press when it is released.
    #[test]
    fn signals_become_the_bindings_penguinscreen2_reads() {
        let mut w = Wizard::new(true);
        assert_eq!(
            tap(&mut w, button("FaceEast", true), button("FaceEast", false)),
            Some(Step::Took { key: "Cross", binding: "FaceEast".into() })
        );
        // The same control again is refused and the prompt stays.
        assert!(matches!(tap(&mut w, button("FaceEast", true), button("FaceEast", false)), Some(Step::Refused { key: "Circle", .. })));
        // A raw button the mapping does not use.
        assert_eq!(
            tap(&mut w, button("JoyButton11", true), button("JoyButton11", false)),
            Some(Step::Took { key: "Circle", binding: "JoyButton11".into() })
        );
        // An axis under half travel is not a press; past it, its sign.
        assert_eq!(w.feed(&axis("RightX", 12000)), None);
        assert_eq!(w.feed(&axis("RightX", 0)), None, "never past half travel: nothing taken");
        assert_eq!(
            tap(&mut w, axis("RightX", -30000), axis("RightX", 0)),
            Some(Step::Took { key: "Square", binding: "-RightX".into() })
        );
        assert_eq!(
            tap(&mut w, axis("LeftTrigger", 32767), axis("LeftTrigger", 0)),
            Some(Step::Took { key: "Triangle", binding: "+LeftTrigger".into() })
        );
        assert_eq!(tap(&mut w, hat(1), hat(0)), Some(Step::Took { key: "Up", binding: "Hat0North".into() }));
        assert_eq!(tap(&mut w, hat(8), hat(0)), Some(Step::Took { key: "Down", binding: "Hat0West".into() }));
        let table = w.finish();
        assert_eq!(table.keys.len(), PROMPTS.len());
        assert!(table.gamepad);
    }

    /// A throttle resting at one end: its travel counts from rest, and the
    /// binding is the half PenguinScreen2 reads at the far end.
    #[test]
    fn an_axis_resting_at_one_end_binds_its_far_half() {
        let mut w = Wizard::new(false);
        let at = |value| Signal::Axis { control: "JoyAxis3".into(), value, rest: -32768 };
        assert_eq!(w.feed(&at(-32768)), None);
        assert_eq!(w.feed(&at(0)), None, "half its travel, but PenguinScreen2's + half is still off");
        assert_eq!(w.feed(&at(30000)), None);
        assert_eq!(w.feed(&at(-32768)), Some(Step::Took { key: "Cross", binding: "+JoyAxis3".into() }));
    }

    /// One press that moves a raw control and a gamepad control (a trigger
    /// SDL reports as an unmapped button and a mapped axis) binds the gamepad
    /// one; two raw controls bind the first. Nothing is taken while any
    /// control of the press is still held.
    #[test]
    fn one_press_binds_once_and_prefers_the_gamepad_name() {
        let mut w = Wizard::new(true);
        assert_eq!(w.feed(&button("JoyButton6", true)), None);
        assert_eq!(w.feed(&axis("LeftTrigger", 32767)), None);
        assert_eq!(w.feed(&axis("LeftTrigger", 0)), None, "the button is still held");
        assert_eq!(w.feed(&button("JoyButton6", false)), Some(Step::Took { key: "Cross", binding: "+LeftTrigger".into() }));
        let mut w = Wizard::new(false);
        w.feed(&button("JoyButton2", true));
        w.feed(&button("JoyButton5", true));
        w.feed(&button("JoyButton2", false));
        assert_eq!(w.feed(&button("JoyButton5", false)), Some(Step::Took { key: "Cross", binding: "JoyButton2".into() }));
    }

    #[test]
    fn run_leaves_a_control_without_a_press_unbound() {
        let mut src = FakeSource::new([button("JoyButton0", true), button("JoyButton0", false)]);
        // (taken on the release, the second signal)
        let mut said = Vec::new();
        let table = run(&mut src, false, Duration::from_millis(1), &mut |s| said.push(s.to_string())).unwrap();
        assert_eq!(table.keys[0], ("Cross".to_string(), "JoyButton0".to_string()));
        assert_eq!(table.keys[1], ("Circle".to_string(), String::new()));
        assert_eq!(said[0], "Press Cross.");
        assert!(said.iter().any(|s| s == "Circle was left unbound."));
        for s in &said {
            crate::player_sentence::assert_player_safe(s);
        }
    }

    fn pad(number: u32, recognised: bool, uniq: &str) -> Pad {
        Pad {
            number,
            name: "Lane Test Stick".into(),
            vendor: 0x1234,
            product: 0x5678,
            recognised,
            uniq: uniq.into(),
            event_node: Some(format!("event{}", 20 + number)),
        }
    }

    /// The table is found again by the same pad under another event and SDL
    /// number, not by an identical pad with another unique id, and not when
    /// SDL now sees the pad as a gamepad.
    #[test]
    fn a_saved_table_follows_the_device_not_its_number() {
        let mut saved = Saved::default();
        let table = SavedTable { keys: vec![("Cross".into(), "JoyButton2".into())], ..Default::default() };
        saved.remember(&pad(0, false, "aa:bb"), table);
        let later = pad(3, false, "aa:bb");
        let t = saved.for_pad(&later).expect("the same pad, renumbered");
        let b = t.bindings(later.number);
        assert!(b.contains(&("Cross", "SDL-3/JoyButton2".to_string())));
        assert!(b.contains(&("Circle", String::new())));
        assert!(b.contains(&("LargeMotor", "SDL-3/LargeMotor".to_string())));
        assert_eq!(b.len(), crate::controller::ps2::DUALSHOCK2.len());
        assert!(saved.for_pad(&pad(0, false, "cc:dd")).is_none());
        assert!(saved.for_pad(&pad(0, true, "aa:bb")).is_none());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SAVED_FILE);
        saved.save(&path).unwrap();
        assert_eq!(Saved::load(&path), saved);
    }
}
