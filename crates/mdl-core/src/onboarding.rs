//! First run, as a state machine with its progress on disk.
//!
//! # Why this is a state machine and not a counter
//!
//! The obvious shape for a setup flow is an integer: which screen are we on.
//! That shape has three failures this module exists to prevent.
//!
//! **It restarts.** A player who closes the launcher partway comes back to
//! screen one and answers everything again. First run promises to pick up
//! where it left off if the launcher is closed, and a counter that lives only
//! in memory cannot keep that promise.
//!
//! **It redoes work that has already happened.** Preparation writes files
//! outside the journal. Re-running it is not merely slow: going *back* into it
//! after it has run would record answers that disk already contradicts.
//!
//! **It gets shown twice.** What a player answered depends on the machine: a
//! controller is attached or it is not. Deriving "is onboarding done" from
//! live facts means unplugging a pad drags a settled player back through first
//! run. So
//! completion is *latched*: one terminal entry in the journal, written once,
//! never recomputed from the environment. See [`Onboarding::finish`].
//!
//! # The stages, and where they come from
//!
//! The PenguinScreen2 first run: welcome, the
//! program, the stock disc, the BIOS folder, optional memory cards, the
//! controller, updates, preparation and Ready. A journal line naming a stage
//! this first run no longer has is named and skipped (see [`Progress::read`]).
//!
//! # The step count is counted, not written down
//!
//! [`Onboarding::plan`] counts the stages that actually exist and apply to this
//! machine. A hardcoded total would drift the moment a stage was added or
//! removed.
//!
//! # No user-facing strings for stages
//!
//! This module ships no screen titles. Five of the eight stages have no
//! wireframed heading, so any title here would be invented interface text that
//! looks specified. The front end owns every string a player reads. The
//! exceptions are [`Refusal::message`], which follows `session.rs` in owning
//! its own explanations, and [`PrepTask::label`], where the five task names are
//! quoted from a locked ruling rather than written here.
//!
//! # Ordering of writes
//!
//! Every mutation appends one line and flushes it before the in-memory view is
//! updated, so the view never claims more than disk holds. A stage that writes
//! files gets two entries, [`Event::Reached`] before the work and
//! [`Event::Satisfied`] after, following the same reasoning as
//! `supervisor.rs`: the before-marker is what makes "interrupted halfway"
//! distinguishable from "never started". Without it, the two look identical and
//! the only safe behavior would be to redo the work.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::controller::DeviceFamily;
use crate::platform::{DataDir, Error, Platform, Result};
use crate::supervisor::{Clock, SystemClock};

/// The shape of the flow this binary knows how to run.
///
/// Recorded with the completion latch so a later launcher can see which flow a
/// player finished. It is deliberately *not* consulted by
/// [`Progress::is_complete`]: a finished onboarding stays finished even when
/// this constant moves. Re-running first run to collect one new answer would
/// re-run preparation, so a future stage has to be asked
/// as its own targeted prompt, not by rewinding the whole flow.
pub const FLOW_VERSION: u32 = 3;

/// The journal filename, under [`DataDir::Config`]. Named here so nothing else
/// guesses it.
const JOURNAL: &str = "onboarding.jsonl";

// ---------------------------------------------------------------------------
// Stages
// ---------------------------------------------------------------------------

/// One stage of first run.
///
/// The serialized name is the on-disk key. [`Stage::slug`] returns the same
/// string and a test pins them together, so renaming a variant fails loudly
/// instead of silently orphaning every journal already written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// What first run will ask for.
    Welcome,
    /// PenguinScreen2 games only: which PenguinScreen2 program runs the
    /// game. Until the launcher downloads PenguinScreen2 itself, the player
    /// points at the AppImage they have.
    Emulator,
    /// PenguinScreen2 games only: the player's stock disc, checked against
    /// the update chain, and the Deluxe version built from it into its own
    /// file. The stock disc is only read.
    StockDisc,
    /// PenguinScreen2 games only: the folder holding the player's own
    /// PlayStation 2 BIOS. Only read: preparation copies the BIOS file into
    /// the launcher's own folder (`first_run_ps2::copy_bios`).
    BiosFolder,
    /// PenguinScreen2 games only, and optional: copy the player's existing
    /// memory cards into the launcher's folder. Nothing already there is
    /// replaced.
    MemoryCards,
    /// The player's controller, tested by pressing its buttons.
    ControllerSetup,
    /// Whether the launcher may update itself and the game on its own.
    ///
    /// In first run because it is a question about consent rather than
    /// configuration, and because the honest moment to ask is before the
    /// launcher has ever done it. A player who wants to be asked should be
    /// asked rather than discovering the behaviour afterwards.
    Updates,
    /// Writes the emulator's settings into the data root.
    Preparation,
    /// Ready. Closed by
    /// [`Onboarding::finish`], not by [`Onboarding::satisfy`].
    Completion,
}

impl Stage {
    /// Every stage, in flow order.
    pub const ALL: &'static [Stage] = &[
        Stage::Welcome,
        Stage::Emulator,
        Stage::StockDisc,
        Stage::BiosFolder,
        Stage::MemoryCards,
        Stage::ControllerSetup,
        Stage::Updates,
        Stage::Preparation,
        Stage::Completion,
    ];

    /// The stable on-disk key.
    pub fn slug(self) -> &'static str {
        match self {
            Stage::Welcome => "welcome",
            Stage::Emulator => "emulator",
            Stage::StockDisc => "stock_disc",
            Stage::BiosFolder => "bios_folder",
            Stage::MemoryCards => "memory_cards",
            Stage::Updates => "updates",
            Stage::ControllerSetup => "controller_setup",
            Stage::Preparation => "preparation",
            Stage::Completion => "completion",
        }
    }

    /// Whether this stage's effects live outside the journal.
    ///
    /// One does: preparation writes the emulator's settings. Once it has run,
    /// re-entering it either repeats work the player already waited for, or
    /// records an answer that disk already contradicts. That is refused rather
    /// than merely avoided.
    pub fn is_irreversible(self) -> bool {
        matches!(self, Stage::Preparation)
    }

    /// Whether B may leave this stage backwards: only when the step is safely
    /// reversible.
    pub fn allows_back(self) -> bool {
        !matches!(
            self,
            // Nothing before it.
            Stage::Welcome
                // Work in progress, and work already done.
                | Stage::Preparation
                // Backing out of Ready would re-enter preparation.
                | Stage::Completion
        )
    }

    /// Whether the stage can be answered with a decline.
    pub fn skip_rule(self) -> SkipRule {
        match self {
            Stage::ControllerSetup => SkipRule::Declinable {
                because: "a player with nothing plugged in must not be trapped in \
                          first run. The refusal is recorded so the launcher can \
                          say there is no pad instead of starting the game into \
                          nothing",
            },
            Stage::Updates => SkipRule::Required {
                because: "an update is something done TO a player's machine, so \
                          the answer has to be theirs. Skipping would mean \
                          picking one for them and never saying so, and the \
                          whole point of asking is that they know",
            },
            Stage::Welcome => SkipRule::Required {
                because: "it is the entry point, and it carries the time estimate",
            },
            Stage::Emulator => SkipRule::Required {
                because: "nothing can start the game without PenguinScreen2",
            },
            Stage::StockDisc => SkipRule::Required {
                because: "every Deluxe version is built from the player's own \
                          stock disc, and there is no other way to get one",
            },
            Stage::BiosFolder => SkipRule::Required {
                because: "PenguinScreen2 cannot start a game without the \
                          player's own BIOS, and the launcher never ships one",
            },
            Stage::MemoryCards => SkipRule::Declinable {
                because: "a new player has no cards to bring, and starting with \
                          empty cards is a real answer",
            },
            Stage::Preparation => SkipRule::Required {
                because: "nothing is playable until it has run",
            },
            Stage::Completion => SkipRule::Required {
                because: "the player is shown what was decided before it is latched",
            },
        }
    }

    /// Whether this evidence belongs to this stage.
    ///
    /// Checked on every write. A [`Satisfaction::BiosFolder`] filed against
    /// [`Stage::ControllerSetup`] would make the summary claim a pad was tested
    /// when none was, and the Ready screen would print it.
    pub fn accepts(self, how: &Satisfaction) -> bool {
        match self {
            Stage::Welcome => matches!(how, Satisfaction::Acknowledged),
            Stage::Emulator => matches!(how, Satisfaction::EmulatorChosen { .. }),
            Stage::StockDisc => matches!(how, Satisfaction::DeluxeBuilt { .. }),
            Stage::BiosFolder => matches!(how, Satisfaction::BiosFolder { .. }),
            Stage::MemoryCards => matches!(
                how,
                Satisfaction::CardsCopied { .. } | Satisfaction::CardsDeclined
            ),
            Stage::ControllerSetup => matches!(
                how,
                Satisfaction::Controller { .. } | Satisfaction::NoController { .. }
            ),
            Stage::Updates => matches!(how, Satisfaction::Updates { .. }),
            Stage::Preparation => matches!(how, Satisfaction::Prepared),
            // Closed by finish(), never by satisfy(). Two ways to end
            // onboarding is how one of them stops being maintained.
            Stage::Completion => false,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|stage| *stage == self).expect("stage belongs to flow")
    }
}

/// Whether a stage can be answered with a decline, and why that is the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipRule {
    /// Onboarding cannot be latched complete without an answer.
    Required { because: &'static str },
    /// Declining is itself an answer, and it is recorded as one.
    Declinable { because: &'static str },
}

impl SkipRule {
    pub fn because(self) -> &'static str {
        match self {
            SkipRule::Required { because } | SkipRule::Declinable { because } => because,
        }
    }

    pub fn is_declinable(self) -> bool {
        matches!(self, SkipRule::Declinable { .. })
    }
}

// ---------------------------------------------------------------------------
// Preparation tasks
// ---------------------------------------------------------------------------

/// One named task in the preparation list.
///
/// Recorded individually so a resumed run does not repeat a copy the player
/// already waited through. That is a time saving rather than a safety property:
/// both are safe to repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrepTask {
    /// Write the emulator configuration from the answers given.
    WriteConfig,
    /// Read it back and confirm it is there.
    CheckEverything,
}

