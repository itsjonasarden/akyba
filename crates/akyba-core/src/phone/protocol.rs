//! What a phone and Akyba say over the phone's WebSocket. Text frames are JSON messages tagged by
//! `type`; binary frames are a pane's terminal bytes, with the pane named in front ([`frame`]).
//!
//! A phone asks for the panes (`list`), opens one (`attach`): Akyba answers `attached` with the
//! terminal's size, then the bytes that draw its screen as it is, then its output as it comes. What
//! the phone types goes back as binary frames for a pane it has open. The list is sent again
//! whenever it changes, for as long as the phone is connected.

use serde::{Deserialize, Serialize};

use super::changes::{ChangedFile, Hunk};
use super::conversation::Turn;
use crate::agents::Agent;
use crate::agents::state::AgentState;
use crate::agents::waiting;

/// What a phone asks. Serialised too, by another Mac's Akyba linking to this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPhone {
    /// The first thing a paired phone says on connecting: its token. Nothing else is heard until
    /// it has, except [`FromPhone::Pair`].
    Hello { token: String },
    /// Asks to be allowed, naming itself; the person at the Mac answers. With the code Settings →
    /// Devices shows (scanned from its QR code), it's allowed at once; a wrong or old code asks as
    /// if there were none.
    Pair {
        name: String,
        #[serde(default)]
        code: Option<String>,
        /// A phone, or another Mac's Akyba linking to this one; a phone when left out.
        #[serde(default)]
        kind: super::pairing::DeviceKind,
    },
    /// Which Mac this is, from another Mac's Akyba once it's let in: the id its own `welcome` gives,
    /// so a Mac that's linked to and allowed in is known as one; and where it is on the tailnet, so
    /// one that's allowed in and not linked to isn't offered as another.
    Machine {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
    },
    /// The panes open on the Mac.
    List,
    /// Where to push to while the app isn't open: the relay's handles, and the key that seals what
    /// notifications say. A field left out stays as it was; an empty one is forgotten.
    RegisterPush {
        #[serde(default)]
        device: Option<String>,
        #[serde(default)]
        activity: Option<String>,
        #[serde(default)]
        activity_start: Option<String>,
        #[serde(default)]
        key: Option<String>,
        /// The phone's notification switches: when an agent needs you, when it's your turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        needs_you: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        your_turn: Option<bool>,
        /// And when an assistant has news.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assistants: Option<bool>,
    },
    /// The app went to the background: push to it as if it weren't connected.
    Away,
    /// The app is in front again.
    Here,
    /// A pane's screen and output, with the phone's own size in cells.
    Attach { pane: String, cols: u16, rows: u16 },
    /// No more of a pane's output.
    Detach { pane: String },
    /// Text pasted into a pane it has open or whose conversation it follows, marked as a paste
    /// when the program asked for that; with `submit`, Return after it, so the agent gets it as a
    /// message. `uploads` are files the phone sent before (with `insert` `none`), handed to the
    /// agent before the text in the order given. With an `id` (the phone's own, for one message),
    /// the Mac says what came of it in `delivery`; older phones send none and hear nothing.
    Paste {
        pane: String,
        text: String,
        #[serde(default)]
        submit: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uploads: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// The phone's size changed (it turned, its keyboard showed), or it came back to the front;
    /// the pane takes it.
    Resize { pane: String, cols: u16, rows: u16 },
    /// The phone stopped using a pane it still has open (it went to the background): the Mac's
    /// size again.
    Release { pane: String },
    /// Allows or refuses what the pane's agent asks permission for.
    Answer { pane: String, allow: bool },
    /// One of the answers the agent shows (`Waiting::choices`), by its key.
    Choose { pane: String, key: String },
    /// Sends the pane's pull request's failed checks to its agent, to find out why and fix them.
    FixCi { pane: String },
    /// Sends what reviewers left open on the pane's pull request to its agent.
    SendReviewComments { pane: String },
    /// Sends a check that failed in the pane's checkout (by its name) to its agent.
    SendCheckFailure { pane: String, check: String },
    /// Runs a check in the pane's checkout on the Mac, by its name, or all of them without one. It
    /// shows in the pane's `checks` as it runs and once it's done, as on the Mac.
    RunCheck {
        pane: String,
        #[serde(default)]
        check: Option<String>,
    },
    /// Carries on what stopped at its account's limit in the pane, in a new pane on another account
    /// of the same agent (by its id from the pane's `limit`).
    ContinueOn { pane: String, account: String },
    /// Puts the pane's `limit` or `near_limit` away, as the Mac's Not now does.
    LimitNotNow { pane: String },
    /// A new pane in a repo (by its id from `panes`), with an agent started in it or a plain shell;
    /// in one of the repo's groups (by its id) when `group` names one, else in its Ungrouped.
    NewPane {
        repo: String,
        agent: Option<String>,
        #[serde(default)]
        group: Option<String>,
        /// The agent's account to start on, by its id from `panes`' accounts; none: the Mac's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// Makes a group in a repo, named `name`; with `pane`, moves that pane into it.
    NewGroup {
        repo: String,
        name: String,
        #[serde(default)]
        pane: Option<String>,
    },
    /// Renames a group, by its id.
    RenameGroup { group: String, name: String },
    /// Deletes a group: its panes go to its repo's Ungrouped, still running.
    DeleteGroup { group: String },
    /// Moves a group to be its repo's `to`th (from 0, its Ungrouped not counted): the others keep
    /// their order around it. Only for a Mac whose `welcome` says `move_group`.
    MoveGroup { group: String, to: usize },
    /// Moves a pane into a group of its repo, or to its Ungrouped with no `group`.
    MovePane {
        pane: String,
        #[serde(default)]
        group: Option<String>,
    },
    /// A repo's open pull requests, as the Mac's Pull requests lists them.
    PullRequests { repo: String },
    /// Starts an agent on a pull request, as the Mac's Start does: its branch in a worktree of its
    /// own, a pane named after it, and the repo's first message for pull requests. `agent` names
    /// which, else the one the Mac starts; `group` puts the pane in one of the repo's groups.
    StartPullRequest {
        repo: String,
        number: u64,
        #[serde(default)]
        agent: Option<String>,
        #[serde(default)]
        group: Option<String>,
        /// The agent's account to start on, by its id from `panes`' accounts; none: the Mac's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The pane's changed files, uncommitted or since its branch began.
    Changes {
        pane: String,
        #[serde(default)]
        scope: DiffScope,
    },
    /// Asks the agent working in the pane's checkout (or a new one there) to resolve its conflicts,
    /// as the Mac's Resolve does. Answered by `failed` only when it can't.
    ResolveConflicts { pane: String },
    /// One changed file's diff; in one commit of the branch when `commit` names it.
    Diff {
        pane: String,
        path: String,
        #[serde(default)]
        scope: DiffScope,
        #[serde(default)]
        commit: Option<String>,
    },
    /// A page of the pane's conversation: the newest, or the one before the turn `before`.
    Conversation {
        pane: String,
        #[serde(default)]
        before: Option<String>,
        /// A subagent's own conversation instead of the pane's, by its id in `agents`.
        #[serde(default)]
        agent: Option<String>,
    },
    /// Follows a pane's conversation live (`follow: true`): the newest page now, then each turn
    /// that's new or changed. `false`, or detaching the pane, stops it.
    Chat { pane: String, follow: bool },
    /// Follows the conversations of the panes named, though they aren't open on the phone, so each
    /// is there before it's opened: for each, what the phone lacks at once (the turns after
    /// `since`, or the newest page as `chat`), then each turn that's new or changed as
    /// `chat_update`. Sent again, it adds the panes it names; `follow: false` stops them all. Only
    /// for a Mac whose `welcome` says `chats`.
    Chats {
        follow: bool,
        #[serde(default)]
        panes: Vec<ChatsPane>,
    },
    /// A file the conversation names, to open: relative to the pane's worktree, or absolute.
    File {
        pane: String,
        path: String,
        /// Reads a range, for a file too big to send whole (a video): from `offset`, `length` bytes
        /// (at most 4 MB).
        #[serde(default)]
        offset: Option<u64>,
        #[serde(default)]
        length: Option<u64>,
    },
    /// The slash commands the pane's agent takes.
    Commands { pane: String },
    /// A picture in the pane's conversation, by its id in a turn's `images`.
    Image { pane: String, id: String },
    /// A repo's tickets, as its Tickets panel lists them.
    Tickets { repo: String },
    /// Every automation, as the Mac's Automations lists them.
    Automations,
    /// Runs an automation now, by its id, as its Run now does.
    RunAutomation { id: String },
    /// Pauses an automation (`on` false) or resumes it.
    PauseAutomation { id: String, on: bool },
    /// Starts an agent on a ticket in a repo, as the Tickets panel does; `agent` names which, else
    /// the one the Mac starts.
    StartTicket {
        repo: String,
        key: String,
        #[serde(default)]
        agent: Option<String>,
        /// The agent's account to start on, by its id from `panes`' accounts; none: the Mac's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// A file coming for the pane: binary frames `up:<upload>` follow once it's ready.
    Upload {
        pane: String,
        upload: String,
        name: String,
        mime: String,
        size: u64,
        #[serde(default)]
        insert: Option<super::upload::Insert>,
        /// Kept exactly as it is, name and bytes, up to 1 GB, and a folder when `mime` says so
        /// (`folder`): what a linked Mac sends. Only to a Mac whose `welcome` takes it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exact: bool,
    },
    /// Every chunk is sent; `sha256` is the whole file's, in hex.
    UploadDone { upload: String, sha256: String },
    /// Stops an upload and removes what arrived.
    UploadCancel { upload: String },
    /// An upload taken off the message before it went: its file is removed.
    UploadRemove { upload: String },
    /// The iOS simulators booted on the Mac.
    Simulators,
    /// Starts (`watch: true`) or stops a simulator's frames, `width` pixels wide at most.
    Sim {
        udid: String,
        watch: bool,
        #[serde(default)]
        width: Option<u32>,
    },
    /// Touches a simulator: a tap, swipe, touch, button or text, in its points.
    SimInput {
        udid: String,
        #[serde(flatten)]
        input: super::simulators::Input,
    },
    /// Starts (`watch: true`) or stops the Mac's stats: CPU, memory, network, disk and heat.
    Stats { watch: bool },
    /// Starts `agent` (else the one the Mac starts) on work named by hand in a repo, as the Mac's
    /// New agent does with a typed name: a worktree of its own, set up, the agent started in it.
    StartNamed {
        repo: String,
        name: String,
        #[serde(default)]
        agent: Option<String>,
        /// The agent's account to start on, by its id from `panes`' accounts; none: the Mac's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// A folder of a repo's (or of one of its worktrees, `root`), `dir` relative to it.
    ListFiles {
        root: String,
        #[serde(default)]
        dir: String,
    },
    /// A file's text, to edit.
    ReadFile { root: String, path: String },
    /// Saves a file's text, unless it changed since `version` (none for a new file); with `format`,
    /// the repo's own formatter runs on it after, as format-on-save does.
    WriteFile {
        root: String,
        path: String,
        text: String,
        #[serde(default)]
        version: Option<String>,
        #[serde(default)]
        format: bool,
    },
    /// Starts (`watch: true`) or stops hearing of changes under a root.
    WatchFiles { root: String, watch: bool },
    /// Makes a file or folder, renames one (`to`: its new name) or moves one to the Trash.
    FileOp {
        root: String,
        op: super::repo_files::Op,
        path: String,
        #[serde(default)]
        to: Option<String>,
    },
    /// Stages (`on`) or unstages files under a root (paths from the repository's top).
    Stage { root: String, paths: Vec<String>, on: bool },
    /// Throws away the uncommitted changes to files under a root.
    Revert { root: String, paths: Vec<String> },
    /// Stages, reverts or puts back one change of a review under a root: `patch` is that hunk as a
    /// one-hunk unified diff.
    Hunk { root: String, op: super::repo_files::HunkOp, patch: String },
    /// Best of N in a repo: an attempt at `task` for each agent named, each in a worktree of its own.
    StartAttempts { repo: String, task: String, agents: Vec<String> },
    /// A repo's attempts, grouped by task, with what each changed (Compare attempts).
    Attempts { repo: String },
    /// Keeps attempt `number` of the group `stem`, archiving the group's others.
    KeepAttempt { repo: String, stem: String, number: usize },
    /// Starts or stops sending the Mac's plans' usage (Machines).
    Usage { watch: bool },
    /// Every automation with its runs, as the Mac keeps them (Machines).
    AutomationBook,
    /// Adds an automation, or replaces the one with its id: the Mac's own shape, schedule and all.
    SaveAutomation { automation: crate::agents::routines::Routine },
    /// Deletes an automation and its runs, by its id.
    DeleteAutomation { id: String },
    /// The assistants on the Mac; they come again whenever one changes, until the connection ends.
    Assistants,
    /// A page of an assistant's thread: the newest, or the one before message `before`. With
    /// `follow`, what's new in it comes as it's said; without, it no longer does.
    AssistantThread {
        assistant: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
        #[serde(default)]
        follow: bool,
    },
    /// Writes to an assistant, answering one of its messages when `reply_to` says which.
    AssistantSay {
        assistant: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<u64>,
    },
    /// Presses a button of the card in message `card`; `text` is an edited draft's words.
    AssistantAct {
        assistant: String,
        card: u64,
        act: crate::assistants::service::Act,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// What an assistant learned: its rules, and what it was told to remember.
    AssistantLearned { assistant: String },
    /// Turns a rule or a fact on or off, rewords it or deletes it, by its id.
    AssistantRule {
        assistant: String,
        rule: String,
        #[serde(flatten)]
        change: crate::assistants::learning::Change,
    },
    /// What an assistant does on its own, in words, with the versions of that and what else it could be
    /// asked.
    AssistantSetup { assistant: String },
    /// Changes something of that by hand; `assistant_setup` comes again.
    AssistantChange {
        assistant: String,
        #[serde(flatten)]
        change: AssistantChange,
    },
    /// Stops what an assistant does now, if it does anything.
    AssistantStop { assistant: String },
    /// Every assistant's settings and instructions, and the servers it could be given (Machines).
    AssistantBook,
    /// Saves an assistant's settings, the Mac's own shape; one without an id is made.
    SaveAssistant {
        assistant: Box<crate::assistants::Assistant>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instructions: Option<String>,
        /// The instructions are the person's words for it to take in now: it sets its jobs up from them
        /// and answers, and a new one does nothing else. Without it they're only kept, as from a device
        /// that saves as you type.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_words: bool,
        /// How it talks; without it that stays as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        personality: Option<crate::assistants::personality::Personality>,
        /// How long its messages are; without it that stays as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<crate::assistants::length::Length>,
    },
    /// Deletes an assistant and everything it has, by its id.
    DeleteAssistant { id: String },
    /// Asks for an assistant to move to the Mac that asks: it comes in parts.
    FetchAssistant { id: String },
    /// A part of an assistant moving to this Mac.
    AssistantPart(crate::assistants::bundle::Part),
    /// An assistant this Mac sent is there: it goes from here.
    AssistantArrived { transfer: String },
    /// An assistant this Mac sent wasn't taken, and why: it stays here.
    AssistantRefused { transfer: String, message: String },
    /// What a Changes list reads of a root; with `branch`, the branch's patch too.
    GitState {
        root: String,
        #[serde(default)]
        branch: bool,
    },
    /// Closes a pane, as its × does once the person said yes: its program stops.
    ClosePane { pane: String },
    /// The pane's branch as a review at `scope` (the whole branch when left out): its files with
    /// what's ticked, the lines left, its turns, To send and findings. Answered by `review`. With
    /// `commit`, the files are that commit's, as when a commit is picked on the Mac.
    Review {
        pane: String,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
        #[serde(default)]
        commit: Option<String>,
    },
    /// A comment on a line of the review (on the old side when `removed`), or on a whole file
    /// without one, into To send. Answered by `review` at `scope`.
    ReviewComment {
        pane: String,
        path: String,
        #[serde(default)]
        line: Option<usize>,
        #[serde(default)]
        removed: bool,
        text: String,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
    },
    /// Takes a comment out of To send.
    ReviewRemove {
        pane: String,
        id: String,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
    },
    /// Ticks a file as reviewed at the version it is now, or unticks it.
    ReviewMark {
        pane: String,
        path: String,
        reviewed: bool,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
    },
    /// Puts a finding in To send, or dismisses it for good, with a reason when one is given.
    ReviewFinding {
        pane: String,
        id: String,
        action: super::review::FindingAction,
        #[serde(default)]
        reason: Option<String>,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
    },
    /// Sends To send to the pane's agent as one message, pasted once the agent is idle. Answered by
    /// `review` at once (its comments `waiting`), and again once it's pasted (`sent`).
    ReviewSend {
        pane: String,
        #[serde(default = "whole_branch")]
        scope: DiffScope,
    },
}

/// A review's scope when a phone leaves it out: the whole branch, as the Mac's page opens.
fn whole_branch() -> DiffScope {
    DiffScope::Branch
}

/// Which changes a phone asks about: the Changes tab's two views, and the review's turn scopes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffScope {
    /// What isn't committed yet.
    #[default]
    Uncommitted,
    /// Everything since the branch left its base.
    Branch,
    /// What the author agent's last turn changed.
    LastTurn,
    /// What changed since the review was last marked looked at.
    SinceLastLooked,
}

/// A pane whose conversation a phone follows without having it open (`chats`), and the turn it
/// has the conversation up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatsPane {
    pub pane: String,
    /// The phone has every turn up to this one, of the session `session` (as pages say it): only
    /// those after it are sent. Without both, in another session, or when the conversation has no
    /// such turn, the newest page is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// What Akyba tells a phone.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    /// The token was good, or the phone was just allowed: everything else may follow. `mac` is
    /// the Mac's name.
    Welcome {
        mac: String,
        /// Which Mac this is, to tell two of the same name apart; left out by older Akybas.
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<super::stats::Machine>,
        /// Whether it takes `exact` uploads, for a linked Mac; left out by older Akybas.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        exact: bool,
        /// Whether it takes `move_group`, so groups can be put in another order; left out by
        /// older Akybas, which can't.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        move_group: bool,
        /// Whether it answers a WebSocket ping with a pong, so a phone can take an unanswered ping
        /// for a connection that's gone; left out by older Akybas, which drop it.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pong: bool,
        /// Whether it takes `chats`, following panes that aren't open; left out by older Akybas.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        chats: bool,
        /// Whether it answers a message with an `id` with `delivery`; left out by older Akybas,
        /// whose phones can only say a message was sent.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        delivery: bool,
    },
    /// The person at the Mac allowed the phone: its token, to keep and show every time.
    Paired { token: String },
    /// The person at the Mac said no, or no one answered in time.
    Refused,
    /// The phone isn't (or no longer) allowed: its token is unknown, or it said nothing first. It
    /// may ask with [`FromPhone::Pair`].
    Unpaired,
    /// Every repo open on the Mac and every pane in them; sent again whenever it changes.
    Panes {
        repos: Vec<Repo>,
        panes: Vec<Pane>,
        /// The agents this Mac can start (`claude`, `codex`), in the order its own menus offer them.
        agents: Vec<&'static str>,
        /// The one a new agent is unless asked otherwise: Settings' "Default agent", else the
        /// first one ready.
        default_agent: &'static str,
        /// Each agent's accounts, by the agent's name, when it has more than one: what a start may
        /// name as its `account`.
        #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        accounts: std::collections::BTreeMap<&'static str, Vec<AccountRow>>,
    },
    /// The pane is the phone's to watch; its screen follows, drawn at this size. `yours` when the
    /// size is this phone's (it set it), not the Mac's.
    Attached { pane: String, cols: u16, rows: u16, yours: bool },
    /// The pane's terminal changed size; what follows is drawn at the new one. `yours` as above:
    /// false once the pane is the Mac's again, or another phone took it.
    Resized { pane: String, cols: u16, rows: u16, yours: bool },
    /// The pane closed, or isn't there.
    Closed { pane: String },
    /// A pane the phone asked for opened.
    Opened { pane: String },
    /// What the phone asked for didn't happen, and why, in words for the person.
    Failed { message: String },
    /// What came of a message the phone sent with an `id` (`paste`), as the agent's own
    /// conversation shows it (`delivery::State::name`): `delivered`; `queued` or `waiting` while
    /// the agent works, followed by what came of it; `lost`, `elsewhere` (a subagent the pane on
    /// the Mac shows got it), `asking` (not typed: the agent shows a question), or `typed` (a
    /// shell, or no conversation to read).
    Delivery { id: String, pane: String, state: &'static str },
    /// A pane's changed files, at most `changes::MOST_FILES`; `truncated` when there were more.
    Changes {
        pane: String,
        scope: DiffScope,
        branch: Option<String>,
        files: Vec<ChangedFile>,
        truncated: bool,
        /// Conflicts a merge, rebase, cherry-pick or revert stopped on, while there are any.
        #[serde(skip_serializing_if = "Option::is_none")]
        conflicts: Option<ConflictsRow>,
    },
    /// One file's diff, cut at a hunk when it's long (`truncated`); `commit` when it's one commit's.
    Diff {
        pane: String,
        path: String,
        scope: DiffScope,
        #[serde(skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
        hunks: Vec<Hunk>,
        binary: bool,
        truncated: bool,
    },
    /// A pane's branch as a review at `scope` (`review::answer`): what it goes into, its files,
    /// the lines of code left to read and in all, the author's turns, the comments (To send and
    /// sent) and what a second agent's review found.
    Review {
        pane: String,
        scope: DiffScope,
        branch: String,
        base: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pull_request: Option<u64>,
        files: Vec<super::review::FileRow>,
        left: usize,
        total: usize,
        turns: Vec<super::review::TurnRow>,
        /// The commits no kept turn made: every commit past the base on a branch without turns.
        commits: Vec<super::review::CommitRow>,
        comments: Vec<super::review::CommentRow>,
        findings: Vec<super::review::FindingRow>,
        /// The turn the review was last marked looked at.
        #[serde(skip_serializing_if = "Option::is_none")]
        last_looked: Option<u32>,
        /// The commit whose files these are, when the phone asked for one.
        #[serde(skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
    },
    /// A page of the pane's conversation, oldest first; `earlier` is the `before` for the page
    /// before it, `null` at the start.
    Conversation {
        pane: String,
        agent: Option<&'static str>,
        turns: Vec<Turn>,
        earlier: Option<String>,
        truncated_turns: Vec<String>,
        /// The subagent whose conversation this is, when asked for one.
        #[serde(skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        /// Which of the pane's sessions the turns are from: ids are only the same within one.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// The newest page of a conversation a phone started following: the same as `conversation`.
    Chat {
        pane: String,
        agent: Option<&'static str>,
        turns: Vec<Turn>,
        earlier: Option<String>,
        truncated_turns: Vec<String>,
        /// The model (`Opus 5.5`) and the context used, in percent, when known.
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        context: Option<u8>,
        /// The subagents it started: running first, then newest.
        agents: Vec<super::subagents::Subagent>,
        /// Which of the pane's sessions the turns are from, as in `conversation`.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Turns new or changed in a followed conversation, oldest first: each replaces the turn with
    /// its id, or comes after the rest. `model`, `context` and `agents` come when they changed, the
    /// whole of each.
    ChatUpdate {
        pane: String,
        turns: Vec<Turn>,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        context: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agents: Option<Vec<super::subagents::Subagent>>,
    },
    /// A picture from the conversation: its kind and base64, or why not (`not_found`, `too_big`).
    Image {
        pane: String,
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
    },
    /// A repo's tickets, filtered as its Tickets panel is: none and no `tracker` without one
    /// connected. `loading` while they're read again; a second answer follows when they change.
    Tickets {
        repo: String,
        tracker: Option<String>,
        tickets: Vec<TicketRow>,
        loading: bool,
        /// What the tracker said when reading failed.
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Every automation, in the Mac's order.
    Automations { items: Vec<AutomationRow> },
    /// A repo's open pull requests, newest first; none and `error` when `gh` couldn't say.
    PullRequests {
        repo: String,
        items: Vec<PullRequestRow>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// An upload may start sending its chunks.
    UploadReady { upload: String },
    /// An upload arrived and was handed to the agent: `path` from the worktree, `attached` images
    /// pasted for it to attach.
    Uploaded { upload: String, path: String, attached: usize },
    /// An upload was refused or stopped, and removed.
    UploadFailed { upload: String, message: String },
    /// The simulators booted on the Mac, and whether the phone can touch them (Akyba's simulator
    /// helper is there and Xcode lets it in).
    Simulators { simulators: Vec<super::simulators::Simulator>, control: bool },
    /// Where an agent's finger just went on a simulator a phone watches, in its points: `kind`
    /// `tap` (at x, y) or `swipe` (from x, y to x2, y2), `by` the agent. The phone draws it fading.
    SimTouch {
        udid: String,
        kind: &'static str,
        x: f64,
        y: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        x2: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y2: Option<f64>,
        by: &'static str,
    },
    /// A folder's entries: folders first, each with git's word on it.
    Files { root: String, dir: String, entries: Vec<super::repo_files::Entry>, truncated: bool },
    /// A file's text and its version, which a save carries back.
    FileText { root: String, path: String, text: String, version: String },
    /// Saved, at this version; `text` when the formatter changed it.
    FileWritten {
        root: String,
        path: String,
        version: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// A repo's attempts, grouped by task, each with what it changed.
    Attempts { repo: String, groups: Vec<crate::agents::best_of::Attempts> },
    /// Each account's plan and how much of each limit is used: at once on `usage`, again when it
    /// changes.
    Usage { plans: Vec<crate::agents::usage::Plan> },
    /// Every automation with its newest runs, as the Mac keeps them; again after each change.
    /// `described` is each one's schedule in the Mac's words, by its id, for a Mac that can't read
    /// the schedule's shape; `open` is the pane its last run still has open, by its id.
    AutomationBook {
        book: crate::agents::routines::Book,
        described: std::collections::HashMap<String, String>,
        open: std::collections::HashMap<String, String>,
    },
    /// The assistants, at once on `assistants` and again whenever one changes.
    Assistants { items: Vec<crate::assistants::service::Row> },
    /// A page of an assistant's thread, oldest first, and whether older messages remain.
    AssistantThread { assistant: String, messages: Vec<crate::assistants::thread::Message>, more: bool },
    /// A message that's new in a followed thread, or whose card's state changed: it replaces the
    /// one with its id.
    AssistantMessage { assistant: String, message: crate::assistants::thread::Message },
    /// An assistant's rules and facts.
    AssistantLearned {
        assistant: String,
        rules: Vec<crate::assistants::learning::Rule>,
        memory: Vec<crate::assistants::learning::Fact>,
    },
    /// What an assistant does on its own, the versions of what it was told, newest first, what it could be
    /// asked, and whether it asks once a week what to remember.
    AssistantSetup {
        assistant: String,
        jobs: Vec<SetupJob>,
        versions: Vec<SetupVersion>,
        examples: Vec<&'static str>,
        asks_weekly: bool,
    },
    /// Something an assistant tells the person at once (`urgent`, or `action` when a call or a draft
    /// waits for them), to who asked for `assistants`: a linked Mac notifies with it.
    AssistantNews { assistant: String, kind: &'static str, title: String, body: String },
    /// Every assistant's settings and instructions, and the servers this Mac knows of.
    AssistantBook { items: Vec<KeptAssistant>, servers: Vec<crate::assistants::catalogue::Server> },
    /// A part of an assistant moving to the Mac that asked for it.
    AssistantPart(crate::assistants::bundle::Part),
    /// An assistant sent here arrived.
    AssistantArrived { transfer: String },
    /// An assistant sent here wasn't taken, and why.
    AssistantRefused { transfer: String, message: String },
    /// A root's git state, at once on `git_state` and again when files change under a watched root.
    GitState {
        root: String,
        #[serde(flatten)]
        state: super::repo_files::GitState,
    },
    /// Paths that changed under a watched root, relative to it.
    FilesChanged { root: String, paths: Vec<String> },
    /// The Mac's stats, at once on `stats` and then while watched.
    Stats(super::stats::Report),
    /// The slash commands the pane's agent takes, for the phone to type in; none without an agent.
    Commands { pane: String, agent: Option<&'static str>, commands: Vec<super::commands::Command> },
    /// A file the phone asked for: its kind, size and bytes in base64; or why not (`not_found`,
    /// `not_allowed`, `too_big`), with `path` as asked.
    File {
        pane: String,
        path: String,
        /// Where a range's `data` starts; `size` is then the whole file's.
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
    },
}

/// A change of what an assistant does, by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum AssistantChange {
    /// Runs a job once, now; what comes of it is said in the thread.
    Try {
        job: String,
    },
    Pause {
        job: String,
    },
    Resume {
        job: String,
    },
    /// Takes a job away.
    Remove {
        job: String,
    },
    /// Brings a version back.
    Restore {
        version: u64,
    },
    /// Whether it asks once a week what to remember.
    AskWeekly {
        on: bool,
    },
}

/// A job as it reads; nothing in it needs putting into words by the phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupJob {
    pub id: String,
    /// "What's on my list today"; quiet hours have none.
    pub what: String,
    /// "Weekdays at 09:00".
    pub when: String,
    pub on: bool,
    /// "Paused until Mon 28 Dec".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
    /// The server it waits for: its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<String>,
    /// "You asked for this in the chat, 18 Dec".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// Whether it can be run at once.
    pub can_try: bool,
    /// Its last runs, the newest first: when, and what came of it.
    pub runs: Vec<(String, String)>,
}

/// A version as it reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupVersion {
    pub version: u64,
    pub when: String,
    pub by: String,
    pub changed: String,
    /// Its text beside the one there is now.
    pub text: Vec<(crate::assistants::versions::Side, String)>,
    /// Its jobs beside those there are now, a line each.
    pub jobs: Vec<(crate::assistants::versions::Side, String)>,
}

/// An assistant as a linked Mac edits it: the Mac's own settings, and its instructions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeptAssistant {
    pub assistant: crate::assistants::Assistant,
    pub instructions: String,
    /// The level and the person's own text. A Mac from before it says none.
    #[serde(default)]
    pub personality: crate::assistants::personality::Personality,
    /// How long its messages are, and the person's own words. A Mac from before it says none: as it
    /// writes by itself.
    #[serde(default)]
    pub length: crate::assistants::length::Length,
}

/// A repo open on the Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repo {
    /// Its folder's path, which names it when the phone opens a pane there.
    pub id: String,
    /// Its folder's name.
    pub name: String,
    /// The tracker its tickets come from ("Jira", or "your trackers" with several), when one is
    /// connected: the phone offers the repo's tickets only then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker: Option<String>,
    /// Its groups, in the Mac's order; its Ungrouped isn't one of them. None when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GroupRow>,
    /// Whether the Mac can list its pull requests (`gh` is signed in).
    pub pull_requests: bool,
}

/// An automation as the phone lists it: an agent the Mac starts on a schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutomationRow {
    pub id: String,
    pub name: String,
    /// The repository it runs in, by its id in `panes`' repos (its folder).
    pub repo: String,
    /// Its schedule in words, as the Mac says it: "Weekdays at 09:00", "Every 6 hours".
    pub schedule: String,
    pub agent: &'static str,
    /// False while it's paused.
    pub on: bool,
    pub fresh_worktree: bool,
    /// When it runs next, in Unix seconds; none while paused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<i64>,
    /// Its newest run, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<LastRun>,
}

/// An automation's newest run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastRun {
    /// The time it was due, in Unix seconds.
    pub due: i64,
    /// `ran`, or `missed` when Akyba wasn't open then.
    pub state: &'static str,
    /// When it started, in Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ran: Option<i64>,
    /// The pane it opened, while that's still open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
}

/// Conflicts in a pane's checkout, as the Mac's Changes shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConflictsRow {
    /// `merge`, `rebase`, `cherry-pick` or `revert`; none when git left them without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<&'static str>,
    /// What stopped, in words: "A merge of main into abc-244 stopped on them."
    pub said: String,
    /// The conflicted files, from the repository's top.
    pub files: Vec<String>,
}

impl From<&crate::git::conflicts::Conflicts> for ConflictsRow {
    fn from(conflicts: &crate::git::conflicts::Conflicts) -> Self {
        Self {
            operation: conflicts.operation.map(crate::git::conflicts::Operation::command),
            said: conflicts.said.clone(),
            files: conflicts.files.clone(),
        }
    }
}

/// A group of panes in a repo, as the Mac's sidebar lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupRow {
    /// What names it in the messages that change it; it stays the same across restarts.
    pub id: String,
    pub name: String,
}

/// An open pull request as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestRow {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub branch: String,
    pub draft: bool,
    /// How its checks stand: `passing`, `failing`, `pending`, or `none` without checks.
    pub checks: &'static str,
    /// When it last changed, in Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<i64>,
    /// The pane already working on it, when one is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    /// Its page on GitHub.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Its description, whole, so the phone's search looks in the same words as the Mac's; left
    /// out when it has none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub body: String,
}

impl PullRequestRow {
    #[must_use]
    pub fn new(pull_request: &crate::git::open_pull_requests::OpenPullRequest, pane: Option<String>) -> Self {
        use crate::git::pull_request::ChecksState;
        Self {
            number: pull_request.number,
            title: pull_request.title.clone(),
            author: pull_request.author.clone(),
            branch: pull_request.branch.clone(),
            draft: pull_request.draft,
            checks: match pull_request.checks.state() {
                Some(ChecksState::Passed) => "passing",
                Some(ChecksState::Failed) => "failing",
                Some(ChecksState::Running) => "pending",
                None => "none",
            },
            updated: pull_request.updated,
            pane,
            url: pull_request.url.clone(),
            body: pull_request.body.clone(),
        }
    }
}

/// One of an agent's accounts on the Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    /// New agents start on it unless asked otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
}

