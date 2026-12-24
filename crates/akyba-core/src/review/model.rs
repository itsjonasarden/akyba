//! The Review page's data, shared by the Mac's page, the phone and the logic beside this file: what
//! is being reviewed (a branch, against its base), how much of it you look at (a scope), the files and
//! turns it's made of, what you mean to tell the agent (To send), what a second agent found, and the
//! guide an agent wrote through it. The logic that fills these lives in the files beside this one.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::agents::Agent;

/// What a review is of: a branch in a checkout, measured against the branch it goes into. A pull
/// request's review is its head branch, checked out in a worktree of its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Subject {
    /// The repository's main checkout: what the review's saved state is kept under.
    pub repo: PathBuf,
    /// Where the branch is checked out (the repo itself, or a worktree).
    pub checkout: PathBuf,
    pub branch: String,
    /// The branch it goes into ("main"); its merge base is where the review starts.
    pub base: String,
    /// The pull request, when there is one.
    pub pull_request: Option<u64>,
}

/// How much of the branch is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Scope {
    /// Everything since the base, uncommitted changes included.
    #[default]
    WholeBranch,
    /// What the author's last turn changed.
    LastTurn,
    /// What changed since you last marked the review looked at (the turn it was at then).
    SinceLastLooked,
    /// What isn't committed yet.
    Uncommitted,
}

impl Scope {
    pub const ALL: [Self; 4] = [Self::WholeBranch, Self::LastTurn, Self::SinceLastLooked, Self::Uncommitted];

    /// Its words in the scope menu.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::WholeBranch => "Whole branch",
            Self::LastTurn => "Last turn",
            Self::SinceLastLooked => "Since I last looked",
            Self::Uncommitted => "Uncommitted",
        }
    }
}

/// What the diff in the middle shows: the scope, or one turn or commit picked in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shown {
    Scope(Scope),
    /// One turn of the author, by its number.
    Turn(u32),
    /// One commit, by its hash.
    Commit(String),
}

/// Two git revisions the diff is between; `to` of `None` is the working tree as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub from: String,
    pub to: Option<String>,
}

/// What a file is, for counting: tests, generated files and lock files are kept out of the lines left
/// and folded away under "Tests and generated".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileKind {
    Code,
    Test,
    Generated,
    Lockfile,
}

impl FileKind {
    /// Whether it's counted in the lines left and shown in the chapters.
    #[must_use]
    pub fn counted(self) -> bool {
        self == Self::Code
    }
}

/// One file of the review, as the sidebar and the lines left see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFile {
    pub path: String,
    /// Where it was before, for a file that moved or was renamed.
    pub moved_from: Option<String>,
    pub kind: FileKind,
    pub added: usize,
    pub removed: usize,
    pub status: FileStatus,
    /// Ticked as reviewed, and the file hasn't changed since.
    pub reviewed: bool,
}

impl ReviewFile {
    /// The lines it adds to the count of lines left: a moved file without other changes adds none.
    #[must_use]
    pub fn lines(&self) -> usize {
        self.added + self.removed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Moved,
}

/// One turn of the author agent on this branch: what it was asked, when, and the snapshots around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// Counted from 1, per branch, across panes and agents.
    pub number: u32,
    pub agent: Agent,
    /// When it ended, in seconds since 1970.
    pub ended: i64,
    /// What it was asked, as far as Akyba knows (the prompt typed, cut short).
    pub asked: Option<String>,
    /// The snapshot commits before and after it (`refs/akyba/review/...`).
    pub before: String,
    pub after: String,
    /// The files it changed.
    pub files: Vec<String>,
}

/// One commit on the branch past its base: what the Turns list shows for work done outside Akyba's
/// panes, where no turns were kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub hash: String,
    /// The first line of its message.
    pub subject: String,
    /// When it was committed, in seconds since 1970.
    pub time: i64,
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    /// The branch had it already when you last marked the review looked at.
    #[serde(default)]
    pub seen: bool,
}

/// Where a comment points.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Anchor {
    /// Lines of a file, on the new side or (`removed`) the old one. One-based, inclusive.
    Lines { path: String, start: usize, end: usize, removed: bool },
    /// A whole file.
    File { path: String },
    /// A commit, by its hash.
    Commit { hash: String },
    /// One of the author's turns.
    Turn { number: u32 },
    /// No place: a note on the whole review ("Squash before merging").
    Note,
}

/// Who wrote a comment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Author {
    You,
    /// A reviewer on GitHub, by login; their thread's id, to answer and resolve it.
    GitHub {
        login: String,
        thread: Option<String>,
    },
    /// A finding of a second agent's review, sent on.
    Finding {
        agent: Agent,
        id: String,
    },
}

/// Where a comment stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Delivery {
    /// In To send, not sent yet.
    Queued,
    /// Sent, waiting for the agent to be idle before it's pasted.
    Waiting { target: Target },
    /// Pasted into the agent, at the turn number it was then.
    Sent { target: Target, at: i64, turn: u32 },
    /// A later turn changed the lines it's about.
    Addressed { turn: u32 },
}

/// The pane a comment goes to: an agent working in the review's checkout.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    pub agent: Agent,
    /// The pane's tab id in this window, as a number (it changes across restarts; the agent and
    /// folder let a restarted Akyba find it again).
    pub tab: u64,
    pub checkout: PathBuf,
}

/// A comment for the agent, kept on disk until it's addressed or taken off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Unique within the review.
    pub id: String,
    pub author: Author,
    pub anchor: Anchor,
    /// The code commented on, as it was when written, to quote to the agent.
    pub code: Vec<String>,
    pub text: String,
    pub delivery: Delivery,
    /// When it was written, in seconds since 1970.
    pub written: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Confidence {
    /// The reviewer showed how it fails.
    Proven,
    WorthChecking,
}

/// One thing a second agent's review found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Stable across runs for the same problem at the same code (see `findings::fingerprint`), so a
    /// dismissed one never comes back.
    pub id: String,
    pub agent: Agent,
    pub path: String,
    pub line: usize,
    pub severity: Severity,
    pub confidence: Confidence,
    pub headline: String,
    /// How it fails: what input, what happens.
    pub scenario: String,
    pub state: FindingState,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FindingState {
    Open,
    /// Put in To send (its comment's id).
    Queued {
        comment: String,
    },
    Dismissed {
        reason: Option<String>,
    },
}

/// A second agent's review run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskState {
    Running { agent: Agent, started: i64 },
    Done { agent: Agent, head: String, findings: usize },
    Failed { agent: Agent, reason: String },
}

/// The guide an agent wrote for a branch, at one head commit.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Guide {
    /// The commit it was written for; a newer head writes it again.
    pub head: String,
    pub title: String,
    /// One or two sentences: what changed and why.
    pub summary: String,
    /// The path through the code, before and after, as short steps: each a code-ish label and a
    /// few words ("/orders/18", "Signed out"). Either may be empty.
    pub before: Vec<PathStep>,
    pub after: Vec<PathStep>,
    /// In reading order.
    pub chapters: Vec<Chapter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathStep {
    pub label: String,
    pub words: String,
    /// The step where it went wrong, marked red.
    #[serde(default)]
    pub wrong: bool,
    /// A step after the change that works as it did before, drawn fainter so what's new stands out.
    #[serde(default)]
    pub same: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    /// One sentence on what this part does.
    pub about: String,
    /// Its files, in the order to read them.
    pub files: Vec<String>,
}