impl PrepTask {
    /// The tasks, in order.
    pub const ALL: &'static [PrepTask] = &[PrepTask::WriteConfig, PrepTask::CheckEverything];

    /// The stable on-disk key.
    pub fn slug(self) -> &'static str {
        match self {
            PrepTask::WriteConfig => "write_config",
            PrepTask::CheckEverything => "check_everything",
        }
    }

    /// The task name a player reads on the preparation step.
    pub fn label(self) -> &'static str {
        match self {
            PrepTask::WriteConfig => "Save your controller and graphics settings",
            PrepTask::CheckEverything => "Check the settings are in place",
        }
    }
}

// ---------------------------------------------------------------------------
// Evidence
// ---------------------------------------------------------------------------

/// What satisfied a stage.
///
/// Every field that could be absent is [`Option`], and absent means nobody
/// measured it. Carrying a default here would put an invented number on the
/// Ready screen looking measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Satisfaction {
    /// The player read the screen and moved on. Nothing was decided.
    Acknowledged,
    /// A pad the player tested themselves. `device` is the emulator's own
    /// `source/id/name` string from [`crate::devices`], not a friendly name: a
    /// friendly name written into the emulator's pad settings parses fine and
    /// binds nothing.
    Controller {
        device: String,
        family: DeviceFamily,
        port: u8,
    },
    /// No pad, and why. Recorded rather than left blank, so the launcher can
    /// say so instead of starting the game into nothing.
    NoController { because: String },
    /// Whether the launcher may fetch and apply updates by itself.
    ///
    /// `false` does not mean never: a release marked required is still
    /// applied, because an out of date client cannot play online and a
    /// launcher that lets someone sit on a broken version out of politeness
    /// is not being kind. What it means is that ordinary updates wait to be
    /// asked for.
    Updates { automatic: bool },
    /// Every preparation task finished.
    Prepared,
    /// The PenguinScreen2 program the player chose.
    EmulatorChosen { path: PathBuf },
    /// A Deluxe version was built from the stock disc (or an existing,
    /// matching version file was reused). `sha256` is the built image's,
    /// checked against the update chain.
    DeluxeBuilt {
        stock: PathBuf,
        version: String,
        image: PathBuf,
        sha256: String,
    },
    /// The player's own BIOS folder, absolute.
    BiosFolder { folder: PathBuf },
    /// Memory cards copied from `from`. `kept` names cards already in the
    /// launcher's folder, which were left as they were; `not_copied` names
    /// the ones that were not, each with why (absent in journals written
    /// before it existed).
    CardsCopied {
        from: PathBuf,
        copied: Vec<String>,
        kept: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        not_copied: Vec<String>,
    },
    /// The player brings no memory cards.
    CardsDeclined,
}

// ---------------------------------------------------------------------------
// The journal
// ---------------------------------------------------------------------------

/// One line of the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub at_ms: u64,
    pub event: Event,
}

/// What happened, as it is written to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The player is looking at this stage. For an irreversible stage this is
    /// the before-marker: written before any file is touched, so an interrupted
    /// run can tell "may have partly happened" from "never started".
    Reached { stage: Stage },
    /// The stage's requirement is met, and this is what met it.
    Satisfied { stage: Stage, how: Satisfaction },
    /// One preparation task finished.
    TaskDone { task: PrepTask },
    /// Onboarding is over. Terminal. Nothing is appended after this.
    Completed { flow_version: u32 },
}

/// The journal, and the view derived from it.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    entries: Vec<Entry>,
    truncated: bool,
    /// Stages from an older flow, each named once, in the order they were first
    /// found.
    ///
    /// An entry that parses as JSON but names a stage this build does not have.
    /// Not damage: the flow changed. Reported so a caller can say the setup was
    /// carried forward rather than pretend nothing was dropped.
    superseded: Vec<String>,
}

impl Progress {
    /// Read the journal, or an empty one if there is no file.
    ///
    /// Reading stops at the first line that will not parse, and
    /// [`Progress::is_truncated`] is set. That is a deliberate trade, and it
    /// differs from `supervisor.rs`, which skips bad lines and carries on.
    /// Skipping is right for a play-history log, where a lost line costs one row
    /// on a stats page. Here a skipped line could be the record of a copy that
    /// already happened, and carrying on past it would let the flow redo it.
    /// Stopping short instead makes the state provably incomplete, and
    /// [`Onboarding::next`] then routes every irreversible stage to
    /// [`Next::Reconcile`] rather than re-running it.
    ///
    /// The alternative, refusing to open at all, was rejected: a corrupt
    /// progress file would make the launcher unusable, and nothing here is worth
    /// that.
    pub fn read(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?;

        let mut entries = Vec::new();
        let mut truncated = false;
        let mut superseded = Vec::new();
        for line in raw.lines() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Entry>(line) {
                Ok(e) => entries.push(e),
                Err(_) => {
                    // Two failures that look identical here and mean opposite
                    // things. Collapsing them told a player their setup was
                    // damaged when the flow had merely changed under them,
                    // which will happen on every build that adds or drops a
                    // stage.
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
                        // Valid JSON this build cannot interpret: an entry from
                        // an older flow, naming a stage or an answer that no
                        // longer exists. Named and skipped, never read as
                        // corruption, and reading CONTINUES: the lines after it
                        // are as real as the ones before. A stage is named
                        // once: an older flow wrote "reached" and "satisfied"
                        // lines for the same stage.
                        let stage = value
                            .get("event")
                            .and_then(|e| e.get("stage"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("an unnamed stage")
                            .to_string();
                        if !superseded.contains(&stage) {
                            superseded.push(stage);
                        }
                        continue;
                    }
                    // Not JSON at all, so a half-written line. Everything after
                    // it is unreadable by definition, and what the journal does
                    // not say from here on proves nothing.
                    truncated = true;
                    break;
                }
            }
        }
        Ok(Self {
            entries,
            truncated,
            superseded,
        })
    }

    /// Every entry, oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether reading stopped early, which makes this view untrustworthy about
    /// anything it does not contain.
    /// Stages recorded by an older flow and skipped, named.
    ///
    /// Empty is the normal case. Non-empty means first run changed since this
    /// machine last ran it, and those answers no longer apply to anything.
    pub fn superseded(&self) -> &[String] {
        &self.superseded
    }

    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// What satisfied a stage, if anything. The most recent answer wins, so a
    /// player who goes back and changes a reversible answer gets the new one.
    pub fn satisfaction(&self, stage: Stage) -> Option<&Satisfaction> {
        self.entries.iter().rev().find_map(|e| match &e.event {
            Event::Satisfied { stage: s, how } if *s == stage => Some(how),
            _ => None,
        })
    }

    /// Whether the player has been shown this stage.
    pub fn was_reached(&self, stage: Stage) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(&e.event, Event::Reached { stage: s } if *s == stage))
    }

    /// Whether onboarding is over.
    ///
    /// True for any recorded completion, whatever flow version wrote it,
    /// including one newer than this binary. A player who has finished has
    /// finished; see [`FLOW_VERSION`].
    pub fn is_complete(&self) -> bool {
        self.completed_flow_version().is_some()
    }

    /// The flow version that was completed, if one was.
    pub fn completed_flow_version(&self) -> Option<u32> {
        self.entries.iter().rev().find_map(|e| match &e.event {
            Event::Completed { flow_version } => Some(*flow_version),
            _ => None,
        })
    }

    /// Preparation tasks already finished, in the order they finished.
    pub fn tasks_done(&self) -> Vec<PrepTask> {
        let mut out: Vec<PrepTask> = Vec::new();
        for e in &self.entries {
            if let Event::TaskDone { task } = &e.event {
                if !out.contains(task) {
                    out.push(*task);
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The machine
// ---------------------------------------------------------------------------

/// Which first run is opened.
///
/// There is one: the PenguinScreen2 first run (Madden 09 Deluxe). A caller
/// still says which first run it opens, so a second one has a place to go.
#[derive(Debug, Clone, Default)]
pub struct Environment {}

impl Environment {
    /// The first run of a PenguinScreen2 game.
    pub fn penguinscreen2() -> Self {
        Self {}
    }

    /// The first run for a game's emulator. Every game opens the
    /// PenguinScreen2 first run; the other emulator's flow is gone.
    pub fn for_emulator(_emulator: crate::game_profile::Emulator) -> Self {
        Self::penguinscreen2()
    }
}

/// A stage that applies to this machine, and where it sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedStage {
    pub stage: Stage,
    /// One-based, over the stages that apply here. Not the wireframes' "of 12";
    /// see the module documentation.
    pub position: usize,
    pub total: usize,
}

/// What to show next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Show this stage. `resumed` is true when the player has been here before,
    /// which is the difference between "Continue" and "Get started".
    Show {
        stage: Stage,
        position: usize,
        total: usize,
        resumed: bool,
    },
    /// This stage writes files and the last run stopped inside it. Its work may
    /// have partly happened. Do not repeat it blindly.
    Reconcile {
        stage: Stage,
        position: usize,
        total: usize,
        what_to_do: &'static str,
    },
    /// Onboarding is over and must not be shown again.
    AlreadyComplete { flow_version: u32 },
}

/// Why nothing was recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Onboarding is already latched complete.
    AlreadyComplete,
    /// [`Stage::Completion`] is closed by [`Onboarding::finish`].
    UseFinish,
    /// A later stage was answered before an earlier one.
    OutOfOrder { expected: Stage, got: Stage },
    /// An irreversible stage was answered without a before-marker.
    NotReached { stage: Stage },
    /// An irreversible stage was re-entered after it had already run.
    Irreversible { stage: Stage },
    /// The evidence belongs to a different stage.
    WrongEvidence { stage: Stage },
    /// Preparation was declared done with a task still outstanding.
    TasksOutstanding { first: PrepTask },
    /// Completion was requested with a stage still unanswered.
    Outstanding { stage: Stage },
    /// There is nothing safe to go back to.
    NoWayBack { stage: Stage },
}

impl Refusal {
    /// A sentence whoever hit this can act on.
    pub fn message(&self) -> String {
        match self {
            Refusal::AlreadyComplete => "First run is already finished, and nothing more is \
                 written to it. Change these settings in Settings instead."
                .to_string(),
            Refusal::UseFinish => "The completion stage is closed by finish(), which writes the \
                 latch that stops first run being shown again. Call that."
                .to_string(),
            Refusal::OutOfOrder { expected, got } => format!(
                "The {} stage cannot be answered yet, because {} has not been \
                 answered. Answer that one first.",
                got.slug(),
                expected.slug()
            ),
            Refusal::NotReached { stage } => format!(
                "The {} stage writes files, so it needs a before-marker. Call \
                 reach() first, or an interrupted run cannot tell that it \
                 started.",
                stage.slug()
            ),
            Refusal::Irreversible { stage } => format!(
                "The {} stage has already run and written files. It cannot be \
                 entered again. Verify what is on disk instead of repeating it.",
                stage.slug()
            ),
            Refusal::WrongEvidence { stage } => format!(
                "That evidence does not belong to the {} stage. Pass the \
                 Satisfaction variant that stage accepts.",
                stage.slug()
            ),
            Refusal::TasksOutstanding { first } => format!(
                "Preparation is not done: \"{}\" has not finished. Record every \
                 task before declaring the stage complete, or the Ready screen \
                 claims a setup that never ran.",
                first.label()
            ),
            Refusal::Outstanding { stage } => format!(
                "First run cannot finish while the {} stage is unanswered. Answer \
                 it, or record a decline if it allows one.",
                stage.slug()
            ),
            Refusal::NoWayBack { stage } => format!(
                "There is nothing safe behind the {} stage. Hide Back on this \
                 screen rather than offering one that refuses.",
                stage.slug()
            ),
        }
    }
}

/// What a write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advance {
    /// Appended to the journal and flushed to disk.
    Recorded,
    /// Already in the journal. Nothing was written and nothing was lost.
    AlreadyRecorded,
    /// Nothing was written, and this is why.
    Refused(Refusal),
}