/// A ticket as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TicketRow {
    /// `ABC-123`, `#12`: what starting it names.
    pub key: String,
    pub title: String,
    pub status: String,
    /// The status's colour in the tracker, `#rrggbb`; trackers without one say its `stage`
    /// instead (`to_do`, `doing`, `done`), for the phone to colour as Akyba does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<&'static str>,
    pub url: String,
    /// The tracker it comes from ("Jira").
    pub tracker: String,
    /// The pane already working on it, to open instead of starting another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
}

impl TicketRow {
    pub fn new(ticket: &crate::tracker::Ticket, pane: Option<String>) -> Self {
        use crate::tracker::Stage;
        let stage = match ticket.stage {
            _ if ticket.status_color.is_some() => None,
            Some(Stage::ToDo) => Some("to_do"),
            Some(Stage::Doing) => Some("doing"),
            Some(Stage::Done) => Some("done"),
            None => None,
        };
        Self {
            key: ticket.key().to_owned(),
            title: ticket.title.clone(),
            status: ticket.status.clone(),
            status_color: ticket.status_color.clone(),
            stage,
            url: ticket.url.clone(),
            tracker: ticket.source.clone(),
            pane,
        }
    }
}

/// One pane, as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pane {
    pub id: String,
    /// The id of the repo it's in.
    pub repo: String,
    pub name: String,
    pub state: &'static str,
    /// The agent running in it (`claude`, `codex`), when one is.
    pub agent: Option<&'static str>,
    /// What its agent waits for, when it does.
    pub waiting: Option<Waiting>,
    /// What the Mac shows beside it: ticket, pull request, preview, checks.
    pub details: Details,
    /// The dev servers it runs, opened from the phone through the tailnet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<Server>,
    /// Its agent's model (`Opus 5.5`) and context used, in percent, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<u8>,
    /// The id of the group it's in, when it's in one; none in its repo's Ungrouped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The account its agent runs on, when that agent has more than one on the Mac.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
}