impl Advance {
    /// Whether the journal now holds this fact, whether or not this call put it
    /// there.
    pub fn is_held(&self) -> bool {
        matches!(self, Advance::Recorded | Advance::AlreadyRecorded)
    }
}

/// Where Back goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Back {
    To(Stage),
    Refused(Refusal),
}

/// The latched end of onboarding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub at_ms: u64,
    pub flow_version: u32,
    pub summary: Summary,
}

/// What onboarding decided, for the Ready screen.
///
/// Every field is [`Option`] and `None` means nothing measured it. The Ready
/// screen must print absence, not a plausible default.
///
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Summary {
    /// The emulator's own device string, so button prompts and bindings agree.
    pub controller: Option<String>,
    pub controller_family: Option<DeviceFamily>,
    pub controller_port: Option<u8>,
    /// Present only when the player declined controller setup.
    pub no_controller_because: Option<String>,
    /// Whether ordinary updates are applied without asking. `None` when
    /// first run has not reached the question.
    pub automatic_updates: Option<bool>,
    pub tasks_done: Vec<PrepTask>,
    /// PenguinScreen2 games: the program chosen.
    pub emulator: Option<PathBuf>,
    /// PenguinScreen2 games: the Deluxe version built from the stock disc.
    pub deluxe_version: Option<String>,
    pub deluxe_image: Option<PathBuf>,
    pub stock_disc: Option<PathBuf>,
    /// PenguinScreen2 games: the player's BIOS folder.
    pub bios_folder: Option<PathBuf>,
    /// PenguinScreen2 games: the memory cards copied in, by name. `None`
    /// when the stage was not answered; empty when the player declined.
    pub memory_cards: Option<Vec<String>>,
    /// PenguinScreen2 games: the cards that were not copied, each with why.
    pub memory_cards_not_copied: Vec<String>,
    /// PenguinScreen2 games: cards of the same name already in the
    /// launcher's folder, left as they were and not copied over.
    pub memory_cards_kept: Vec<String>,
}

impl Summary {
    /// Fields with nothing behind them, named so the caller can render them as
    /// absent instead of guessing.
    pub fn absent(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.controller.is_none() {
            out.push("controller");
        }
        if self.automatic_updates.is_none() {
            out.push("automatic_updates");
        }
        out
    }
}

/// First run, with its progress on disk.
#[derive(Debug)]
pub struct Onboarding {
    path: PathBuf,
    progress: Progress,
    env: Environment,
    clock: Box<dyn Clock>,
}

impl Onboarding {
    /// Open the journal under the launcher's config directory.
    pub fn open(platform: &Platform, env: Environment) -> Result<Self> {
        let dir = platform.data_dir(DataDir::Config)?;
        Self::open_at(&dir, env, SystemClock)
    }

    /// As [`Onboarding::open`], rooted at an explicit directory with an injected
    /// clock.
    ///
    /// Exists so tests exercise real files and real interruption in a temporary
    /// directory rather than the developer's own install.
    pub fn open_at<C: Clock + 'static>(dir: &Path, env: Environment, clock: C) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = dir.join(JOURNAL);
        let progress = Progress::read(&path)?;
        Ok(Self {
            path,
            progress,
            env,
            clock: Box::new(clock),
        })
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn environment(&self) -> &Environment {
        &self.env
    }

    /// Whether first run is over. The one question a launcher asks at startup.
    pub fn is_complete(&self) -> bool {
        self.progress.is_complete()
    }

    /// The latched completion, if there is one.
    pub fn completion(&self) -> Option<Completion> {
        let flow_version = self.progress.completed_flow_version()?;
        let at_ms = self
            .progress
            .entries
            .iter()
            .rev()
            .find_map(|e| matches!(e.event, Event::Completed { .. }).then_some(e.at_ms))?;
        Some(Completion {
            at_ms,
            flow_version,
            summary: self.summary(),
        })
    }

    /// The stages that apply to this machine, in order.
    pub fn plan(&self) -> Vec<PlannedStage> {
        let total = Stage::ALL.len();
        Stage::ALL
            .iter()
            .enumerate()
            .map(|(i, s)| PlannedStage {
                stage: *s,
                position: i + 1,
                total,
            })
            .collect()
    }

    /// The first stage that still needs an answer.
    fn outstanding(&self) -> Option<Stage> {
        Stage::ALL
            .iter()
            .copied()
            .find(|s| self.progress.satisfaction(*s).is_none())
    }

    /// Preparation tasks still to run.
    pub fn preparation_remaining(&self) -> Vec<PrepTask> {
        let done = self.progress.tasks_done();
        PrepTask::ALL
            .iter()
            .copied()
            .filter(|t| !done.contains(t))
            .collect()
    }

    fn placement(&self, stage: Stage) -> (usize, usize) {
        let plan = self.plan();
        let total = plan.len();
        let position = plan
            .iter()
            .find(|p| p.stage == stage)
            .map(|p| p.position)
            // Every stage is in the plan; zero would mean one is missing from
            // `Stage::ALL`, which a test forbids.
            .unwrap_or(0);
        (position, total)
    }

    /// What to show next.
    ///
    /// The whole resumption rule is here. An irreversible stage that was reached
    /// and never satisfied, or any irreversible stage at all when the journal is
    /// truncated, routes to [`Next::Reconcile`] rather than [`Next::Show`]. The
    /// truncated case is the subtle one: a journal that stopped short may be
    /// missing the before-marker of work that really did run, so its silence
    /// about a stage proves nothing.
    pub fn next(&self) -> Next {
        if let Some(flow_version) = self.progress.completed_flow_version() {
            return Next::AlreadyComplete { flow_version };
        }
        let Some(stage) = self.outstanding() else {
            // Completion is never satisfied by satisfy(), so it stays
            // outstanding until finish() latches. Reaching this arm would mean
            // the stage list is empty, which ALL prevents.
            let (position, total) = self.placement(Stage::Completion);
            return Next::Show {
                stage: Stage::Completion,
                position,
                total,
                resumed: self.progress.was_reached(Stage::Completion),
            };
        };
        let (position, total) = self.placement(stage);

        if stage.is_irreversible()
            && (self.progress.was_reached(stage) || self.progress.is_truncated())
        {
            return Next::Reconcile {
                stage,
                position,
                total,
                what_to_do: reconcile_advice(stage),
            };
        }

        Next::Show {
            stage,
            position,
            total,
            resumed: self.progress.was_reached(stage),
        }
    }

    /// Where Back goes from a stage.
    ///
    /// Back stops at the nearest previous stage, and is refused when that stage
    /// is irreversible. It deliberately does not skip over an irreversible
    /// stage to reach a reversible one behind it.
    pub fn back_from(&self, stage: Stage) -> Back {
        if !stage.allows_back() {
            return Back::Refused(Refusal::NoWayBack { stage });
        }
        let previous = Stage::ALL
            .iter()
            .copied()
            .rfind(|s| s.index() < stage.index());
        match previous {
            None => Back::Refused(Refusal::NoWayBack { stage }),
            Some(p) if p.is_irreversible() => Back::Refused(Refusal::Irreversible { stage: p }),
            Some(p) => Back::To(p),
        }
    }

    /// Record that the player has been shown a stage.
    ///
    /// Required before an irreversible stage can be satisfied. Harmless and
    /// useful elsewhere: it is what makes a resumed run land on the screen the
    /// player was actually on.
    pub fn reach(&mut self, stage: Stage) -> Result<Advance> {
        if self.progress.is_complete() {
            return Ok(Advance::Refused(Refusal::AlreadyComplete));
        }
        if stage.is_irreversible() && self.progress.satisfaction(stage).is_some() {
            return Ok(Advance::Refused(Refusal::Irreversible { stage }));
        }
        if self.progress.was_reached(stage) {
            return Ok(Advance::AlreadyRecorded);
        }
        self.append(Event::Reached { stage })?;
        Ok(Advance::Recorded)
    }

    /// Record a preparation task as finished.
    pub fn record_task(&mut self, task: PrepTask) -> Result<Advance> {
        if self.progress.is_complete() {
            return Ok(Advance::Refused(Refusal::AlreadyComplete));
        }
        if !self.progress.was_reached(Stage::Preparation) {
            return Ok(Advance::Refused(Refusal::NotReached {
                stage: Stage::Preparation,
            }));
        }
        // An unanswered earlier stage means this task would apply something the
        // player was never asked about, mods being the obvious one. The check
        // has to be here and not only in satisfy(): satisfy() is where the
        // stage reports being finished, which is after every file has been
        // written, and reach() deliberately stays permissive so a resumed run
        // can re-open a screen.
        if let Some(expected) = self.outstanding() {
            if expected != Stage::Preparation {
                return Ok(Advance::Refused(Refusal::OutOfOrder {
                    expected,
                    got: Stage::Preparation,
                }));
            }
        }
        if self.progress.tasks_done().contains(&task) {
            return Ok(Advance::AlreadyRecorded);
        }
        self.append(Event::TaskDone { task })?;
        Ok(Advance::Recorded)
    }

    /// Answer a stage.
    ///
    /// An already-answered reversible stage may be answered again, and the new
    /// answer wins. That is safe even after preparation has run, because the
    /// emulator's settings are written again on every launch (see
    /// `session.rs`), so a late change cannot leave a stale file behind. An already-answered irreversible stage is refused.
    pub fn satisfy(&mut self, stage: Stage, how: Satisfaction) -> Result<Advance> {
        if self.progress.is_complete() {
            return Ok(Advance::Refused(Refusal::AlreadyComplete));
        }
        if stage == Stage::Completion {
            return Ok(Advance::Refused(Refusal::UseFinish));
        }
        if !stage.accepts(&how) {
            return Ok(Advance::Refused(Refusal::WrongEvidence { stage }));
        }

        // Deliberately after the ordering check below in effect, by being
        // expressed as part of it: an unanswered earlier stage is the more
        // fundamental problem, and naming outstanding tasks first would point
        // the caller at work that should not start yet.
        if stage == Stage::Preparation && self.outstanding() == Some(Stage::Preparation) {
            if let Some(first) = self.preparation_remaining().first().copied() {
                return Ok(Advance::Refused(Refusal::TasksOutstanding { first }));
            }
        }

        if self.progress.satisfaction(stage).is_some() {
            if stage.is_irreversible() {
                return Ok(Advance::Refused(Refusal::Irreversible { stage }));
            }
        } else {
            if let Some(expected) = self.outstanding() {
                if expected != stage {
                    return Ok(Advance::Refused(Refusal::OutOfOrder {
                        expected,
                        got: stage,
                    }));
                }
            }
            if stage.is_irreversible() && !self.progress.was_reached(stage) {
                return Ok(Advance::Refused(Refusal::NotReached { stage }));
            }
        }

        self.append(Event::Satisfied { stage, how })?;
        Ok(Advance::Recorded)
    }

    /// Latch onboarding as complete.
    ///
    /// This is the single write that stops first run being shown again, and it
    /// is deliberately the only one: [`Stage::Completion`] cannot be answered
    /// through [`Onboarding::satisfy`], because two ways to end the flow is how
    /// one of them stops being maintained.
    ///
    /// It requires that the player was shown the Ready screen. Latching without
    /// that would hide what was decided behind a flow the player can never
    /// reopen.
    pub fn finish(&mut self) -> Result<Advance> {
        if self.progress.is_complete() {
            return Ok(Advance::Refused(Refusal::AlreadyComplete));
        }
        if let Some(stage) = self.outstanding() {
            if stage != Stage::Completion {
                return Ok(Advance::Refused(Refusal::Outstanding { stage }));
            }
        }
        if !self.progress.was_reached(Stage::Completion) {
            return Ok(Advance::Refused(Refusal::NotReached {
                stage: Stage::Completion,
            }));
        }
        self.append(Event::Completed {
            flow_version: FLOW_VERSION,
        })?;
        Ok(Advance::Recorded)
    }

    /// What onboarding decided so far.
    pub fn summary(&self) -> Summary {
        let mut s = Summary::default();

        match self.progress.satisfaction(Stage::ControllerSetup) {
            Some(Satisfaction::Controller {
                device,
                family,
                port,
            }) => {
                s.controller = Some(device.clone());
                s.controller_family = Some(*family);
                s.controller_port = Some(*port);
            }
            Some(Satisfaction::NoController { because }) => {
                s.no_controller_because = Some(because.clone());
            }
            _ => {}
        }
        if let Some(Satisfaction::Updates { automatic }) =
            self.progress.satisfaction(Stage::Updates)
        {
            s.automatic_updates = Some(*automatic);
        }
        if let Some(Satisfaction::EmulatorChosen { path }) = self.progress.satisfaction(Stage::Emulator) {
            s.emulator = Some(path.clone());
        }
        if let Some(Satisfaction::DeluxeBuilt { stock, version, image, .. }) =
            self.progress.satisfaction(Stage::StockDisc)
        {
            s.stock_disc = Some(stock.clone());
            s.deluxe_version = Some(version.clone());
            s.deluxe_image = Some(image.clone());
        }
        if let Some(Satisfaction::BiosFolder { folder }) = self.progress.satisfaction(Stage::BiosFolder) {
            s.bios_folder = Some(folder.clone());
        }
        match self.progress.satisfaction(Stage::MemoryCards) {
            Some(Satisfaction::CardsCopied { copied, kept, not_copied, .. }) => {
                s.memory_cards = Some(copied.clone());
                s.memory_cards_not_copied = not_copied.clone();
                s.memory_cards_kept = kept.clone();
            }
            Some(Satisfaction::CardsDeclined) => s.memory_cards = Some(Vec::new()),
            _ => {}
        }
        s.tasks_done = self.progress.tasks_done();
        s
    }

    /// Append one line, flush it, and only then update the in-memory view.
    ///
    /// That order matters: a view that has moved on from disk would let the
    /// caller believe an irreversible step was recorded when a full disk or a
    /// power cut dropped it.
    fn append(&mut self, event: Event) -> Result<()> {
        use std::io::Write;

        let entry = Entry {
            at_ms: self.clock.now_ms(),
            event,
        };
        let line = serde_json::to_string(&entry).map_err(|e| {
            Error::PlainIo(std::io::Error::other(format!(
                "could not encode an onboarding entry: {e}"
            )))
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|source| Error::Io {
                path: self.path.clone(),
                source,
            })?;
        writeln!(file, "{line}").map_err(|source| Error::Io {
            path: self.path.clone(),
            source,
        })?;
        // This journal is the only thing standing between an interrupted run and
        // repeating preparation. Worth the flush.
        file.sync_all().map_err(|source| Error::Io {
            path: self.path.clone(),
            source,
        })?;

        self.progress.entries.push(entry);
        Ok(())
    }
}

/// What to do about an irreversible stage whose last run was interrupted.
fn reconcile_advice(stage: Stage) -> &'static str {
    match stage {
        Stage::Preparation => {
            "Verify each preparation task before running it again. Repeating them \
             is safe but costs the player the copy time a second time, and the \
             interface has already promised it picks up where it left off."
        }
        _ => {
            "This stage does not write files, so there is nothing to reconcile. \
             Show it again."
        }
    }
}

/// What starting first run over did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restart {
    /// Where the old journal was moved to.
    ///
    /// `None` when there was nothing to move, which is not a failure: starting
    /// over on a machine that never started is the state it was already in.
    pub archived_to: Option<PathBuf>,
    pub entries_archived: usize,
    /// Whether the run being discarded had been latched complete.
    ///
    /// Worth reporting because this is the only way past that latch, and a
    /// caller that did not expect to be undoing a finished setup should be told
    /// that is what it just did.
    pub was_complete: bool,
    /// Irreversible stages the discarded run had reached.
    ///
    /// These are the stages that copy files, install the runtime and apply
    /// textures. The journal was the only record that they ran, so after this
    /// they will be offered again and their work will be repeated. Named rather
    /// than implied, because repeating them is the cost of starting over and the
    /// caller should be able to say so out loud.
    pub will_be_redone: Vec<Stage>,
}