/// A dev server a pane runs: its port on the Mac, and where the phone opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    pub port: u16,
    pub url: String,
}

/// What the Mac shows beside a pane, each part when there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Ticket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<PullRequest>,
    /// Checks run in the pane's checkout on the Mac (tests, lint), newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckRun>,
    /// Comments reviewers left open on the pull request; [`FromPhone::SendReviewComments`] sends
    /// them to the agent.
    #[serde(skip_serializing_if = "is_zero")]
    pub review_comments: usize,
    /// The pane's agent stopped at its account's limit, and who can carry on;
    /// [`FromPhone::ContinueOn`] does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitOffer>,
    /// The same before the limit is reached, past 90% of it. Apart from `limit`, which a phone
    /// that doesn't know this one reads as reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near_limit: Option<LimitOffer>,
}

/// An account that ran out, or nearly, and who can carry on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LimitOffer {
    /// The account that ran out, by name ("Work").
    pub from: String,
    /// Which limit, in words ("5-hour limit").
    pub limit: String,
    /// How much of it is used, in whole percent, while it's only near.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<u8>,
    /// When it starts again, for "It resets …" ("Friday at 02:00"), when that's known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets: Option<String>,
    /// The same agent's other accounts first, then other agents; empty when none can.
    pub to: Vec<CarryOn>,
}