impl Onboarding {
    /// Discard the current first run and offer it again from the beginning.
    ///
    /// The only way past [`Onboarding::finish`]'s latch, which is otherwise set
    /// once and never cleared. It exists because first run is the hardest part
    /// of the launcher to test, and a flow that can only be walked once is a
    /// flow nobody walks twice before shipping it. It is also the honest answer
    /// for a player whose setup went wrong and who has no other route back.
    ///
    /// The old journal is ARCHIVED, not deleted. It is the only record that any
    /// of this happened, including which irreversible stages ran, and deleting
    /// it would make a machine that had already copied its game files look
    /// untouched with nothing left to say otherwise.
    ///
    /// The archive name carries the clock's millisecond, so starting over twice
    /// does not overwrite the first archive with the second.
    pub fn start_over(&mut self) -> Result<Restart> {
        let entries_archived = self.progress.entries().len();
        let was_complete = self.progress.is_complete();
        let will_be_redone: Vec<Stage> = Stage::ALL
            .iter()
            .copied()
            .filter(|s| s.is_irreversible() && self.progress.was_reached(*s))
            .collect();

        let archived_to = if self.path.exists() {
            let parent = self.path.parent().unwrap_or(Path::new("."));
            let to = parent.join(format!("{JOURNAL}.{}.old", self.clock.now_ms()));
            std::fs::rename(&self.path, &to).map_err(|source| Error::Io {
                path: to.clone(),
                source,
            })?;
            Some(to)
        } else {
            None
        };

        // Only now, and only after the rename succeeded. A view reset ahead of
        // the move would report a fresh flow while the old journal was still on
        // disk, and the next open would read it back and contradict this call.
        self.progress = Progress::read(&self.path)?;

        Ok(Restart {
            archived_to,
            entries_archived,
            was_complete,
            will_be_redone,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::FixedClock;

    fn fresh(dir: &Path) -> Onboarding {
        Onboarding::open_at(dir, Environment::penguinscreen2(), FixedClock::new(1_000))
            .expect("open")
    }

    fn emulator() -> Satisfaction {
        Satisfaction::EmulatorChosen { path: PathBuf::from("/apps/PenguinScreen2-x86_64.AppImage") }
    }

    fn deluxe() -> Satisfaction {
        Satisfaction::DeluxeBuilt {
            stock: PathBuf::from("/games/Madden NFL 09 (USA).iso"),
            version: "0.6.1".into(),
            image: PathBuf::from("/data/library/versions/madden09/Madden 09 Deluxe v0.6.1.iso"),
            sha256: "a87c3118".into(),
        }
    }

    fn bios() -> Satisfaction {
        Satisfaction::BiosFolder { folder: PathBuf::from("/users/player/bios") }
    }

    /// Welcome through the memory cards, the stages before the controller.
    fn walk_to_controller(ob: &mut Onboarding) {
        recorded(ob.reach(Stage::Welcome).unwrap());
        recorded(ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged).unwrap());
        recorded(ob.satisfy(Stage::Emulator, emulator()).unwrap());
        recorded(ob.satisfy(Stage::StockDisc, deluxe()).unwrap());
        recorded(ob.satisfy(Stage::BiosFolder, bios()).unwrap());
        recorded(ob.satisfy(Stage::MemoryCards, Satisfaction::CardsDeclined).unwrap());
    }

    fn recorded(a: Advance) {
        assert_eq!(a, Advance::Recorded, "expected a write");
    }

    fn pad() -> Satisfaction {
        Satisfaction::Controller {
            device: "XInput/0/Gamepad".into(),
            family: DeviceFamily::Xbox,
            port: 1,
        }
    }

    /// Answer everything up to, but not through, preparation.
    fn walk_to_preparation(ob: &mut Onboarding) {
        walk_to_controller(ob);
        recorded(ob.satisfy(Stage::ControllerSetup, pad()).unwrap());
        recorded(ob.reach(Stage::Updates).unwrap());
        recorded(
            ob.satisfy(Stage::Updates, Satisfaction::Updates { automatic: true })
                .unwrap(),
        );
    }

    /// Walk up to, but not through, the latch.
    fn walk_to_completion_screen(ob: &mut Onboarding) {
        walk_to_preparation(ob);
        recorded(ob.reach(Stage::Preparation).unwrap());
        for t in PrepTask::ALL {
            recorded(ob.record_task(*t).unwrap());
        }
        recorded(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
        );
        recorded(ob.reach(Stage::Completion).unwrap());
    }

    // -----------------------------------------------------------------------
    // Never shown twice
    // -----------------------------------------------------------------------

    #[test]
    fn a_finished_first_run_is_never_shown_again() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut ob = fresh(dir.path());
            walk_to_completion_screen(&mut ob);
            recorded(ob.finish().unwrap());
        }
        let ob = fresh(dir.path());
        assert!(ob.is_complete());
        assert_eq!(
            ob.next(),
            Next::AlreadyComplete {
                flow_version: FLOW_VERSION
            },
            "a completed first run must not be offered again"
        );
    }

    /// The reason completion is a latch and not a derived fact. Later the
    /// player unplugs the pad, or a journal line from an older flow is read.
    /// Recomputing "is every stage satisfied" from the live machine would drag
    /// a settled player back through first run and re-run preparation.
    #[test]
    fn completion_is_latched_and_never_recomputed_from_the_machine() {
        let dir = tempfile::tempdir().unwrap();

        {
            let mut ob = fresh(dir.path());
            walk_to_completion_screen(&mut ob);
            recorded(ob.finish().unwrap());
        }

        // The same journal, read later, with a line from an older flow
        // appended after the latch.
        let mut raw = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();
        raw.push_str("{\"at_ms\":8,\"event\":{\"event\":\"reached\",\"stage\":\"migration_offer\"}}\n");
        std::fs::write(dir.path().join(JOURNAL), raw).unwrap();
        let ob = Onboarding::open_at(dir.path(), Environment::penguinscreen2(), FixedClock::new(9_000)).unwrap();
        assert!(
            ob.is_complete(),
            "a changed machine must not restart first run"
        );
        assert!(matches!(ob.next(), Next::AlreadyComplete { .. }));
    }

    #[test]
    fn nothing_is_written_after_the_completion_latch() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_completion_screen(&mut ob);
        recorded(ob.finish().unwrap());
        let before = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();

        assert_eq!(
            ob.satisfy(Stage::BiosFolder, bios()).unwrap(),
            Advance::Refused(Refusal::AlreadyComplete)
        );
        assert_eq!(
            ob.reach(Stage::Welcome).unwrap(),
            Advance::Refused(Refusal::AlreadyComplete)
        );
        assert_eq!(
            ob.record_task(PrepTask::CheckEverything).unwrap(),
            Advance::Refused(Refusal::AlreadyComplete)
        );
        assert_eq!(
            ob.finish().unwrap(),
            Advance::Refused(Refusal::AlreadyComplete),
            "a second finish must not append a second latch"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap(),
            before,
            "the journal must be byte-identical after every refused write"
        );
    }

    /// A future launcher that adds a stage must not rewind a player who already
    /// finished, because rewinding would re-run preparation.
    #[test]
    fn a_completion_written_by_another_flow_version_still_counts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(JOURNAL),
            "{\"at_ms\":5,\"event\":{\"event\":\"completed\",\"flow_version\":99}}\n",
        )
        .unwrap();
        let ob = fresh(dir.path());
        assert!(ob.is_complete());
        assert_eq!(ob.next(), Next::AlreadyComplete { flow_version: 99 });
    }

    // -----------------------------------------------------------------------
    // Resumption
    // -----------------------------------------------------------------------

    #[test]
    fn an_interrupted_run_resumes_where_it_stopped_rather_than_restarting() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut ob = fresh(dir.path());
            recorded(ob.reach(Stage::Welcome).unwrap());
            recorded(
                ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                    .unwrap(),
            );
            recorded(ob.satisfy(Stage::Emulator, emulator()).unwrap());
            recorded(ob.reach(Stage::StockDisc).unwrap());
            // The process dies here.
        }
        let ob = fresh(dir.path());
        match ob.next() {
            Next::Show { stage, resumed, .. } => {
                assert_eq!(stage, Stage::StockDisc, "must not restart at welcome");
                assert!(resumed, "the player has been on this screen before");
            }
            other => panic!("expected the stock disc screen again, got {other:?}"),
        }
    }

    /// The case this module exists for. Preparation writes gigabytes, so a run
    /// that stopped inside it must be reconciled, never repeated blindly.
    #[test]
    fn an_interrupted_irreversible_stage_is_reconciled_not_redone() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut ob = fresh(dir.path());
            walk_to_preparation(&mut ob);
            recorded(ob.reach(Stage::Preparation).unwrap());
            recorded(ob.record_task(PrepTask::WriteConfig).unwrap());
            // Power cut after the config was written, before it was checked.
        }
        let ob = fresh(dir.path());
        match ob.next() {
            Next::Reconcile {
                stage, what_to_do, ..
            } => {
                assert_eq!(stage, Stage::Preparation);
                assert!(
                    what_to_do.contains("Verify"),
                    "the advice must say what to do: {what_to_do}"
                );
            }
            other => panic!("interrupted preparation must be reconciled, got {other:?}"),
        }
        assert_eq!(
            ob.preparation_remaining(),
            vec![PrepTask::CheckEverything],
            "the finished write must not be paid for twice"
        );
    }

    /// A journal that stopped short may be missing the before-marker of work that
    /// really did run, so its silence proves nothing. Every irreversible stage
    /// must be reconciled rather than shown.
    #[test]
    fn a_truncated_journal_forces_reconciliation_of_irreversible_work() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut ob = fresh(dir.path());
            walk_to_preparation(&mut ob);
        }
        // A power cut mid-append leaves half a line where the Reached marker for
        // preparation should be.
        let mut raw = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();
        raw.push_str("{\"at_ms\":9,\"event\":{\"event\":\"rea");
        std::fs::write(dir.path().join(JOURNAL), raw).unwrap();

        let ob = fresh(dir.path());
        assert!(ob.progress().is_truncated());
        match ob.next() {
            Next::Reconcile { stage, .. } => assert_eq!(stage, Stage::Preparation),
            other => panic!(
                "a truncated journal must not send the flow straight back into an \
                 irreversible stage, got {other:?}"
            ),
        }
    }

    /// Stopping at a bad line must not lose the answers before it. Those are the
    /// record of what the player already decided.
    #[test]
    fn a_torn_last_line_does_not_lose_the_answers_before_it() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut ob = fresh(dir.path());
            recorded(ob.reach(Stage::Welcome).unwrap());
            recorded(
                ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                    .unwrap(),
            );
            recorded(ob.satisfy(Stage::Emulator, emulator()).unwrap());
            recorded(ob.satisfy(Stage::StockDisc, deluxe()).unwrap());
            recorded(ob.satisfy(Stage::BiosFolder, bios()).unwrap());
        }
        let mut raw = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();
        raw.push_str("{\"at_ms\":9,\"eve");
        std::fs::write(dir.path().join(JOURNAL), raw).unwrap();

        let ob = fresh(dir.path());
        assert!(ob.progress().is_truncated());
        assert_eq!(
            ob.progress().satisfaction(Stage::BiosFolder),
            Some(&bios()),
            "an answer written before the torn line must survive"
        );
        assert_eq!(ob.summary().bios_folder, Some(PathBuf::from("/users/player/bios")));
    }

    #[test]
    fn a_missing_journal_is_a_first_run_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let ob = fresh(dir.path());
        assert!(!ob.is_complete());
        assert!(!ob.progress().is_truncated());
        match ob.next() {
            Next::Show {
                stage,
                position,
                resumed,
                ..
            } => {
                assert_eq!(stage, Stage::Welcome);
                assert_eq!(position, 1);
                assert!(!resumed);
            }
            other => panic!("expected the welcome screen, got {other:?}"),
        }
    }

    /// The step count is the stages that exist, not the wireframes' 12,
    /// because seven of those twelve are specified nowhere.
    #[test]
    fn the_step_total_counts_only_the_stages_that_apply_here() {
        let dir = tempfile::tempdir().unwrap();
        let ob = fresh(dir.path());
        assert_eq!(ob.plan().len(), Stage::ALL.len());
        for (i, p) in ob.plan().iter().enumerate() {
            assert_eq!(p.position, i + 1);
            assert_eq!(p.total, Stage::ALL.len());
        }
    }

    // -----------------------------------------------------------------------
    // Ordering and reversibility
    // -----------------------------------------------------------------------

    #[test]
    fn stages_cannot_be_answered_out_of_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        match ob.satisfy(Stage::ControllerSetup, pad()).unwrap() {
            Advance::Refused(Refusal::OutOfOrder { expected, got }) => {
                assert_eq!(expected, Stage::Welcome);
                assert_eq!(got, Stage::ControllerSetup);
            }
            other => panic!("expected an ordering refusal, got {other:?}"),
        }
        assert!(
            !dir.path().join(JOURNAL).exists(),
            "a refused write must not create the journal"
        );
    }

    #[test]
    fn an_irreversible_stage_cannot_be_re_entered_once_it_has_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_completion_screen(&mut ob);

        assert_eq!(
            ob.reach(Stage::Preparation).unwrap(),
            Advance::Refused(Refusal::Irreversible {
                stage: Stage::Preparation
            }),
            "re-entering preparation repeats a copy the player already paid for"
        );
        assert_eq!(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
            Advance::Refused(Refusal::Irreversible {
                stage: Stage::Preparation
            })
        );
    }

    /// An irreversible stage needs a before-marker, or an interrupted run cannot
    /// tell that it started.
    #[test]
    fn an_irreversible_stage_refuses_to_be_answered_without_a_before_marker() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_preparation(&mut ob);

        assert_eq!(
            ob.record_task(PrepTask::WriteConfig).unwrap(),
            Advance::Refused(Refusal::NotReached {
                stage: Stage::Preparation
            })
        );
        assert_eq!(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
            Advance::Refused(Refusal::TasksOutstanding {
                first: PrepTask::WriteConfig
            })
        );
    }

    /// Back is refused out of preparation, which has written files, and out
    /// of the first and last screens.
    #[test]
    fn back_is_refused_out_of_a_stage_that_has_already_written_files() {
        let dir = tempfile::tempdir().unwrap();
        let ob = fresh(dir.path());
        assert_eq!(
            ob.back_from(Stage::Preparation),
            Back::Refused(Refusal::NoWayBack {
                stage: Stage::Preparation
            })
        );
        assert_eq!(
            ob.back_from(Stage::Welcome),
            Back::Refused(Refusal::NoWayBack {
                stage: Stage::Welcome
            })
        );
        assert_eq!(
            ob.back_from(Stage::Completion),
            Back::Refused(Refusal::NoWayBack {
                stage: Stage::Completion
            })
        );
    }

    /// Back goes to the stage just before, in flow order.
    #[test]
    fn back_skips_stages_this_machine_does_not_have() {
        let dir = tempfile::tempdir().unwrap();
        let ob = fresh(dir.path());
        assert_eq!(ob.back_from(Stage::ControllerSetup), Back::To(Stage::MemoryCards));
        assert_eq!(ob.back_from(Stage::Updates), Back::To(Stage::ControllerSetup));
        assert_eq!(ob.back_from(Stage::Emulator), Back::To(Stage::Welcome));
    }

    /// Changing a reversible answer after preparation is safe, because the
    /// emulator's settings are written again on every launch.
    #[test]
    fn a_reversible_answer_can_be_changed_and_the_new_one_wins() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_completion_screen(&mut ob);
        assert_eq!(ob.summary().automatic_updates, Some(true));
        recorded(
            ob.satisfy(Stage::Updates, Satisfaction::Updates { automatic: false })
                .unwrap(),
        );
        assert_eq!(ob.summary().automatic_updates, Some(false));
    }

    #[test]
    fn evidence_from_the_wrong_stage_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        recorded(ob.reach(Stage::Welcome).unwrap());
        assert_eq!(
            ob.satisfy(Stage::Welcome, bios()).unwrap(),
            Advance::Refused(Refusal::WrongEvidence {
                stage: Stage::Welcome
            }),
            "a BIOS answer filed against welcome would make the Ready screen \
             claim a folder nobody chose"
        );
        for stage in Stage::ALL {
            assert!(
                !stage.accepts(&Satisfaction::Acknowledged) || *stage == Stage::Welcome,
                "{:?} must not accept a bare acknowledgement",
                stage
            );
        }
    }

    // -----------------------------------------------------------------------
    // Completion rules
    // -----------------------------------------------------------------------

    #[test]
    fn finish_is_refused_while_a_stage_is_unanswered() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        recorded(ob.reach(Stage::Welcome).unwrap());
        recorded(
            ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                .unwrap(),
        );
        match ob.finish().unwrap() {
            Advance::Refused(Refusal::Outstanding { stage }) => {
                assert_eq!(stage, Stage::Emulator);
            }
            other => panic!("expected an outstanding refusal, got {other:?}"),
        }
        assert!(!ob.is_complete());
    }

    /// Latching without showing the Ready screen hides what was decided behind a
    /// flow the player can never reopen.
    #[test]
    fn finish_is_refused_until_the_player_has_seen_what_was_decided() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_preparation(&mut ob);
        recorded(ob.reach(Stage::Preparation).unwrap());
        for t in PrepTask::ALL {
            recorded(ob.record_task(*t).unwrap());
        }
        recorded(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
        );

        assert_eq!(
            ob.finish().unwrap(),
            Advance::Refused(Refusal::NotReached {
                stage: Stage::Completion
            })
        );
        recorded(ob.reach(Stage::Completion).unwrap());
        recorded(ob.finish().unwrap());
    }

    /// Two ways to end onboarding is how one of them stops being maintained.
    #[test]
    fn the_completion_stage_cannot_be_answered_through_satisfy() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_completion_screen(&mut ob);
        assert_eq!(
            ob.satisfy(Stage::Completion, Satisfaction::Acknowledged)
                .unwrap(),
            Advance::Refused(Refusal::UseFinish)
        );
        assert!(!ob.is_complete());
    }

    /// A player with nothing plugged in must be able to finish, and the reason
    /// must be recorded so the launcher can say there is no pad rather than
    /// starting the game into nothing.
    #[test]
    fn a_player_with_no_controller_can_still_finish_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_controller(&mut ob);
        recorded(
            ob.satisfy(
                Stage::ControllerSetup,
                Satisfaction::NoController {
                    because: "nothing was plugged in, and SDL was not searched".into(),
                },
            )
            .unwrap(),
        );
        recorded(ob.reach(Stage::Updates).unwrap());
        recorded(
            ob.satisfy(Stage::Updates, Satisfaction::Updates { automatic: true })
                .unwrap(),
        );
        recorded(ob.reach(Stage::Preparation).unwrap());
        for t in PrepTask::ALL {
            recorded(ob.record_task(*t).unwrap());
        }
        recorded(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
        );
        recorded(ob.reach(Stage::Completion).unwrap());
        recorded(ob.finish().unwrap());

        let summary = ob.completion().expect("a latched completion").summary;
        assert!(summary.controller.is_none());
        assert!(
            summary.no_controller_because.is_some(),
            "the reason must survive so the launcher can say it"
        );
        assert!(summary.absent().contains(&"controller"));
        assert!(Stage::ControllerSetup.skip_rule().is_declinable());
    }

    // -----------------------------------------------------------------------
    // Never invent data
    // -----------------------------------------------------------------------

    /// The Ready screen prints the controller and the updates answer. Anything
    /// not measured must be reported absent, never defaulted.
    #[test]
    fn the_summary_reports_absence_rather_than_a_plausible_default() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        recorded(ob.reach(Stage::Welcome).unwrap());
        recorded(
            ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                .unwrap(),
        );
        recorded(ob.satisfy(Stage::Emulator, emulator()).unwrap());
        let s = ob.summary();
        assert_eq!(s.controller, None);
        assert_eq!(s.automatic_updates, None);
        assert_eq!(s.deluxe_version, None);
        let absent = s.absent();
        for field in ["controller", "automatic_updates"] {
            assert!(absent.contains(&field), "{field} must be reported absent");
        }
    }

    // -----------------------------------------------------------------------
    // The disk format
    // -----------------------------------------------------------------------

    /// The journal is read by every future launcher. If a key changes, this fails
    /// and whoever changed it has to think about installs already on disk, where
    /// losing an entry means redoing a copy.
    #[test]
    fn the_on_disk_shape_is_pinned() {
        let entry = Entry {
            at_ms: 42,
            event: Event::Satisfied {
                stage: Stage::BiosFolder,
                how: Satisfaction::BiosFolder {
                    folder: PathBuf::from("bios"),
                },
            },
        };
        let v = serde_json::to_value(&entry).unwrap();
        assert_eq!(v["at_ms"], 42);
        assert_eq!(v["event"]["event"], "satisfied");
        assert_eq!(v["event"]["stage"], "bios_folder");
        assert_eq!(v["event"]["how"]["how"], "bios_folder");
        assert_eq!(v["event"]["how"]["folder"], "bios");

        let round: Entry = serde_json::from_value(v).unwrap();
        assert_eq!(round, entry, "the format must survive a round trip");

        let latch = Entry {
            at_ms: 1,
            event: Event::Completed { flow_version: 1 },
        };
        let v = serde_json::to_value(&latch).unwrap();
        assert_eq!(v["event"]["event"], "completed");
        assert_eq!(v["event"]["flow_version"], 1);
    }

    /// slug() is what humans read in logs and refusal messages; the serde name is
    /// what is on disk. They must be the same string, or a rename silently
    /// orphans every journal already written.
    #[test]
    fn every_slug_matches_its_serialized_name() {
        for stage in Stage::ALL {
            let json = serde_json::to_value(stage).unwrap();
            assert_eq!(
                json.as_str(),
                Some(stage.slug()),
                "{:?} serializes as {json} but its slug is {}",
                stage,
                stage.slug()
            );
        }
        for task in PrepTask::ALL {
            let json = serde_json::to_value(task).unwrap();
            assert_eq!(json.as_str(), Some(task.slug()));
        }
    }

    /// index() falls back to zero if a variant is missing from ALL, which would
    /// silently reorder the flow. It must never be missing.
    #[test]
    fn every_stage_appears_exactly_once_in_the_flow_order() {
        let mut seen = std::collections::HashSet::new();
        for stage in Stage::ALL {
            assert!(seen.insert(*stage), "{:?} listed twice", stage);
        }
        for (i, stage) in Stage::ALL.iter().enumerate() {
            assert_eq!(stage.index(), i);
        }
        for stage in Stage::ALL {
            assert!(!stage.slug().is_empty());
            assert!(!stage.skip_rule().because().is_empty());
        }
    }

    /// Preparation CONFIGURES. It does not install: putting files on the disk
    /// is the installer's job and the launcher's own steps', so a preparation
    /// task claiming to copy or download would be doing it twice or not at all.
    #[test]
    fn preparation_only_configures() {
        let labels: Vec<&str> = PrepTask::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(
            labels,
            vec![
                "Save your controller and graphics settings",
                "Check the settings are in place",
            ],
            "every task here must be configuration, not installation"
        );

        // No label may promise installing, copying or downloading. The wording
        // is the promise a player reads, and this is the whole point of the
        // change.
        for task in PrepTask::ALL {
            let label = task.label().to_lowercase();
            for forbidden in ["copy", "install", "download", "extract"] {
                assert!(
                    !label.contains(forbidden),
                    "{:?} promises to {forbidden}, which the installer already did",
                    task.label()
                );
            }
            assert!(!task.slug().is_empty());
        }
    }

    #[test]
    fn every_refusal_says_something_actionable() {
        for r in [
            Refusal::AlreadyComplete,
            Refusal::UseFinish,
            Refusal::OutOfOrder {
                expected: Stage::Welcome,
                got: Stage::Preparation,
            },
            Refusal::NotReached {
                stage: Stage::Preparation,
            },
            Refusal::Irreversible {
                stage: Stage::Preparation,
            },
            Refusal::WrongEvidence {
                stage: Stage::Welcome,
            },
            Refusal::TasksOutstanding {
                first: PrepTask::WriteConfig,
            },
            Refusal::Outstanding {
                stage: Stage::Updates,
            },
            Refusal::NoWayBack {
                stage: Stage::Welcome,
            },
        ] {
            let m = r.message();
            assert!(m.len() > 20, "too terse to act on: {m}");
            assert!(m.ends_with('.'), "not a sentence: {m}");
            assert!(!m.contains('\u{2014}'), "no em dashes: {m}");
        }
    }

    /// Preparation records its tasks so a resume does not repeat them, and
    /// recording one twice must not double the journal.
    #[test]
    fn recording_a_finished_task_twice_writes_nothing_the_second_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_preparation(&mut ob);
        recorded(ob.reach(Stage::Preparation).unwrap());
        recorded(ob.record_task(PrepTask::WriteConfig).unwrap());

        let before = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();
        assert_eq!(
            ob.record_task(PrepTask::WriteConfig).unwrap(),
            Advance::AlreadyRecorded
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap(),
            before
        );
        assert_eq!(ob.preparation_remaining().len(), 1);
    }

    #[test]
    fn no_message_shown_to_a_player_has_a_collapsed_line_continuation() {
        // A wrapped string literal whose backslash gets lost keeps the source
        // indentation inside the message, so it reads with a 20 space gap in the
        // middle of a sentence. It compiles, every contains() assertion still
        // passes, and it is invisible in the source.
        let mut messages: Vec<String> = Vec::new();

        for stage in Stage::ALL {
            messages.push(stage.skip_rule().because().to_string());
            messages.push(Refusal::NotReached { stage: *stage }.message());
            messages.push(Refusal::Irreversible { stage: *stage }.message());
            messages.push(Refusal::NoWayBack { stage: *stage }.message());
            messages.push(
                Refusal::OutOfOrder {
                    expected: *stage,
                    got: Stage::Completion,
                }
                .message(),
            );
        }
        for task in PrepTask::ALL {
            messages.push(Refusal::TasksOutstanding { first: *task }.message());
            messages.push(task.label().to_string());
        }
        for m in messages {
            assert!(
                !m.contains("  "),
                "a doubled space means a line continuation was lost: {m:?}"
            );
        }
    }

    // ---- starting over -----------------------------------------------------

    #[test]
    fn starting_over_is_the_only_way_past_the_completion_latch() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_completion_screen(&mut ob);
        recorded(ob.finish().unwrap());
        assert!(ob.is_complete());

        // Latched, so every stage is refused.
        assert_eq!(
            ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged).unwrap(),
            Advance::Refused(Refusal::AlreadyComplete)
        );

        let restart = ob.start_over().unwrap();
        assert!(restart.was_complete, "it must say it undid a finished setup");
        assert!(restart.entries_archived > 0);
        assert!(
            restart.will_be_redone.contains(&Stage::Preparation),
            "preparation copies files, so repeating it is a cost worth naming"
        );

        // And the flow is offerable again.
        assert!(!ob.is_complete());
        recorded(ob.reach(Stage::Welcome).unwrap());
        recorded(
            ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                .unwrap(),
        );
    }

    #[test]
    fn the_discarded_journal_is_archived_and_not_deleted() {
        // It is the only record that any of this happened. A machine that had
        // already copied its game files would otherwise look untouched.
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_preparation(&mut ob);
        let before = std::fs::read_to_string(dir.path().join(JOURNAL)).unwrap();

        let restart = ob.start_over().unwrap();
        let archived = restart.archived_to.expect("it must say where it went");
        assert_eq!(
            std::fs::read_to_string(&archived).unwrap(),
            before,
            "the archive must be the journal, byte for byte"
        );
        assert!(
            !dir.path().join(JOURNAL).exists(),
            "and the live journal must be gone"
        );
    }

    #[test]
    fn starting_over_twice_keeps_both_archives() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = Onboarding::open_at(
            dir.path(),
            Environment::penguinscreen2(),
            // A clock that moves, so the two archives cannot collide. With a
            // frozen clock the second rename would overwrite the first, and the
            // first run's record would be the thing lost.
            StepClock::default(),
        )
        .unwrap();

        recorded(ob.reach(Stage::Welcome).unwrap());
        let first = ob.start_over().unwrap().archived_to.unwrap();
        recorded(ob.reach(Stage::Welcome).unwrap());
        let second = ob.start_over().unwrap().archived_to.unwrap();

        assert_ne!(first, second, "the second archive must not be the first");
        assert!(first.exists() && second.exists(), "both must survive");
    }

    #[test]
    fn starting_over_on_a_machine_that_never_started_is_not_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        let restart = ob.start_over().unwrap();
        assert_eq!(
            restart,
            Restart {
                archived_to: None,
                entries_archived: 0,
                was_complete: false,
                will_be_redone: vec![],
            },
            "nothing to discard is the state it was already in"
        );
    }

    /// A clock that advances a millisecond per read.
    #[derive(Debug, Default)]
    struct StepClock {
        at: std::sync::atomic::AtomicU64,
    }

    impl Clock for StepClock {
        fn now_ms(&self) -> u64 {
            self.at.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
        }
    }

    #[test]
    fn an_entry_from_an_older_flow_is_carried_forward_not_called_damage() {
        // The real case that produced this. A journal written when first run had
        // a mod_selection stage, read by a build where that stage no longer
        // exists. The line is perfectly good JSON; it just names something gone.
        //
        // Before this, the reader collapsed "not JSON" and "JSON I cannot
        // interpret" into one flag, so a player mid-setup was told their journal
        // would not parse and that every stage which writes files had to be
        // reconciled. Nothing was wrong with it.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        std::fs::write(
            &path,
            concat!(
                r#"{"at_ms":1,"event":{"event":"reached","stage":"welcome"}}"#,
                "\n",
                r#"{"at_ms":2,"event":{"event":"satisfied","stage":"welcome","how":{"how":"acknowledged"}}}"#,
                "\n",
                // The stage that was removed.
                r#"{"at_ms":3,"event":{"event":"satisfied","stage":"mod_selection","how":{"how":"mods_chosen","packages":["x@1.0.0"],"conflicts_shown":false}}}"#,
                "\n",
                // A stage of an older first run.
                r#"{"at_ms":4,"event":{"event":"satisfied","stage":"system_check","how":{"how":"graphics","chosen":"balanced","recommended":null,"detected":null}}}"#,
                "\n",
                // And a line AFTER them, which must still be read. Stopping here
                // would silently discard real answers.
                r#"{"at_ms":5,"event":{"event":"reached","stage":"updates"}}"#,
                "\n",
            ),
        )
        .unwrap();

        let progress = Progress::read(&path).unwrap();
        assert!(
            !progress.is_truncated(),
            "a changed flow is not a damaged journal"
        );
        assert_eq!(
            progress.superseded(),
            &["mod_selection".to_string(), "system_check".to_string()],
            "the dropped stage must be named, not silently skipped"
        );
        assert_eq!(
            progress.entries().len(),
            3,
            "every readable entry survives, including the ones after the gap"
        );
        assert!(
            progress.was_reached(Stage::Updates),
            "an answer recorded after the superseded line must still count"
        );
    }

    /// An older flow wrote two lines for most stages, "reached" and then
    /// "satisfied". `mdlctl onboarding` lists the superseded stages, and
    /// listing one stage twice reads as two different answers lost.
    #[test]
    fn a_superseded_stage_is_named_once_however_many_lines_it_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        std::fs::write(
            &path,
            concat!(
                r#"{"at_ms":1,"event":{"event":"reached","stage":"welcome"}}"#,
                "\n",
                r#"{"at_ms":2,"event":{"event":"reached","stage":"migration_offer"}}"#,
                "\n",
                r#"{"at_ms":3,"event":{"event":"satisfied","stage":"migration_offer","how":{"how":"migration_declined"}}}"#,
                "\n",
                r#"{"at_ms":4,"event":{"event":"reached","stage":"mod_selection"}}"#,
                "\n",
                r#"{"at_ms":5,"event":{"event":"satisfied","stage":"mod_selection","how":{"how":"mods_chosen","packages":[],"conflicts_shown":false}}}"#,
                "\n",
                r#"{"at_ms":6,"event":{"event":"satisfied","stage":"migration_offer","how":{"how":"migration_declined"}}}"#,
                "\n",
            ),
        )
        .unwrap();

        let progress = Progress::read(&path).unwrap();
        assert_eq!(
            progress.superseded(),
            &["migration_offer".to_string(), "mod_selection".to_string()],
            "each superseded stage is named once, in the order it was first found"
        );
        assert_eq!(progress.entries().len(), 1, "only the welcome line is still a stage");
    }

    #[test]
    fn a_half_written_line_is_still_treated_as_truncation() {
        // The other half of the split. This one really does stop the journal
        // being evidence, and must keep doing so.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        std::fs::write(
            &path,
            concat!(
                r#"{"at_ms":1,"event":{"event":"reached","stage":"welcome"}}"#,
                "\n",
                r#"{"at_ms":2,"event":{"event":"satis"#,
            ),
        )
        .unwrap();

        let progress = Progress::read(&path).unwrap();
        assert!(
            progress.is_truncated(),
            "a line that is not JSON at all is a half-written append"
        );
        assert!(
            progress.superseded().is_empty(),
            "and must not be reported as a flow change"
        );
        assert_eq!(progress.entries().len(), 1);
    }

    #[test]
    fn both_writing_stages_refuse_without_their_before_marker() {
        // The contract the interface depends on, pinned here because the
        // interface is where it was broken. A wizard that drew preparation
        // without recording that it had been reached refused every task with
        // "call reach() first", which is a sentence written for a programmer
        // and shown to a player. Completion had the same gap one screen later.
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        walk_to_preparation(&mut ob);

        // Preparation, without the marker.
        assert_eq!(
            ob.record_task(PrepTask::WriteConfig).unwrap(),
            Advance::Refused(Refusal::NotReached {
                stage: Stage::Preparation
            }),
            "a task must not run before the stage is marked as entered"
        );

        // With it, in the order the interface now uses: show, then work.
        recorded(ob.reach(Stage::Preparation).unwrap());
        for task in PrepTask::ALL {
            recorded(ob.record_task(*task).unwrap());
        }
        recorded(
            ob.satisfy(Stage::Preparation, Satisfaction::Prepared)
                .unwrap(),
        );

        // Completion, without the marker.
        assert_eq!(
            ob.finish().unwrap(),
            Advance::Refused(Refusal::NotReached {
                stage: Stage::Completion
            }),
            "finishing must not be possible before the summary was shown"
        );

        // And with it, which is the whole flow reaching its end.
        recorded(ob.reach(Stage::Completion).unwrap());
        recorded(ob.finish().unwrap());
        assert!(ob.is_complete(), "the flow must be completable in this order");
    }

    #[test]
    fn the_updates_answer_is_recorded_and_survives_into_the_summary() {
        // Asked once, in the flow, and readable afterwards. A player who said
        // "ask me first" must never be updated silently because the answer was
        // written somewhere that does not survive.
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());

        assert_eq!(ob.summary().automatic_updates, None, "unasked is not false");
        assert!(ob.summary().absent().contains(&"automatic_updates"));

        recorded(ob.reach(Stage::Welcome).unwrap());
        recorded(
            ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged)
                .unwrap(),
        );
        recorded(ob.satisfy(Stage::Emulator, emulator()).unwrap());
        recorded(ob.satisfy(Stage::StockDisc, deluxe()).unwrap());
        recorded(ob.satisfy(Stage::BiosFolder, bios()).unwrap());
        recorded(ob.satisfy(Stage::MemoryCards, Satisfaction::CardsDeclined).unwrap());
        recorded(ob.satisfy(Stage::ControllerSetup, pad()).unwrap());
        recorded(ob.reach(Stage::Updates).unwrap());
        recorded(
            ob.satisfy(Stage::Updates, Satisfaction::Updates { automatic: false })
                .unwrap(),
        );
        assert_eq!(ob.summary().automatic_updates, Some(false));
        assert!(!ob.summary().absent().contains(&"automatic_updates"));

        // And it cannot be skipped: an update is done TO the machine.
        assert!(matches!(Stage::Updates.skip_rule(), SkipRule::Required { .. }));
    }
}