/// Someone who can carry on: another account of the agent, or another agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CarryOn {
    /// For [`FromPhone::ContinueOn`]'s `account`.
    pub id: String,
    pub name: String,
    /// It starts a new conversation that reads the folder's changes, rather than going on with
    /// this one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub new: bool,
}

impl From<crate::agents::limits::Choice> for CarryOn {
    fn from(choice: crate::agents::limits::Choice) -> Self {
        Self { id: choice.id, name: choice.name, new: !choice.resumes }
    }
}

/// One of an agent's accounts: its id and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if passes a reference")]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The tracker's ticket the pane works on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ticket {
    /// What people call it (`ABC-123`).
    pub key: String,
    pub title: String,
    pub status: String,
    /// The status's colour in the tracker, `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_color: Option<String>,
    pub url: String,
}

/// The pane's pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `open`, `draft`, `merged` or `closed`.
    pub state: &'static str,
    /// Its checks all together: `passed`, `running` or `failed`; none when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<&'static str>,
    /// The checks that failed, by name; [`FromPhone::FixCi`] sends them to the agent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
}

/// A preview deployment the pull request's checks link to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub name: String,
    /// Where it is, once it deployed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A check run in the pane's checkout on the Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckRun {
    pub name: String,
    /// `running`, `passed` or `failed`.
    pub state: &'static str,
}

impl PullRequest {
    pub fn of(pr: &crate::git::pull_request::PullRequest) -> Self {
        use crate::git::pull_request::{ChecksState, PrState};
        Self {
            number: pr.number,
            title: pr.title.clone(),
            url: pr.url.clone(),
            state: match pr.state {
                PrState::Open => "open",
                PrState::Draft => "draft",
                PrState::Merged => "merged",
                PrState::Closed => "closed",
            },
            checks: pr.checks.state().map(|state| match state {
                ChecksState::Passed => "passed",
                ChecksState::Running => "running",
                ChecksState::Failed => "failed",
            }),
            failed: pr.checks.failed.iter().map(|check| check.name.clone()).collect(),
            preview: pr
                .preview
                .as_ref()
                .map(|preview| Preview { name: preview.name.clone(), url: preview.url.clone() }),
        }
    }
}

impl Ticket {
    pub fn of(ticket: &crate::tracker::Ticket) -> Self {
        Self {
            key: ticket.key().to_owned(),
            title: ticket.title.clone(),
            status: ticket.status.clone(),
            status_color: ticket.status_color.clone(),
            url: ticket.url.clone(),
        }
    }
}

/// What an agent waits for, as the phone shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Waiting {
    /// `permission`, `question`, `done` or `failed`. Only a permission can be answered with
    /// [`FromPhone::Answer`].
    pub kind: &'static str,
    /// In words: the tool and what it would do, the question, the end of the answer, the failure.
    pub text: String,
    /// The answers the agent offers on its screen, in its words and order: picked with
    /// [`FromPhone::Choose`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

/// An answer an agent offers, and the key that picks it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

impl Waiting {
    pub fn of(waiting: &waiting::Waiting) -> Self {
        match waiting {
            waiting::Waiting::Permission { tool, detail } => Self {
                kind: "permission",
                choices: Vec::new(),
                text: if detail.is_empty() { tool.clone() } else { format!("{tool}: {detail}") },
            },
            waiting::Waiting::Question(text) => Self { kind: "question", text: text.clone(), choices: Vec::new() },
            waiting::Waiting::Done(text) => {
                Self { kind: "done", text: text.clone().unwrap_or_default(), choices: Vec::new() }
            }
            waiting::Waiting::Failed(text) => Self { kind: "failed", text: text.clone(), choices: Vec::new() },
        }
    }
}

impl Waiting {
    /// With the answers the agent shows on `screen`, when it asks for permission or a choice.
    #[must_use]
    pub fn with_choices(mut self, screen: &[String]) -> Self {
        if matches!(self.kind, "permission" | "question") {
            self.choices = crate::agents::choices::choices(screen)
                .into_iter()
                .map(|choice| Choice { key: choice.key, label: choice.label })
                .collect();
        }
        self
    }

    /// Whether it asks something the agent's keys answer: a permission, or a question with answers
    /// to pick on its screen. What's typed then is taken as the answer (Codex's approvals take `y`,
    /// a picker a digit), so a message isn't typed into it. A question without answers is answered
    /// in words, so a message is its answer.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.kind == "permission" || (self.kind == "question" && !self.choices.is_empty())
    }

    /// What a pane waits for, as phones and conversation mode show it: what its hooks said, with
    /// the answers on its `screen`; else, when a selector is on the screen without a hook having
    /// said so (a question, a plan to approve, an older plugin, a subagent asking after the turn
    /// ended, a picker you opened with `/model`), that question and its answers.
    #[must_use]
    pub fn for_pane(waiting: Option<&waiting::Waiting>, screen: &[String]) -> Option<Self> {
        // A pane whose last word was a turn's end and that shows a selector now has been asked
        // something since: a subagent's permission after the main agent's turn ended, or a picker
        // you opened while it waited for a message. The screen says what, whether or not it rings.
        let stale = matches!(waiting, Some(waiting::Waiting::Done(_) | waiting::Waiting::Failed(_)))
            && crate::agents::choices::selector(screen).is_some();
        if let Some(waiting) = waiting.filter(|_| !stale) {
            return Some(Self::of(waiting).with_choices(screen));
        }
        let (question, choices) = crate::agents::choices::selector(screen)?;
        Some(Self {
            kind: "question",
            text: question,
            choices: choices.into_iter().map(|choice| Choice { key: choice.key, label: choice.label }).collect(),
        })
    }
}

/// An agent as the phone names it, and back.
pub fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Antigravity => "antigravity",
    }
}

pub fn agent_named(name: &str) -> Option<Agent> {
    Agent::ALL.into_iter().find(|agent| agent_name(*agent) == name)
}

/// An agent's state as the phone names it.
pub fn state_name(state: AgentState) -> &'static str {
    match state {
        AgentState::Shell => "shell",
        AgentState::Idle => "idle",
        AgentState::Working => "working",
        AgentState::NeedsYou => "needs_you",
        AgentState::YourTurn => "your_turn",
        AgentState::Error => "error",
    }
}

/// A pane's bytes as one binary frame: the length of the pane's id (one byte), the id, the bytes.
pub fn frame(pane: &str, bytes: &[u8]) -> Vec<u8> {
    let id = &pane.as_bytes()[..pane.len().min(255)];
    let mut frame = Vec::with_capacity(1 + id.len() + bytes.len());
    frame.push(u8::try_from(id.len()).unwrap_or(u8::MAX));
    frame.extend_from_slice(id);
    frame.extend_from_slice(bytes);
    frame
}