#[cfg(test)]
mod penguinscreen2_flow_tests {
    use super::*;
    use crate::supervisor::FixedClock;

    fn fresh(dir: &Path) -> Onboarding {
        Onboarding::open_at(dir, Environment::penguinscreen2(), FixedClock::new(1_000)).expect("open")
    }

    fn ok(a: Advance) {
        assert_eq!(a, Advance::Recorded, "expected a write");
    }

    fn built() -> Satisfaction {
        Satisfaction::DeluxeBuilt {
            stock: PathBuf::from("/games/Madden NFL 09 (USA).iso"),
            version: "0.6.1".into(),
            image: PathBuf::from("/data/library/versions/madden09/Madden 09 Deluxe v0.6.1.iso"),
            sha256: "a87c3118".into(),
        }
    }

    /// A PenguinScreen2 first run is the program, the stock disc, the BIOS
    /// folder, the optional memory cards, the controller and updates. Walked in
    /// order it reaches Ready and latches.
    #[test]
    fn a_penguinscreen2_first_run_has_no_migration_and_reaches_ready() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        let plan: Vec<Stage> = ob.plan().iter().map(|p| p.stage).collect();
        assert_eq!(
            plan,
            vec![
                Stage::Welcome,
                Stage::Emulator,
                Stage::StockDisc,
                Stage::BiosFolder,
                Stage::MemoryCards,
                Stage::ControllerSetup,
                Stage::Updates,
                Stage::Preparation,
                Stage::Completion,
            ]
        );
        for gone in ["game_verification", "migration_offer", "migration_copy", "system_check", "controls_profile"] {
            assert!(
                Stage::ALL.iter().all(|s| s.slug() != gone),
                "{gone} must not be part of a PenguinScreen2 first run"
            );
        }
        let via_profile = Onboarding::open_at(
            &dir.path().join("via-profile"),
            Environment::for_emulator(crate::game_profile::Emulator::PenguinScreen2),
            FixedClock::new(1),
        )
        .unwrap();
        assert_eq!(via_profile.plan(), ob.plan(), "the Madden window opens this same first run");

        ok(ob.reach(Stage::Welcome).unwrap());
        ok(ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged).unwrap());
        // Out of order is refused: the disc before the program.
        assert!(matches!(ob.satisfy(Stage::StockDisc, built()).unwrap(), Advance::Refused(Refusal::OutOfOrder { .. })));
        ok(ob.satisfy(Stage::Emulator, Satisfaction::EmulatorChosen { path: "/apps/PenguinScreen2.AppImage".into() }).unwrap());
        // The wrong evidence for a stage is refused.
        assert!(matches!(
            ob.satisfy(Stage::StockDisc, Satisfaction::BiosFolder { folder: "/b".into() }).unwrap(),
            Advance::Refused(Refusal::WrongEvidence { .. })
        ));
        ok(ob.satisfy(Stage::StockDisc, built()).unwrap());
        ok(ob.satisfy(Stage::BiosFolder, Satisfaction::BiosFolder { folder: "/users/p/PS2-BIOS".into() }).unwrap());
        ok(ob.satisfy(
            Stage::MemoryCards,
            Satisfaction::CardsCopied { from: "/users/p/.config/PCSX2/memcards".into(), copied: vec!["Mcd001.ps2".into()], kept: vec![], not_copied: vec![] },
        )
        .unwrap());
        ok(ob.satisfy(Stage::ControllerSetup, Satisfaction::NoController { because: "none plugged in".into() }).unwrap());
        ok(ob.satisfy(Stage::Updates, Satisfaction::Updates { automatic: false }).unwrap());
        ok(ob.reach(Stage::Preparation).unwrap());
        for t in PrepTask::ALL {
            ok(ob.record_task(*t).unwrap());
        }
        ok(ob.satisfy(Stage::Preparation, Satisfaction::Prepared).unwrap());
        ok(ob.reach(Stage::Completion).unwrap());
        ok(ob.finish().unwrap());
        assert!(ob.is_complete());

        let s = ob.summary();
        assert_eq!(s.deluxe_version.as_deref(), Some("0.6.1"));
        assert_eq!(s.bios_folder, Some(PathBuf::from("/users/p/PS2-BIOS")));
        assert_eq!(s.memory_cards, Some(vec!["Mcd001.ps2".to_string()]));
        assert_eq!(s.emulator, Some(PathBuf::from("/apps/PenguinScreen2.AppImage")));

        // Reopened: still complete, never shown again.
        let again = fresh(dir.path());
        assert!(matches!(again.next(), Next::AlreadyComplete { flow_version: FLOW_VERSION }));
    }

    /// The memory cards are optional: declining them still finishes.
    #[test]
    fn declining_the_memory_cards_still_finishes_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut ob = fresh(dir.path());
        assert!(Stage::MemoryCards.skip_rule().is_declinable());
        ok(ob.satisfy(Stage::Welcome, Satisfaction::Acknowledged).unwrap());
        ok(ob.satisfy(Stage::Emulator, Satisfaction::EmulatorChosen { path: "/a".into() }).unwrap());
        ok(ob.satisfy(Stage::StockDisc, built()).unwrap());
        ok(ob.satisfy(Stage::BiosFolder, Satisfaction::BiosFolder { folder: "/b".into() }).unwrap());
        // The flow waits on the cards question until it is answered.
        assert!(matches!(ob.next(), Next::Show { stage: Stage::MemoryCards, .. }));
        ok(ob.satisfy(Stage::MemoryCards, Satisfaction::CardsDeclined).unwrap());
        assert!(matches!(ob.next(), Next::Show { stage: Stage::ControllerSetup, .. }));
        assert_eq!(ob.summary().memory_cards, Some(Vec::new()));
    }

}