/// The pane and bytes of a binary frame; `None` when it's too short or the id isn't text.
pub fn unframe(frame: &[u8]) -> Option<(&str, &[u8])> {
    let (&length, rest) = frame.split_first()?;
    let length = usize::from(length);
    let id = std::str::from_utf8(rest.get(..length)?).ok()?;
    Some((id, &rest[length..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assistants_length_travels_as_its_personality_does() {
        use crate::assistants::length::{Length, Level};
        let assistant = serde_json::to_value(crate::assistants::Assistant::new(
            "a1".into(),
            "Ping",
            crate::agents::Agent::default(),
            0,
        ))
        .expect("an assistant");
        // A book from a Mac before it: as it writes by itself.
        let older =
            serde_json::json!({"assistant": assistant, "instructions": "", "personality": {"level": "balanced"}});
        let kept: KeptAssistant = serde_json::from_value(older).expect("an older book");
        assert_eq!(kept.length, Length::default());
        let own = Length { level: Level::Own, own: "Bullet points only.".into() };
        let sent = serde_json::to_value(KeptAssistant { length: own.clone(), ..kept.clone() }).expect("a book");
        assert_eq!(sent["length"], serde_json::json!({"level": "own", "own": "Bullet points only."}));
        let shortest = serde_json::to_value(KeptAssistant {
            length: Length { level: Level::Shortest, own: String::new() },
            ..kept
        })
        .expect("a book");
        assert_eq!(shortest["length"], serde_json::json!({"level": "shortest"}));
        // Saved without it, it stays as it is; with it, it's changed.
        let save = |length: serde_json::Value| {
            let mut message = serde_json::json!({"type": "save_assistant", "assistant": assistant});
            if !length.is_null() {
                message["length"] = length;
            }
            match serde_json::from_value::<FromPhone>(message).expect("a save") {
                FromPhone::SaveAssistant { length, .. } => length,
                other => panic!("not a save: {other:?}"),
            }
        };
        assert_eq!(save(serde_json::Value::Null), None);
        assert_eq!(
            save(serde_json::json!({"level": "short"})),
            Some(Length { level: Level::Short, own: String::new() })
        );
        assert_eq!(save(serde_json::json!({"level": "own", "own": "Bullet points only."})), Some(own));
    }

    #[test]
    fn a_picker_opened_after_a_turn_ended_is_a_question_for_every_agent() {
        use crate::agents::choices::tests::{
            ANTIGRAVITY_MODEL_PICKER, CLAUDE_MODEL_PICKER, CODEX_EFFORT_PICKER, CODEX_MODEL_PICKER,
        };
        let lines = |screen: &str| screen.lines().map(str::to_owned).collect::<Vec<_>>();
        let ended = waiting::Waiting::Done(Some("Fixed the badge.".into()));
        for picker in [CLAUDE_MODEL_PICKER, CODEX_MODEL_PICKER, CODEX_EFFORT_PICKER, ANTIGRAVITY_MODEL_PICKER] {
            for before in [Some(&ended), Some(&waiting::Waiting::Done(None)), None] {
                let shown = Waiting::for_pane(before, &lines(picker)).expect("the picker");
                assert_eq!(shown.kind, "question", "{picker}");
                assert!(shown.choices.len() >= 2, "{picker}");
                assert!(
                    shown.choices.iter().any(|choice| choice.label.contains('✔') || choice.label.contains("(current)")),
                    "{picker}"
                );
            }
        }
        // Once it's closed, the turn's end shows again.
        let idle = lines("⏺ Fixed the badge.\n\n╭────╮\n│ > │\n╰────╯\n  ? for shortcuts");
        assert_eq!(Waiting::for_pane(Some(&ended), &idle).map(|shown| shown.kind), Some("done"));
        // A permission its hook asked for keeps its words, with the answers on screen.
        let permission = waiting::Waiting::Permission { tool: "Bash".into(), detail: "pnpm test".into() };
        let asked = lines("Do you want to proceed?\n❯ 1. Yes\n  2. No");
        assert_eq!(Waiting::for_pane(Some(&permission), &asked).map(|shown| shown.kind), Some("permission"));
    }

    #[test]
    fn reads_pairing_from_phones_and_macs() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"pair","name":"Sam's iPhone"}"#),
            Some(FromPhone::Pair {
                name: "Sam's iPhone".into(),
                code: None,
                kind: super::super::pairing::DeviceKind::Phone
            })
        );
        assert_eq!(
            read(r#"{"type":"pair","name":"Sam's iPhone","code":"ABCDEFGHIJKLMNOP"}"#),
            Some(FromPhone::Pair {
                name: "Sam's iPhone".into(),
                code: Some("ABCDEFGHIJKLMNOP".into()),
                kind: super::super::pairing::DeviceKind::Phone
            })
        );
        assert_eq!(
            read(r#"{"type":"pair","name":"Studio","kind":"mac"}"#),
            Some(FromPhone::Pair { name: "Studio".into(), code: None, kind: super::super::pairing::DeviceKind::Mac })
        );
        assert_eq!(read(r#"{"type":"stats","watch":true}"#), Some(FromPhone::Stats { watch: true }));
    }

    #[test]
    fn carries_attempts_both_ways() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(
                r#"{"type":"start_attempts","repo":"/code/acme-api","task":"Add retries","agents":["claude","codex"]}"#
            ),
            Some(FromPhone::StartAttempts {
                repo: "/code/acme-api".into(),
                task: "Add retries".into(),
                agents: vec!["claude".into(), "codex".into()]
            })
        );
        assert_eq!(
            read(r#"{"type":"keep_attempt","repo":"/code/acme-api","stem":"add-retries","number":2}"#),
            Some(FromPhone::KeepAttempt { repo: "/code/acme-api".into(), stem: "add-retries".into(), number: 2 })
        );
        let worktree = crate::git::worktrees::Worktree {
            path: "/code/acme-api-add-retries-try-1".into(),
            branch: Some("add-retries-try-1".into()),
            main: false,
            missing: false,
        };
        let groups = vec![crate::agents::best_of::Attempts {
            group: crate::agents::best_of::Group { stem: "add-retries".into(), attempts: vec![(1, worktree)] },
            outcomes: vec![crate::agents::best_of::Outcome {
                files: vec![crate::agents::best_of::FileChange { path: "src/a.ts".into(), added: 3, removed: 1 }],
                commits: 1,
            }],
        }];
        let sent = serde_json::to_value(ToPhone::Attempts { repo: "/code/acme-api".into(), groups: groups.clone() })
            .expect("serialises");
        assert_eq!(
            serde_json::from_value::<Vec<crate::agents::best_of::Attempts>>(sent["groups"].clone()).expect("back"),
            groups
        );
    }

    #[test]
    fn carries_a_macs_plans() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"usage","watch":true}"#), Some(FromPhone::Usage { watch: true }));
        let plans = vec![crate::agents::usage::Plan {
            agent: "claude".into(),
            account: "main".into(),
            name: None,
            also: Vec::new(),
            limits: vec![crate::agents::usage::Limit {
                label: "Session".into(),
                percent: 42.,
                resets_at: Some(1_797_000_000),
            }],
        }];
        let sent = serde_json::to_string(&ToPhone::Usage { plans }).expect("serialises");
        assert_eq!(
            sent,
            r#"{"type":"usage","plans":[{"agent":"claude","account":"main","limits":[{"label":"Session","percent":42.0,"resets_at":1797000000}]}]}"#
        );
    }

    /// The accounts that share a plan are said only when there are some, and a Mac on either side of
    /// the change reads the other.
    #[test]
    fn a_plan_says_who_shares_it_and_older_macs_still_read_it() {
        use crate::agents::usage::Plan;
        // A plan as Macs read it before `also`.
        #[derive(serde::Deserialize)]
        struct Older {
            account: String,
            name: Option<String>,
        }
        for agent in ["claude", "codex"] {
            let older = format!(r#"{{"agent":"{agent}","account":"main","name":"Main and Work","limits":[]}}"#);
            let mut plan: Plan = serde_json::from_str(&older).expect("an older Mac's plan");
            assert!(plan.also.is_empty(), "{agent}");
            assert_eq!(serde_json::to_string(&plan).expect("serialises"), older, "left out when empty");
            plan.also = vec!["a1".into()];
            let sent = serde_json::to_string(&plan).expect("serialises");
            assert!(sent.contains(r#""also":["a1"]"#), "{sent}");
            assert_eq!(serde_json::from_str::<Plan>(&sent).expect("read back"), plan);
            let read: Older = serde_json::from_str(&sent).expect("an older Mac reads it");
            assert_eq!((read.account.as_str(), read.name.as_deref()), ("main", Some("Main and Work")));
        }
    }

    #[test]
    fn carries_what_an_assistant_does_in_words_and_its_changes() {
        use crate::assistants::versions::Side;
        let sent = |message: &ToPhone| serde_json::to_string(message).expect("serialises");
        let setup = ToPhone::AssistantSetup {
            assistant: "asst-1".into(),
            jobs: vec![SetupJob {
                id: "j1".into(),
                what: "what's on my list".into(),
                when: "Weekdays at 09:00".into(),
                on: true,
                paused: None,
                waits_for: None,
                asked: None,
                can_try: true,
                runs: vec![("Today at 09:00".into(), "Nothing to say: nothing is late".into())],
            }],
            versions: vec![SetupVersion {
                version: 2,
                when: "Today at 08:00".into(),
                by: "Changed by you".into(),
                changed: "New words".into(),
                text: vec![(Side::Both, "My list ".into()), (Side::Then, "at nine.".into())],
                jobs: Vec::new(),
            }],
            examples: vec!["Remind me at 17:00 to write down what I did"],
            asks_weekly: true,
        };
        assert_eq!(
            sent(&setup),
            r#"{"type":"assistant_setup","assistant":"asst-1","jobs":[{"id":"j1","what":"what's on my list","when":"Weekdays at 09:00","on":true,"can_try":true,"runs":[["Today at 09:00","Nothing to say: nothing is late"]]}],"versions":[{"version":2,"when":"Today at 08:00","by":"Changed by you","changed":"New words","text":[["both","My list "],["then","at nine."]],"jobs":[]}],"examples":["Remind me at 17:00 to write down what I did"],"asks_weekly":true}"#
        );
        for (text, change) in [
            (r#""op":"try","job":"j1""#, AssistantChange::Try { job: "j1".into() }),
            (r#""op":"pause","job":"j1""#, AssistantChange::Pause { job: "j1".into() }),
            (r#""op":"resume","job":"j1""#, AssistantChange::Resume { job: "j1".into() }),
            (r#""op":"remove","job":"j1""#, AssistantChange::Remove { job: "j1".into() }),
            (r#""op":"restore","version":2"#, AssistantChange::Restore { version: 2 }),
            (r#""op":"ask_weekly","on":false"#, AssistantChange::AskWeekly { on: false }),
        ] {
            let text = format!(r#"{{"type":"assistant_change","assistant":"asst-1",{text}}}"#);
            let read: FromPhone = serde_json::from_str(&text).expect("reads");
            assert_eq!(read, FromPhone::AssistantChange { assistant: "asst-1".into(), change });
        }
    }

    #[test]
    fn carries_a_macs_automations_as_it_keeps_them() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        let saved = read(
            r#"{"type":"save_automation","automation":{"id":"r1","name":"Morning check","folder":"/code/acme-api","prompt":"Run the tests","schedule":{"kind":"daily","at":"09:00"}}}"#,
        );
        let Some(FromPhone::SaveAutomation { automation }) = saved else { panic!("reads save_automation") };
        assert_eq!((automation.id.as_str(), automation.on), ("r1", true));
        assert_eq!(
            read(r#"{"type":"delete_automation","id":"r1"}"#),
            Some(FromPhone::DeleteAutomation { id: "r1".into() })
        );
        assert_eq!(read(r#"{"type":"automation_book"}"#), Some(FromPhone::AutomationBook));
        let book = crate::agents::routines::Book { routines: vec![automation], ..Default::default() };
        let sent = serde_json::to_string(&ToPhone::AutomationBook {
            book: book.clone(),
            described: std::collections::HashMap::new(),
            open: std::collections::HashMap::new(),
        })
        .expect("serialises");
        let back: serde_json::Value = serde_json::from_str(&sent).expect("json");
        assert_eq!(back["type"], "automation_book");
        assert_eq!(
            serde_json::from_value::<crate::agents::routines::Book>(back["book"].clone()).expect("a book"),
            book
        );
    }

    #[test]
    fn a_draft_sent_after_an_edit_comes_again_with_the_words_that_went() {
        use crate::assistants::thread::{Card, CardState, From, Thread, news};
        let sent = |message: &ToPhone| serde_json::to_string(message).expect("json");
        let dir = tempfile::tempdir().expect("a temp dir");
        let thread = Thread::at(&dir.path().join("thread.jsonl"));
        let card = |text: &str| Card::Draft { action: 1, to: "Sam".into(), text: text.into() };
        thread.say(From::Assistant, "A draft to Sam", Some(card("On it.")), None, 5).expect("said");
        let before = thread.messages();
        thread.mark_sent(1, CardState::Sent, Some(card("On it today.")), 6).expect("marked");
        let mut news = news(&before, &thread.messages());
        let message = news.pop().expect("the card changed");
        assert_eq!(
            sent(&ToPhone::AssistantMessage { assistant: "asst-1".into(), message }),
            r#"{"type":"assistant_message","assistant":"asst-1","message":{"id":1,"at":5,"from":"assistant","text":"A draft to Sam","card":{"kind":"draft","action":1,"to":"Sam","text":"On it today."},"state":"sent"}}"#
        );
    }

    #[test]
    fn assistants_go_both_ways() {
        use crate::assistants::learning::{Change, Fact, Kind, Rule};
        use crate::assistants::service::{Act, Row};
        use crate::assistants::thread::{Card, CardState, From, Message};
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"assistants"}"#), Some(FromPhone::Assistants));
        assert_eq!(
            read(r#"{"type":"assistant_thread","assistant":"asst-1","before":12,"follow":true}"#),
            Some(FromPhone::AssistantThread { assistant: "asst-1".into(), before: Some(12), follow: true })
        );
        assert_eq!(
            read(r#"{"type":"assistant_say","assistant":"asst-1","text":"Anything new?","reply_to":3}"#),
            Some(FromPhone::AssistantSay {
                assistant: "asst-1".into(),
                text: "Anything new?".into(),
                reply_to: Some(3)
            })
        );
        assert_eq!(
            read(r#"{"type":"assistant_act","assistant":"asst-1","card":4,"act":"edit","text":"On it."}"#),
            Some(FromPhone::AssistantAct {
                assistant: "asst-1".into(),
                card: 4,
                act: Act::Edit,
                text: Some("On it.".into())
            })
        );
        let rule = |change| FromPhone::AssistantRule { assistant: "asst-1".into(), rule: "r1".into(), change };
        assert_eq!(
            read(r#"{"type":"assistant_rule","assistant":"asst-1","rule":"r1","op":"edit","text":"No newsletters."}"#),
            Some(rule(Change::Edit { text: "No newsletters.".into() }))
        );
        assert_eq!(
            read(r#"{"type":"assistant_rule","assistant":"asst-1","rule":"r1","op":"off"}"#),
            Some(rule(Change::Off))
        );
        // These are the examples ProtocolTests.swift decodes.
        let sent = |message: &ToPhone| serde_json::to_string(message).expect("serialises");
        let row = Row {
            id: "asst-1".into(),
            name: "Spool".into(),
            persona: "spool".into(),
            agent: Agent::Codex,
            on: true,
            working: false,
            doing: None,
            unread: 2,
            waiting: 1,
            checked: Some(1_797_238_800),
            problem: None,
            next_digest: Some(1_797_242_400),
            mood: crate::assistants::persona::Mood::NeedsYou,
            napping: false,
        };
        assert_eq!(
            sent(&ToPhone::Assistants { items: vec![row] }),
            r#"{"type":"assistants","items":[{"id":"asst-1","name":"Spool","persona":"spool","agent":"codex","on":true,"working":false,"unread":2,"waiting":1,"checked":1797238800,"next_digest":1797242400,"mood":"needs_you"}]}"#
        );
        let draft = Message {
            id: 4,
            at: 1_797_238_800,
            from: From::Assistant,
            text: "A draft to Sam".into(),
            card: Some(Card::Draft { action: 1, to: "Sam".into(), text: "On it: ABC-123.".into() }),
            state: Some(CardState::Sent),
            reply_to: Some(3),
        };
        assert_eq!(
            sent(&ToPhone::AssistantThread { assistant: "asst-1".into(), messages: vec![draft], more: true }),
            r#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":4,"at":1797238800,"from":"assistant","text":"A draft to Sam","card":{"kind":"draft","action":1,"to":"Sam","text":"On it: ABC-123."},"state":"sent","reply_to":3}],"more":true}"#
        );
        let learned = ToPhone::AssistantLearned {
            assistant: "asst-1".into(),
            rules: vec![Rule {
                id: "r1".into(),
                text: "No newsletters.".into(),
                kind: Kind::Mute,
                scope: Some("Mail".into()),
                at: 1_797_238_800,
                why: "stop telling me about the newsletter".into(),
                from_message: 2,
                on: true,
            }],
            memory: vec![Fact {
                id: "m1".into(),
                date: "2026-12-14".into(),
                text: "sam@example.com runs releases".into(),
                on: false,
            }],
        };
        assert_eq!(
            sent(&learned),
            r#"{"type":"assistant_learned","assistant":"asst-1","rules":[{"id":"r1","text":"No newsletters.","kind":"mute","scope":"Mail","at":1797238800,"why":"stop telling me about the newsletter","from_message":2,"on":true}],"memory":[{"id":"m1","date":"2026-12-14","text":"sam@example.com runs releases","on":false}]}"#
        );
    }

    #[test]
    fn reads_and_writes_a_linked_macs_files() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"list_files","root":"/code/acme-api"}"#),
            Some(FromPhone::ListFiles { root: "/code/acme-api".into(), dir: String::new() })
        );
        assert_eq!(
            read(r#"{"type":"write_file","root":"/r","path":"a.ts","text":"x","version":"v1","format":true}"#),
            Some(FromPhone::WriteFile {
                root: "/r".into(),
                path: "a.ts".into(),
                text: "x".into(),
                version: Some("v1".into()),
                format: true
            })
        );
        assert_eq!(
            read(r#"{"type":"file_op","root":"/r","op":"rename","path":"a.ts","to":"b.ts"}"#),
            Some(FromPhone::FileOp {
                root: "/r".into(),
                op: super::super::repo_files::Op::Rename,
                path: "a.ts".into(),
                to: Some("b.ts".into())
            })
        );
        assert_eq!(
            read(r#"{"type":"stage","root":"/r","paths":["a.ts"],"on":true}"#),
            Some(FromPhone::Stage { root: "/r".into(), paths: vec!["a.ts".into()], on: true })
        );
        let written = ToPhone::FileWritten { root: "/r".into(), path: "a.ts".into(), version: "v2".into(), text: None };
        assert_eq!(
            serde_json::to_string(&written).expect("serialises"),
            r#"{"type":"file_written","root":"/r","path":"a.ts","version":"v2"}"#
        );
    }

    #[test]
    fn reads_chats() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(
                r#"{"type":"chats","follow":true,"panes":[{"pane":"1-2","since":"a4-0","session":"s1"},{"pane":"1-3"}]}"#
            ),
            Some(FromPhone::Chats {
                follow: true,
                panes: vec![
                    ChatsPane { pane: "1-2".into(), since: Some("a4-0".into()), session: Some("s1".into()) },
                    ChatsPane { pane: "1-3".into(), since: None, session: None }
                ]
            })
        );
        assert_eq!(
            read(r#"{"type":"chats","follow":false}"#),
            Some(FromPhone::Chats { follow: false, panes: Vec::new() })
        );
    }

    #[test]
    fn reads_a_phones_notification_switches() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        // A phone from before them sends none; a field the Mac doesn't know yet is passed over, as
        // 0.7.1 passes over these.
        assert_eq!(
            read(r#"{"type":"register_push","device":"h1","from_later":true}"#),
            Some(FromPhone::RegisterPush {
                device: Some("h1".into()),
                activity: None,
                activity_start: None,
                key: None,
                needs_you: None,
                your_turn: None,
                assistants: None,
            })
        );
        assert_eq!(
            read(r#"{"type":"register_push","needs_you":true,"your_turn":false,"assistants":false}"#),
            Some(FromPhone::RegisterPush {
                device: None,
                activity: None,
                activity_start: None,
                key: None,
                needs_you: Some(true),
                your_turn: Some(false),
                assistants: Some(false),
            })
        );
    }

    #[test]
    fn reads_what_phones_send() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"list"}"#), Some(FromPhone::List));
        assert_eq!(read(r#"{"type":"away"}"#), Some(FromPhone::Away));
        assert_eq!(
            read(r#"{"type":"register_push","device":"h1","key":"k"}"#),
            Some(FromPhone::RegisterPush {
                device: Some("h1".into()),
                activity: None,
                activity_start: None,
                key: Some("k".into()),
                needs_you: None,
                your_turn: None,
                assistants: None,
            })
        );
        assert_eq!(read(r#"{"type":"hello","token":"ab12"}"#), Some(FromPhone::Hello { token: "ab12".into() }));
        assert_eq!(
            read(r#"{"type":"attach","pane":"1-2","cols":44,"rows":30}"#),
            Some(FromPhone::Attach { pane: "1-2".into(), cols: 44, rows: 30 })
        );
        assert_eq!(read(r#"{"type":"detach","pane":"1-2"}"#), Some(FromPhone::Detach { pane: "1-2".into() }));
        assert_eq!(read(r#"{"type":"commands","pane":"1-2"}"#), Some(FromPhone::Commands { pane: "1-2".into() }));
        assert_eq!(read(r#"{"type":"simulators"}"#), Some(FromPhone::Simulators));
        assert_eq!(
            read(
                r#"{"type":"upload","pane":"1-2","upload":"u1","name":"IMG_1.HEIC","mime":"image/heic","size":10,"insert":"attach"}"#
            ),
            Some(FromPhone::Upload {
                pane: "1-2".into(),
                upload: "u1".into(),
                name: "IMG_1.HEIC".into(),
                mime: "image/heic".into(),
                size: 10,
                insert: Some(super::super::upload::Insert::Attach),
                exact: false
            })
        );
        assert_eq!(
            read(r#"{"type":"upload_done","upload":"u1","sha256":"ab"}"#),
            Some(FromPhone::UploadDone { upload: "u1".into(), sha256: "ab".into() })
        );
        assert_eq!(
            read(r#"{"type":"image","pane":"1-2","id":"u1/0"}"#),
            Some(FromPhone::Image { pane: "1-2".into(), id: "u1/0".into() })
        );
        assert_eq!(
            read(r#"{"type":"sim_input","udid":"AAAA-1111","action":"tap","x":10,"y":20}"#),
            Some(FromPhone::SimInput {
                udid: "AAAA-1111".into(),
                input: super::super::simulators::Input::Tap { x: 10.0, y: 20.0 }
            })
        );
        assert_eq!(
            read(r#"{"type":"sim","udid":"AAAA-1111","watch":true,"width":900}"#),
            Some(FromPhone::Sim { udid: "AAAA-1111".into(), watch: true, width: Some(900) })
        );
        assert_eq!(
            read(r#"{"type":"file","pane":"1-2","path":"src/badge.tsx"}"#),
            Some(FromPhone::File { pane: "1-2".into(), path: "src/badge.tsx".into(), offset: None, length: None })
        );
        assert_eq!(
            read(r#"{"type":"chat","pane":"1-2","follow":true}"#),
            Some(FromPhone::Chat { pane: "1-2".into(), follow: true })
        );
        assert_eq!(
            read(r#"{"type":"resize","pane":"1-2","cols":60,"rows":20}"#),
            Some(FromPhone::Resize { pane: "1-2".into(), cols: 60, rows: 20 })
        );
        assert_eq!(read(r#"{"type":"release","pane":"1-2"}"#), Some(FromPhone::Release { pane: "1-2".into() }));
        assert_eq!(
            read(r#"{"type":"answer","pane":"1-2","allow":true}"#),
            Some(FromPhone::Answer { pane: "1-2".into(), allow: true })
        );
        assert_eq!(
            read(r#"{"type":"choose","pane":"1-2","key":"esc"}"#),
            Some(FromPhone::Choose { pane: "1-2".into(), key: "esc".into() })
        );
        assert_eq!(
            read(r#"{"type":"new_pane","repo":"/code/acme-web","agent":"codex"}"#),
            Some(FromPhone::NewPane {
                repo: "/code/acme-web".into(),
                agent: Some("codex".into()),
                group: None,
                account: None
            })
        );
        assert_eq!(
            read(r#"{"type":"new_pane","repo":"/code/acme-web"}"#),
            Some(FromPhone::NewPane { repo: "/code/acme-web".into(), agent: None, group: None, account: None })
        );
        assert_eq!(read(r#"{"type":"rm -rf"}"#), None);
        assert_eq!(read("not json"), None);
    }

    #[test]
    fn only_a_permission_or_a_question_asks() {
        let screen: Vec<String> = Vec::new();
        let asks = |waiting: waiting::Waiting| Waiting::for_pane(Some(&waiting), &screen).is_some_and(|it| it.asks());
        assert!(asks(waiting::Waiting::Permission { tool: "Bash".into(), detail: "ls".into() }));
        assert!(!asks(waiting::Waiting::Question("Which one?".into())), "answered in words, by the message");
        let choice = |key: &str, label: &str| Choice { key: key.into(), label: label.into() };
        let picker = Waiting {
            kind: "question",
            text: "Which one?".into(),
            choices: vec![choice("1", "Postgres"), choice("2", "SQLite")],
        };
        assert!(picker.asks(), "a digit would pick one");
        assert!(!asks(waiting::Waiting::Done(Some("Done.".into()))), "a turn's end waits for a message");
        assert!(!asks(waiting::Waiting::Failed("The turn failed.".into())));
    }

    #[test]
    fn reads_messages_with_uploads_in_their_order() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        let paste = |submit, id: Option<&str>| FromPhone::Paste {
            pane: "1-2".into(),
            text: "fix it".into(),
            submit,
            uploads: Vec::new(),
            id: id.map(str::to_owned),
        };
        assert_eq!(read(r#"{"type":"paste","pane":"1-2","text":"fix it"}"#), Some(paste(false, None)));
        assert_eq!(read(r#"{"type":"paste","pane":"1-2","text":"fix it","submit":true}"#), Some(paste(true, None)));
        // A message the phone wants to hear about.
        assert_eq!(
            read(r#"{"type":"paste","pane":"1-2","text":"fix it","submit":true,"id":"m1"}"#),
            Some(paste(true, Some("m1")))
        );
        assert_eq!(
            serde_json::to_string(&ToPhone::Delivery { id: "m1".into(), pane: "1-2".into(), state: "queued" })
                .expect("json"),
            r#"{"type":"delivery","id":"m1","pane":"1-2","state":"queued"}"#
        );
        assert_eq!(
            read(r#"{"type":"paste","pane":"1-2","text":"read these","submit":true,"uploads":["u2","u1"]}"#),
            Some(FromPhone::Paste {
                pane: "1-2".into(),
                text: "read these".into(),
                submit: true,
                uploads: vec!["u2".into(), "u1".into()],
                id: None
            })
        );
        assert_eq!(
            read(r#"{"type":"upload_remove","upload":"u1"}"#),
            Some(FromPhone::UploadRemove { upload: "u1".into() })
        );
    }

    #[test]
    fn writes_what_phones_read() {
        let panes = ToPhone::Panes {
            repos: vec![Repo {
                id: "/code/acme-web".into(),
                name: "acme-web".into(),
                tracker: None,
                groups: Vec::new(),
                pull_requests: false,
            }],
            panes: vec![Pane {
                id: "1-2".into(),
                repo: "/code/acme-web".into(),
                name: "ABC-123".into(),
                state: "needs_you",
                agent: Some("claude"),
                waiting: Some(Waiting {
                    kind: "permission",
                    text: "Bash: pnpm db:migrate".into(),
                    choices: Vec::new(),
                }),
                details: Details::default(),
                servers: Vec::new(),
                model: Some("Opus 5.5".into()),
                context: Some(10),
                group: None,
                account: None,
            }],
            agents: vec!["claude", "codex"],
            default_agent: "claude",
            accounts: std::collections::BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_string(&panes).expect("serialises"),
            concat!(
                r#"{"type":"panes","repos":[{"id":"/code/acme-web","name":"acme-web","pull_requests":false}],"#,
                r#""panes":[{"id":"1-2","repo":"/code/acme-web","name":"ABC-123","state":"needs_you","agent":"claude","#,
                r#""waiting":{"kind":"permission","text":"Bash: pnpm db:migrate"},"details":{},"model":"Opus 5.5","context":10}],"agents":["claude","codex"],"default_agent":"claude"}"#
            )
        );
        assert_eq!(serde_json::to_string(&ToPhone::Unpaired).expect("serialises"), r#"{"type":"unpaired"}"#);
        let stats = super::super::stats::Stats {
            cpu: Some(23),
            thermal: Some(super::super::stats::Thermal::Serious),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&ToPhone::Stats(super::super::stats::Report { stats, readings: Vec::new() }))
                .expect("serialises"),
            r#"{"type":"stats","cpu":23,"thermal":"serious"}"#
        );
        assert_eq!(
            serde_json::to_string(&ToPhone::Welcome {
                mac: "Studio".into(),
                machine: None,
                exact: false,
                move_group: false,
                pong: false,
                chats: false,
                delivery: false
            })
            .expect("serialises"),
            r#"{"type":"welcome","mac":"Studio"}"#
        );
        assert_eq!(
            serde_json::to_string(&ToPhone::Welcome {
                mac: "Studio".into(),
                machine: None,
                exact: false,
                move_group: false,
                pong: true,
                chats: true,
                delivery: false
            })
            .expect("serialises"),
            r#"{"type":"welcome","mac":"Studio","pong":true,"chats":true}"#
        );
        let machine = super::super::stats::Machine {
            id: "a1b2c3d4e5f60718".into(),
            model: Some("Mac mini".into()),
            os: Some("macOS 26.1".into()),
        };
        assert_eq!(
            serde_json::to_string(&ToPhone::Welcome {
                mac: "Studio".into(),
                machine: Some(machine),
                exact: false,
                move_group: false,
                pong: false,
                chats: false,
                delivery: false
            })
            .expect("serialises"),
            r#"{"type":"welcome","mac":"Studio","machine":{"id":"a1b2c3d4e5f60718","model":"Mac mini","os":"macOS 26.1"}}"#
        );
        let attached = ToPhone::Attached { pane: "1-2".into(), cols: 44, rows: 30, yours: true };
        assert_eq!(
            serde_json::to_string(&attached).expect("serialises"),
            r#"{"type":"attached","pane":"1-2","cols":44,"rows":30,"yours":true}"#
        );
    }

    #[test]
    fn automations_go_both_ways() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"automations"}"#), Some(FromPhone::Automations));
        assert_eq!(read(r#"{"type":"run_automation","id":"a1"}"#), Some(FromPhone::RunAutomation { id: "a1".into() }));
        assert_eq!(
            read(r#"{"type":"pause_automation","id":"a1","on":false}"#),
            Some(FromPhone::PauseAutomation { id: "a1".into(), on: false })
        );
        let list = ToPhone::Automations {
            items: vec![AutomationRow {
                id: "a1".into(),
                name: "Morning dependency check".into(),
                repo: "/code/acme-web".into(),
                schedule: "Weekdays at 09:00".into(),
                agent: "claude",
                on: true,
                fresh_worktree: true,
                next: Some(1_797_238_800),
                last: Some(LastRun { due: 1_797_152_400, state: "missed", ran: None, pane: None }),
            }],
        };
        assert_eq!(
            serde_json::to_string(&list).expect("serialises"),
            concat!(
                r#"{"type":"automations","items":[{"id":"a1","name":"Morning dependency check","#,
                r#""repo":"/code/acme-web","schedule":"Weekdays at 09:00","agent":"claude","on":true,"#,
                r#""fresh_worktree":true,"next":1797238800,"last":{"due":1797152400,"state":"missed"}}]}"#
            )
        );
    }

    #[test]
    fn conflicts_go_both_ways() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"resolve_conflicts","pane":"1-2"}"#),
            Some(FromPhone::ResolveConflicts { pane: "1-2".into() })
        );
        let row = ConflictsRow {
            operation: Some("merge"),
            said: "A merge of main into abc-244 stopped on them.".into(),
            files: vec!["src/a.ts".into()],
        };
        assert_eq!(
            serde_json::to_string(&row).expect("serialises"),
            r#"{"operation":"merge","said":"A merge of main into abc-244 stopped on them.","files":["src/a.ts"]}"#
        );
    }

    #[test]
    fn groups_and_pull_requests_go_both_ways() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"new_pane","repo":"/code/acme-web","agent":"claude","group":"g1"}"#),
            Some(FromPhone::NewPane {
                repo: "/code/acme-web".into(),
                agent: Some("claude".into()),
                group: Some("g1".into()),
                account: None
            })
        );
        assert_eq!(
            read(r#"{"type":"new_group","repo":"/code/acme-web","name":"Billing","pane":"1-2"}"#),
            Some(FromPhone::NewGroup {
                repo: "/code/acme-web".into(),
                name: "Billing".into(),
                pane: Some("1-2".into())
            })
        );
        assert_eq!(
            read(r#"{"type":"rename_group","group":"g1","name":"Payments"}"#),
            Some(FromPhone::RenameGroup { group: "g1".into(), name: "Payments".into() })
        );
        assert_eq!(
            read(r#"{"type":"delete_group","group":"g1"}"#),
            Some(FromPhone::DeleteGroup { group: "g1".into() })
        );
        assert_eq!(
            read(r#"{"type":"move_group","group":"g1","to":0}"#),
            Some(FromPhone::MoveGroup { group: "g1".into(), to: 0 })
        );
        assert_eq!(
            read(r#"{"type":"move_pane","pane":"1-2","group":null}"#),
            Some(FromPhone::MovePane { pane: "1-2".into(), group: None })
        );
        assert_eq!(
            read(r#"{"type":"pull_requests","repo":"/code/acme-web"}"#),
            Some(FromPhone::PullRequests { repo: "/code/acme-web".into() })
        );
        assert_eq!(
            read(r#"{"type":"start_pull_request","repo":"/code/acme-web","number":168}"#),
            Some(FromPhone::StartPullRequest {
                repo: "/code/acme-web".into(),
                number: 168,
                agent: None,
                group: None,
                account: None
            })
        );
        let repo = Repo {
            id: "/code/acme-web".into(),
            name: "acme-web".into(),
            tracker: None,
            groups: vec![GroupRow { id: "g1".into(), name: "Billing".into() }],
            pull_requests: true,
        };
        assert_eq!(
            serde_json::to_string(&repo).expect("serialises"),
            r#"{"id":"/code/acme-web","name":"acme-web","groups":[{"id":"g1","name":"Billing"}],"pull_requests":true}"#
        );
        let pull_request = crate::git::open_pull_requests::OpenPullRequest {
            number: 168,
            title: "Filter on every list page".into(),
            url: "https://github.com/acme/acme-web/pull/168".into(),
            author: "riley-acme".into(),
            branch: "abc-244-list-filters".into(),
            draft: false,
            checks: crate::git::pull_request::Checks { passed: 3, ..Default::default() },
            updated: Some(1_797_000_000),
            body: "Adds a filter to every list page.".into(),
        };
        let listed = ToPhone::PullRequests {
            repo: "/code/acme-web".into(),
            items: vec![PullRequestRow::new(&pull_request, Some("1-2".into()))],
            error: None,
        };
        assert_eq!(
            serde_json::to_string(&listed).expect("serialises"),
            concat!(
                r#"{"type":"pull_requests","repo":"/code/acme-web","items":[{"number":168,"title":"Filter on every list page","#,
                r#""author":"riley-acme","branch":"abc-244-list-filters","draft":false,"checks":"passing","updated":1797000000,"pane":"1-2","#,
                r#""url":"https://github.com/acme/acme-web/pull/168","body":"Adds a filter to every list page."}]}"#
            )
        );
    }

    #[test]
    fn reads_requests_for_a_panes_changes_and_conversation() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"changes","pane":"1-2"}"#),
            Some(FromPhone::Changes { pane: "1-2".into(), scope: DiffScope::Uncommitted })
        );
        assert_eq!(
            read(r#"{"type":"diff","pane":"1-2","path":"src/a.ts","scope":"branch"}"#),
            Some(FromPhone::Diff {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                scope: DiffScope::Branch,
                commit: None
            })
        );
        assert_eq!(
            read(r#"{"type":"conversation","pane":"1-2","before":"t-118"}"#),
            Some(FromPhone::Conversation { pane: "1-2".into(), before: Some("t-118".into()), agent: None })
        );
        assert_eq!(
            read(r#"{"type":"conversation","pane":"1-2"}"#),
            Some(FromPhone::Conversation { pane: "1-2".into(), before: None, agent: None })
        );
        assert_eq!(
            read(r#"{"type":"conversation","pane":"1-2","agent":"a7f"}"#),
            Some(FromPhone::Conversation { pane: "1-2".into(), before: None, agent: Some("a7f".into()) })
        );
    }

    #[test]
    fn reads_what_a_phone_does_to_a_review() {
        use super::super::review::FindingAction;
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"review","pane":"1-2"}"#),
            Some(FromPhone::Review { pane: "1-2".into(), scope: DiffScope::Branch, commit: None })
        );
        assert_eq!(
            read(r#"{"type":"review","pane":"1-2","scope":"last_turn"}"#),
            Some(FromPhone::Review { pane: "1-2".into(), scope: DiffScope::LastTurn, commit: None })
        );
        // One commit of a branch without turns, and a file's diff in it.
        assert_eq!(
            read(r#"{"type":"review","pane":"1-2","commit":"a1b2c3d"}"#),
            Some(FromPhone::Review { pane: "1-2".into(), scope: DiffScope::Branch, commit: Some("a1b2c3d".into()) })
        );
        assert_eq!(
            read(r#"{"type":"diff","pane":"1-2","path":"src/a.ts","scope":"branch","commit":"a1b2c3d"}"#),
            Some(FromPhone::Diff {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                scope: DiffScope::Branch,
                commit: Some("a1b2c3d".into())
            })
        );
        assert_eq!(
            read(r#"{"type":"diff","pane":"1-2","path":"src/a.ts","scope":"since_last_looked"}"#),
            Some(FromPhone::Diff {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                scope: DiffScope::SinceLastLooked,
                commit: None
            })
        );
        assert_eq!(
            read(r#"{"type":"review_comment","pane":"1-2","path":"src/a.ts","line":12,"removed":true,"text":"Why?"}"#),
            Some(FromPhone::ReviewComment {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                line: Some(12),
                removed: true,
                text: "Why?".into(),
                scope: DiffScope::Branch,
            })
        );
        // On the whole file: no line.
        assert_eq!(
            read(r#"{"type":"review_comment","pane":"1-2","path":"src/a.ts","text":"Split it","scope":"uncommitted"}"#),
            Some(FromPhone::ReviewComment {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                line: None,
                removed: false,
                text: "Split it".into(),
                scope: DiffScope::Uncommitted,
            })
        );
        assert_eq!(
            read(r#"{"type":"review_mark","pane":"1-2","path":"src/a.ts","reviewed":true}"#),
            Some(FromPhone::ReviewMark {
                pane: "1-2".into(),
                path: "src/a.ts".into(),
                reviewed: true,
                scope: DiffScope::Branch
            })
        );
        assert_eq!(
            read(r#"{"type":"review_finding","pane":"1-2","id":"f1","action":"dismiss","reason":"Not reachable"}"#),
            Some(FromPhone::ReviewFinding {
                pane: "1-2".into(),
                id: "f1".into(),
                action: FindingAction::Dismiss,
                reason: Some("Not reachable".into()),
                scope: DiffScope::Branch,
            })
        );
        assert_eq!(
            read(r#"{"type":"review_finding","pane":"1-2","id":"f1","action":"send"}"#),
            Some(FromPhone::ReviewFinding {
                pane: "1-2".into(),
                id: "f1".into(),
                action: FindingAction::Send,
                reason: None,
                scope: DiffScope::Branch,
            })
        );
        assert_eq!(read(r#"{"type":"review_finding","pane":"1-2","id":"f1","action":"explode"}"#), None);
        assert_eq!(
            read(r#"{"type":"review_remove","pane":"1-2","id":"c3"}"#),
            Some(FromPhone::ReviewRemove { pane: "1-2".into(), id: "c3".into(), scope: DiffScope::Branch })
        );
        assert_eq!(
            read(r#"{"type":"review_send","pane":"1-2","scope":"branch"}"#),
            Some(FromPhone::ReviewSend { pane: "1-2".into(), scope: DiffScope::Branch })
        );
    }

    #[test]
    fn reads_ticket_requests() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(
            read(r#"{"type":"tickets","repo":"/code/acme-web"}"#),
            Some(FromPhone::Tickets { repo: "/code/acme-web".into() })
        );
        assert_eq!(
            read(r#"{"type":"start_ticket","repo":"/code/acme-web","key":"ABC-123","agent":"codex","account":"work"}"#),
            Some(FromPhone::StartTicket {
                repo: "/code/acme-web".into(),
                key: "ABC-123".into(),
                agent: Some("codex".into()),
                account: Some("work".into())
            })
        );
        assert_eq!(
            read(r#"{"type":"start_ticket","repo":"/code/acme-web","key":"ABC-123"}"#),
            Some(FromPhone::StartTicket {
                repo: "/code/acme-web".into(),
                key: "ABC-123".into(),
                agent: None,
                account: None
            })
        );
    }

    #[test]
    fn writes_a_repos_tickets() {
        let ticket = crate::tracker::Ticket {
            id: "a1".into(),
            key: "ABC-123".into(),
            title: "Fix the login redirect".into(),
            status: "in progress".into(),
            status_color: None,
            source: "Linear".into(),
            stage: Some(crate::tracker::Stage::Doing),
            url: "https://tickets.example.com/ABC-123".into(),
            group: None,
            list: None,
            priority: None,
            tags: Vec::new(),
            due: None,
        };
        let tickets = ToPhone::Tickets {
            repo: "/code/acme-web".into(),
            tracker: Some("Linear".into()),
            tickets: vec![TicketRow::new(&ticket, Some("1-2".into()))],
            loading: false,
            error: None,
        };
        assert_eq!(
            serde_json::to_value(tickets).expect("json"),
            serde_json::json!({"type": "tickets", "repo": "/code/acme-web", "tracker": "Linear", "loading": false,
                "tickets": [{"key": "ABC-123", "title": "Fix the login redirect", "status": "in progress",
                    "stage": "doing", "url": "https://tickets.example.com/ABC-123", "tracker": "Linear", "pane": "1-2"}]})
        );
        let coloured = crate::tracker::Ticket { status_color: Some("#5f55ee".into()), ..ticket };
        let row = serde_json::to_value(TicketRow::new(&coloured, None)).expect("json");
        assert_eq!((row["status_color"].as_str(), row.get("stage"), row.get("pane")), (Some("#5f55ee"), None, None));
        let none = ToPhone::Tickets {
            repo: "/code/acme-web".into(),
            tracker: None,
            tickets: Vec::new(),
            loading: false,
            error: None,
        };
        assert_eq!(serde_json::to_value(none).expect("json")["tracker"], serde_json::Value::Null);
    }

    #[test]
    fn writes_changes_diffs_and_conversations() {
        let changes = ToPhone::Changes {
            pane: "1-2".into(),
            scope: DiffScope::Uncommitted,
            branch: Some("abc-123-fix-login".into()),
            files: vec![ChangedFile {
                path: "src/a.ts".into(),
                state: "modified",
                from: None,
                added: 2,
                removed: 1,
                binary: false,
            }],
            truncated: false,
            conflicts: None,
        };
        assert_eq!(
            serde_json::to_value(changes).expect("json"),
            serde_json::json!({"type": "changes", "pane": "1-2", "scope": "uncommitted",
                "branch": "abc-123-fix-login", "truncated": false,
                "files": [{"path": "src/a.ts", "state": "modified", "added": 2, "removed": 1}]})
        );
        let diff = ToPhone::Diff {
            pane: "1-2".into(),
            path: "src/a.ts".into(),
            scope: DiffScope::Branch,
            commit: Some("a1b2c3d".into()),
            hunks: vec![Hunk {
                header: "@@ -1 +1 @@".into(),
                lines: vec![super::super::changes::Line { kind: "added", old: None, new: Some(1), text: "x".into() }],
            }],
            binary: false,
            truncated: false,
        };
        assert_eq!(
            serde_json::to_value(&diff).expect("json")["hunks"][0]["lines"][0],
            serde_json::json!({"kind": "added", "old": null, "new": 1, "text": "x"})
        );
        assert_eq!(serde_json::to_value(&diff).expect("json")["commit"], "a1b2c3d");
        let conversation = ToPhone::Conversation {
            pane: "1-2".into(),
            agent: Some("codex"),
            turns: vec![Turn {
                id: "c-2".into(),
                who: "you",
                text: "Fix the login redirect".into(),
                at: None,
                images: Vec::new(),
                call: None,
                agent: None,
            }],
            earlier: None,
            truncated_turns: Vec::new(),
            agent_id: None,
            session: None,
        };
        assert_eq!(
            serde_json::to_value(conversation).expect("json"),
            serde_json::json!({"type": "conversation", "pane": "1-2", "agent": "codex", "earlier": null,
                "truncated_turns": [], "turns": [{"id": "c-2", "who": "you", "text": "Fix the login redirect", "at": null}]})
        );
        let update =
            ToPhone::ChatUpdate { pane: "1-2".into(), turns: Vec::new(), model: None, context: None, agents: None };
        assert_eq!(
            serde_json::to_value(update).expect("json"),
            serde_json::json!({"type": "chat_update", "pane": "1-2", "turns": []})
        );
    }

    #[test]
    fn says_what_an_agent_waits_for_in_words() {
        let permission = waiting::Waiting::Permission { tool: "Bash".into(), detail: "pnpm db:migrate".into() };
        assert_eq!(
            Waiting::of(&permission),
            Waiting { kind: "permission", text: "Bash: pnpm db:migrate".into(), choices: Vec::new() }
        );
        let screen = ["Do you want to proceed?".to_owned(), "❯ 1. Yes".to_owned(), "  2. No (esc)".to_owned()];
        assert_eq!(
            Waiting::of(&permission).with_choices(&screen).choices,
            [Choice { key: "1".into(), label: "Yes".into() }, Choice { key: "esc".into(), label: "No".into() }]
        );
        let bare = waiting::Waiting::Permission { tool: "linear".into(), detail: String::new() };
        assert_eq!(Waiting::of(&bare).text, "linear");
        assert_eq!(
            Waiting::of(&waiting::Waiting::Done(None)),
            Waiting { kind: "done", text: String::new(), choices: Vec::new() }
        );
    }

    #[test]
    fn names_agents_both_ways() {
        for agent in Agent::ALL {
            assert_eq!(agent_named(agent_name(agent)), Some(agent));
        }
        assert_eq!(agent_named("vim"), None);
    }

    #[test]
    fn writes_a_panes_details_leaving_out_what_it_has_none_of() {
        let details = Details {
            pull_request: Some(PullRequest {
                number: 42,
                title: "Apple Pay in checkout".into(),
                url: "https://github.com/acme/acme-web/pull/42".into(),
                state: "open",
                checks: Some("failed"),
                failed: vec!["test".into()],
                preview: Some(Preview {
                    name: "preview".into(),
                    url: Some("https://acme-web-pr-42.example.app".into()),
                }),
            }),
            review_comments: 2,
            ..Details::default()
        };
        assert_eq!(
            serde_json::to_string(&details).expect("serialises"),
            concat!(
                r#"{"pull_request":{"number":42,"title":"Apple Pay in checkout","url":"https://github.com/acme/acme-web/pull/42","#,
                r#""state":"open","checks":"failed","failed":["test"],"#,
                r#""preview":{"name":"preview","url":"https://acme-web-pr-42.example.app"}},"review_comments":2}"#
            )
        );
        assert_eq!(serde_json::to_string(&Details::default()).expect("serialises"), "{}");
        let limited = Details {
            limit: Some(LimitOffer {
                from: "Work".into(),
                limit: "5-hour limit".into(),
                used: None,
                resets: Some("Friday at 02:00".into()),
                to: vec![
                    CarryOn { id: "main".into(), name: "Main".into(), new: false },
                    CarryOn { id: "codex/main".into(), name: "Codex".into(), new: true },
                ],
            }),
            ..Details::default()
        };
        assert_eq!(
            serde_json::to_string(&limited).expect("serialises"),
            concat!(
                r#"{"limit":{"from":"Work","limit":"5-hour limit","resets":"Friday at 02:00","#,
                r#""to":[{"id":"main","name":"Main"},{"id":"codex/main","name":"Codex","new":true}]}}"#
            )
        );
    }

    #[test]
    fn a_pane_says_its_account_only_when_its_agent_has_several() {
        let pane = |account: Option<Account>| Pane {
            id: "1-2".into(),
            repo: "/code/acme-web".into(),
            name: "ABC-123".into(),
            state: "working",
            agent: Some("claude"),
            waiting: None,
            details: Details::default(),
            servers: Vec::new(),
            model: None,
            context: None,
            group: None,
            account,
        };
        let on_work =
            serde_json::to_value(pane(Some(Account { id: "a1b2c3".into(), name: "Work".into() }))).expect("serialises");
        assert_eq!(on_work["account"], serde_json::json!({"id": "a1b2c3", "name": "Work"}));
        let one_account = serde_json::to_value(pane(None)).expect("serialises");
        assert!(one_account.get("account").is_none(), "left out when there's nothing to tell apart");
    }

    #[test]
    fn reads_the_one_tap_actions() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"fix_ci","pane":"1-2"}"#), Some(FromPhone::FixCi { pane: "1-2".into() }));
        assert_eq!(
            read(r#"{"type":"continue_on","pane":"1-2","account":"main"}"#),
            Some(FromPhone::ContinueOn { pane: "1-2".into(), account: "main".into() })
        );
        assert_eq!(
            read(r#"{"type":"limit_not_now","pane":"1-2"}"#),
            Some(FromPhone::LimitNotNow { pane: "1-2".into() })
        );
        assert_eq!(
            read(r#"{"type":"send_review_comments","pane":"1-2"}"#),
            Some(FromPhone::SendReviewComments { pane: "1-2".into() })
        );
        assert_eq!(
            read(r#"{"type":"send_check_failure","pane":"1-2","check":"lint"}"#),
            Some(FromPhone::SendCheckFailure { pane: "1-2".into(), check: "lint".into() })
        );
        assert_eq!(
            read(r#"{"type":"run_check","pane":"1-2","check":"lint"}"#),
            Some(FromPhone::RunCheck { pane: "1-2".into(), check: Some("lint".into()) })
        );
        assert_eq!(
            read(r#"{"type":"run_check","pane":"1-2"}"#),
            Some(FromPhone::RunCheck { pane: "1-2".into(), check: None })
        );
    }

    #[test]
    fn frames_and_unframes_a_panes_bytes() {
        let framed = frame("12-3", b"\x1b[1mhi");
        assert_eq!(unframe(&framed), Some(("12-3", b"\x1b[1mhi".as_slice())));
        assert_eq!(unframe(&frame("1-1", b"")), Some(("1-1", b"".as_slice())));
        assert_eq!(unframe(&[]), None);
        assert_eq!(unframe(&[5, b'a']), None);
    }
}
