//! A pane's branch as a review, on the phone: the Review page's state for the branch the pane's agent
//! works on (`crate::review`), read and changed the way the Mac's page does it, and written the way
//! the phone reads it. The state is the same file the Mac's page keeps, so a comment written on the
//! phone is in the Mac's To send too, whichever agent the pane runs.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::changes;
use super::protocol::{DiffScope, ToPhone, agent_name};
use crate::agents::state::AgentState;
use crate::review::store::ReviewState;
use crate::review::{
    Anchor, Author, Comment, Commit, Confidence, Delivery, FileKind, FileStatus, Finding, FindingState, Range, Scope,
    Severity, Shown, Subject, Target, Turn, commits, files, scope, turns,
};

/// One file of the review, as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileRow {
    pub path: String,
    /// Where a moved or renamed file was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// `code`, `test`, `generated` or `lockfile`: only code counts in the lines left.
    pub kind: &'static str,
    /// `added`, `modified`, `deleted` or `moved`.
    pub status: &'static str,
    pub added: usize,
    pub removed: usize,
    /// Ticked as reviewed, and unchanged since.
    pub reviewed: bool,
}

/// One of the author's turns on the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TurnRow {
    pub number: u32,
    pub agent: &'static str,
    /// When it ended, in seconds since 1970.
    pub ended: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// How many files it changed.
    pub files: usize,
}

/// A commit on the branch that no kept turn made, as the Mac's Turns list shows it: every commit
/// past the base on a branch whose work wasn't done in Akyba's panes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitRow {
    pub hash: String,
    /// The first line of its message.
    pub subject: String,
    /// When it was committed, in seconds since 1970.
    pub time: i64,
    /// How many files it changed, and its lines added and removed.
    pub files: usize,
    pub added: usize,
    pub removed: usize,
}

/// A comment for the agent: in To send, on its way, sent or addressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommentRow {
    pub id: String,
    /// `you`, `github` or `finding`.
    pub author: &'static str,
    /// The GitHub login, or the agent whose review found it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// `lines`, `file`, `commit`, `turn` or `note`.
    pub anchor: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The first and last line, one-based, for `lines`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<usize>,
    /// The lines are on the old side: removed lines.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u32>,
    pub text: String,
    /// `queued` (in To send), `waiting` (sent, its agent still busy), `sent` or `addressed`.
    pub delivery: &'static str,
    /// The agent it waits for or was sent to, while `waiting` or `sent`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<&'static str>,
}

/// Something a second agent's review found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindingRow {
    pub id: String,
    pub agent: &'static str,
    pub path: String,
    pub line: usize,
    /// `high`, `medium` or `low`.
    pub severity: &'static str,
    /// `proven` or `worth_checking`.
    pub confidence: &'static str,
    pub headline: String,
    pub scenario: String,
    /// `open`, `queued` (in To send) or `dismissed`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What a phone does to a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingAction {
    /// Puts it in To send, as a comment on its line.
    Send,
    /// Takes it off for good: a later review finding the same thing doesn't bring it back.
    Dismiss,
}

/// A change a phone makes to a review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A comment on a line (new side, or `removed`), or on the whole file without one.
    Comment {
        path: String,
        line: Option<usize>,
        removed: bool,
        text: String,
    },
    /// Takes a comment out of To send.
    Remove {
        id: String,
    },
    Mark {
        path: String,
        reviewed: bool,
    },
    Finding {
        id: String,
        action: FindingAction,
        reason: Option<String>,
    },
}

/// The review of the branch checked out where `folder` is: its repository, its branch and the
/// branch it goes into. `None` outside a repository, or on no branch.
#[must_use]
pub fn subject(folder: &Path, pull_request: Option<u64>) -> Option<Subject> {
    let checkout = crate::git::toplevel(folder)?;
    let branch = crate::git::branch(&checkout)?;
    let repo = crate::git::main_worktree(&checkout).unwrap_or_else(|| checkout.clone());
    let base = crate::git::worktrees::default_branch(&repo).unwrap_or_else(|| "main".to_owned());
    let base = base.strip_prefix("origin/").map(str::to_owned).unwrap_or(base);
    Some(Subject { repo, checkout, branch, base, pull_request })
}

/// The review scope a phone's scope is.
#[must_use]
pub fn scope_of(scope: DiffScope) -> Scope {
    match scope {
        DiffScope::Uncommitted => Scope::Uncommitted,
        DiffScope::Branch => Scope::WholeBranch,
        DiffScope::LastTurn => Scope::LastTurn,
        DiffScope::SinceLastLooked => Scope::SinceLastLooked,
    }
}

/// The diff `scope` covers on `subject`'s branch. Uncommitted and whole-branch are read the way
/// the Changes tab reads them, so a file's `diff` matches the list; the turn scopes come from the
/// turns kept on the branch, and are empty without them.
#[must_use]
pub fn patch(subject: &Subject, scope: DiffScope, turns: &[Turn], last_looked: Option<u32>) -> String {
    match scope {
        DiffScope::Uncommitted => crate::git::patch(&subject.checkout, crate::git::Scope::Uncommitted),
        DiffScope::Branch => crate::git::patch(&subject.checkout, crate::git::Scope::Branch),
        DiffScope::LastTurn | DiffScope::SinceLastLooked => {
            scope::range(subject, &Shown::Scope(scope_of(scope)), turns, last_looked)
                .map(|range: Range| scope::patch(&subject.checkout, &range))
                .unwrap_or_default()
        }
    }
}

/// The diff `scope` covers for the pane working in `folder`, read from the review kept in `data`
/// (the turn it was last looked at). Blocks.
#[must_use]
pub fn patch_in(data: &Path, folder: &Path, scope: DiffScope) -> Option<String> {
    let subject = subject(folder, None)?;
    let turns = turns::list(&subject.checkout, &subject.branch);
    let last_looked = ReviewState::load(data, &subject).last_looked;
    Some(patch(&subject, scope, &turns, last_looked))
}

/// What one commit of `subject`'s branch changed; empty for a commit that isn't there, or for a
/// name that isn't a commit's hash (a phone's words never reach git as an option). Blocks.
#[must_use]
pub fn commit_patch(subject: &Subject, hash: &str) -> String {
    let hex = (4..=64).contains(&hash.len()) && hash.chars().all(|c| c.is_ascii_hexdigit());
    if !hex {
        return String::new();
    }
    scope::range(subject, &Shown::Commit(hash.to_owned()), &[], None)
        .map(|range| scope::patch(&subject.checkout, &range))
        .unwrap_or_default()
}

/// The commits on `subject`'s branch that none of `turns` made, oldest first. Blocks.
#[must_use]
pub fn branch_commits(subject: &Subject, state: &ReviewState, turns: &[Turn]) -> Vec<Commit> {
    let log = commits::list(&subject.checkout, &subject.base, state.looked_head.as_deref());
    commits::outside_turns(&subject.checkout, log, turns)
}

/// What was read of a branch besides its diff: its kept turns, the commits none of them made, and
/// the commit the diff is of, when it's one commit's.
#[derive(Debug, Clone, Copy, Default)]
pub struct History<'a> {
    pub turns: &'a [Turn],
    pub commits: &'a [Commit],
    pub commit: Option<&'a str>,
}

/// The review as the phone reads it, from what was read of it.
#[must_use]
pub fn answer<S: std::hash::BuildHasher>(
    pane: &str,
    scope: DiffScope,
    subject: &Subject,
    patch: &str,
    state: &ReviewState,
    history: History<'_>,
    blobs: &HashMap<String, String, S>,
) -> ToPhone {
    let History { turns, commits, commit } = history;
    let listed = files::files(patch, |path| blobs.get(path).is_some_and(|blob| state.is_reviewed(path, blob)));
    let (left, total) = files::lines_left(&listed);
    ToPhone::Review {
        pane: pane.to_owned(),
        scope,
        branch: subject.branch.clone(),
        base: subject.base.clone(),
        pull_request: subject.pull_request,
        files: listed
            .into_iter()
            .map(|file| FileRow {
                kind: kind_name(file.kind),
                status: status_name(file.status),
                path: file.path,
                from: file.moved_from,
                added: file.added,
                removed: file.removed,
                reviewed: file.reviewed,
            })
            .collect(),
        left,
        total,
        turns: turns
            .iter()
            .map(|turn| TurnRow {
                number: turn.number,
                agent: agent_name(turn.agent),
                ended: turn.ended,
                asked: turn.asked.clone(),
                files: turn.files.len(),
            })
            .collect(),
        commits: commits
            .iter()
            .map(|commit| CommitRow {
                hash: commit.hash.clone(),
                subject: commit.subject.clone(),
                time: commit.time,
                files: commit.files,
                added: commit.added,
                removed: commit.removed,
            })
            .collect(),
        comments: state.comments.iter().map(comment_row).collect(),
        findings: state.findings.iter().map(finding_row).collect(),
        last_looked: state.last_looked,
        commit: commit.map(str::to_owned),
    }
}

/// Reads the review of the pane working in `folder` at `scope`, or of one `commit` of its branch,
/// from the state kept in `data`. `None` outside a repository or on no branch. Blocks.
#[must_use]
pub fn read(
    data: &Path,
    folder: &Path,
    pull_request: Option<u64>,
    pane: &str,
    scope: DiffScope,
    commit: Option<&str>,
) -> Option<ToPhone> {
    let subject = subject(folder, pull_request)?;
    let state = ReviewState::load(data, &subject);
    Some(read_with(&subject, &state, pane, scope, commit))
}

fn read_with(subject: &Subject, state: &ReviewState, pane: &str, scope: DiffScope, commit: Option<&str>) -> ToPhone {
    let turns = turns::list(&subject.checkout, &subject.branch);
    let commits = branch_commits(subject, state, &turns);
    let patch = match commit {
        Some(hash) => commit_patch(subject, hash),
        None => patch(subject, scope, &turns, state.last_looked),
    };
    let paths: Vec<String> = files::files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let blobs = files::blob_ids(&subject.checkout, &paths);
    let history = History { turns: &turns, commits: &commits, commit };
    answer(pane, scope, subject, &patch, state, history, &blobs)
}

/// Makes `change` to the review of the pane working in `folder`, saves it, and answers the review
/// as it is now at `scope`. Blocks.
pub fn change(
    data: &Path,
    folder: &Path,
    pull_request: Option<u64>,
    pane: &str,
    scope: DiffScope,
    change: Change,
    now: i64,
) -> Result<ToPhone, String> {
    let subject = subject(folder, pull_request).ok_or("That pane isn't on a branch.")?;
    // One save at a time, the Mac's page's too, so a phone's quick taps (two ticks, say) never save
    // over each other.
    let _saving = crate::review::sending::saving();
    let mut state = ReviewState::load(data, &subject);
    let blob = match &change {
        Change::Mark { path, .. } => files::blob_ids(&subject.checkout, std::slice::from_ref(path)).remove(path),
        _ => None,
    };
    let patch = match &change {
        Change::Comment { .. } => {
            patch(&subject, scope, &turns::list(&subject.checkout, &subject.branch), state.last_looked)
        }
        _ => String::new(),
    };
    apply(&mut state, change, &patch, blob.as_deref(), now)?;
    state.save(data, &subject).map_err(|_| "Akyba couldn't save the review.".to_owned())?;
    Ok(read_with(&subject, &state, pane, scope, None))
}

/// Makes `change` to `state`: `patch` is what the comment's line is quoted from, `blob` the version
/// of the file a tick is for.
pub fn apply(state: &mut ReviewState, change: Change, patch: &str, blob: Option<&str>, now: i64) -> Result<(), String> {
    match change {
        Change::Comment { path, line, removed, text } => {
            if text.trim().is_empty() {
                return Err("Write something to send.".to_owned());
            }
            let anchor = match line {
                Some(line) => Anchor::Lines { path: path.clone(), start: line, end: line, removed },
                None => Anchor::File { path: path.clone() },
            };
            let code = line.map(|line| code_at(patch, &path, line, removed)).unwrap_or_default();
            state.add_comment(Author::You, anchor, code, &text, now);
        }
        Change::Remove { id } => state.remove(&id),
        Change::Mark { path, reviewed } => state.set_reviewed(&path, blob.unwrap_or_default(), reviewed),
        Change::Finding { id, action: FindingAction::Send, .. } => {
            state.queue_finding(&id, now).ok_or("That finding isn't in the review any more.")?;
        }
        Change::Finding { id, action: FindingAction::Dismiss, reason } => state.dismiss(&id, reason.as_deref()),
    }
    Ok(())
}

/// The line `line` of `path` as `diff` shows it (on the old side when `removed`), to quote to
/// the agent; nothing for a line the patch doesn't show.
#[must_use]
pub fn code_at(diff: &str, path: &str, line: usize, removed: bool) -> Vec<String> {
    let Some((hunks, _, _)) = changes::diff(diff, path) else { return Vec::new() };
    let wanted = u32::try_from(line).ok();
    hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .find(|shown| {
            if removed {
                shown.kind == "removed" && shown.old == wanted
            } else {
                shown.kind != "removed" && shown.new == wanted
            }
        })
        .map(|shown| vec![shown.text.clone()])
        .unwrap_or_default()
}

/// Sends To send to `target`: its comments wait for the agent to be idle (`delivery::Outbox`).
/// Returns the message to paste and the comments in it, or `None` when To send is empty.
pub fn queue_for_send(state: &mut ReviewState, target: &Target) -> Option<(String, Vec<String>)> {
    let queued = state.queued();
    if queued.is_empty() {
        return None;
    }
    let message = crate::review::delivery::message(&queued);
    let ids: Vec<String> = queued.iter().map(|comment| comment.id.clone()).collect();
    for comment in state.comments.iter_mut().filter(|comment| ids.contains(&comment.id)) {
        comment.delivery = Delivery::Waiting { target: target.clone() };
    }
    state.target = Some(target.clone());
    Some((message, ids))
}

/// Marks comments that were waiting for `target` as pasted into its agent, at turn `turn`.
pub fn mark_sent(state: &mut ReviewState, ids: &[String], target: &Target, at: i64, turn: u32) {
    for comment in state.comments.iter_mut().filter(|comment| ids.contains(&comment.id)) {
        if matches!(&comment.delivery, Delivery::Waiting { target: waiting } if waiting.tab == target.tab) {
            comment.delivery = Delivery::Sent { target: target.clone(), at, turn };
        }
    }
}

/// Starts sending the To send of the pane working in `folder` to `target`: saved as waiting, with
/// the message to paste once the agent is idle. `Ok(None)` when To send is empty. Blocks.
pub fn start_sending(data: &Path, folder: &Path, target: &Target) -> Result<Option<(String, Vec<String>)>, String> {
    let subject = subject(folder, None).ok_or("That pane isn't on a branch.")?;
    // One save at a time, the Mac's page's too, so a phone's quick taps (two ticks, say) never save
    // over each other.
    let _saving = crate::review::sending::saving();
    let mut state = ReviewState::load(data, &subject);
    let Some(sending) = queue_for_send(&mut state, target) else { return Ok(None) };
    state.save(data, &subject).map_err(|_| "Akyba couldn't save the review.".to_owned())?;
    Ok(Some(sending))
}

/// Notes that the comments `ids` were pasted into `target`'s agent, at the branch's newest turn.
/// Blocks.
pub fn sent(data: &Path, folder: &Path, ids: &[String], target: &Target, at: i64) {
    let Some(subject) = subject(folder, None) else { return };
    // One save at a time, the Mac's page's too, so a phone's quick taps (two ticks, say) never save
    // over each other.
    let _saving = crate::review::sending::saving();
    let mut state = ReviewState::load(data, &subject);
    let turn = turns::list(&subject.checkout, &subject.branch).last().map_or(0, |turn| turn.number);
    mark_sent(&mut state, ids, target, at, turn);
    let _ = state.save(data, &subject);
}

/// Whether an agent in `state` can take a message now: not while it works, nor while it asks
/// something, where pasted keys would answer it.
#[must_use]
pub fn takes_message(state: AgentState) -> bool {
    matches!(state, AgentState::Idle | AgentState::YourTurn | AgentState::Error | AgentState::Shell)
}

fn kind_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Code => "code",
        FileKind::Test => "test",
        FileKind::Generated => "generated",
        FileKind::Lockfile => "lockfile",
    }
}

fn status_name(status: FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "added",
        FileStatus::Modified => "modified",
        FileStatus::Deleted => "deleted",
        FileStatus::Moved => "moved",
    }
}

fn comment_row(comment: &Comment) -> CommentRow {
    let (author, by) = match &comment.author {
        Author::You => ("you", None),
        Author::GitHub { login, .. } => ("github", Some(login.clone())),
        Author::Finding { agent, .. } => ("finding", Some(agent_name(*agent).to_owned())),
    };
    let mut row = CommentRow {
        id: comment.id.clone(),
        author,
        by,
        anchor: "note",
        path: None,
        line: None,
        end: None,
        removed: false,
        commit: None,
        turn: None,
        text: comment.text.clone(),
        delivery: match comment.delivery {
            Delivery::Queued => "queued",
            Delivery::Waiting { .. } => "waiting",
            Delivery::Sent { .. } => "sent",
            Delivery::Addressed { .. } => "addressed",
        },
        to: match &comment.delivery {
            Delivery::Waiting { target } | Delivery::Sent { target, .. } => Some(agent_name(target.agent)),
            Delivery::Queued | Delivery::Addressed { .. } => None,
        },
    };
    match &comment.anchor {
        Anchor::Lines { path, start, end, removed } => {
            (row.anchor, row.path, row.line, row.end, row.removed) =
                ("lines", Some(path.clone()), Some(*start), Some(*end), *removed);
        }
        Anchor::File { path } => (row.anchor, row.path) = ("file", Some(path.clone())),
        Anchor::Commit { hash } => (row.anchor, row.commit) = ("commit", Some(hash.clone())),
        Anchor::Turn { number } => (row.anchor, row.turn) = ("turn", Some(*number)),
        Anchor::Note => {}
    }
    row
}

fn finding_row(finding: &Finding) -> FindingRow {
    let (state, reason) = match &finding.state {
        FindingState::Open => ("open", None),
        FindingState::Queued { .. } => ("queued", None),
        FindingState::Dismissed { reason } => ("dismissed", reason.clone()),
    };
    FindingRow {
        id: finding.id.clone(),
        agent: agent_name(finding.agent),
        path: finding.path.clone(),
        line: finding.line,
        severity: match finding.severity {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        },
        confidence: match finding.confidence {
            Confidence::Proven => "proven",
            Confidence::WorthChecking => "worth_checking",
        },
        headline: finding.headline.clone(),
        scenario: finding.scenario.clone(),
        state,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use super::*;
    use crate::agents::Agent;

    /// A change to code, a new test and a lock file.
    const PATCH: &str = "diff --git a/src/cart.ts b/src/cart.ts
index 1111111..2222222 100644
--- a/src/cart.ts
+++ b/src/cart.ts
@@ -1,3 +1,3 @@
 const items = load();
-const total = 0;
+const total = sum(items);
 return total;
diff --git a/src/cart.test.ts b/src/cart.test.ts
new file mode 100644
--- /dev/null
+++ b/src/cart.test.ts
@@ -0,0 +1,2 @@
+test('sums the cart');
+expect(total).toBe(3);
diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml
--- a/pnpm-lock.yaml
+++ b/pnpm-lock.yaml
@@ -1 +1 @@
-lock: 1
+lock: 2
";

    fn cart() -> Subject {
        Subject {
            repo: PathBuf::from("/work/acme-web"),
            checkout: PathBuf::from("/work/acme-web"),
            branch: "abc-123-cart-total".to_owned(),
            base: "main".to_owned(),
            pull_request: Some(42),
        }
    }

    fn target(agent: Agent, tab: u64) -> Target {
        Target { agent, tab, checkout: PathBuf::from("/work/acme-web") }
    }

    fn finding(id: &str, agent: Agent) -> Finding {
        Finding {
            id: id.to_owned(),
            agent,
            path: "src/cart.ts".to_owned(),
            line: 2,
            severity: Severity::High,
            confidence: Confidence::Proven,
            headline: "An empty cart totals NaN".to_owned(),
            scenario: "sum([]) returns NaN, and the page shows it.".to_owned(),
            state: FindingState::Open,
        }
    }

    fn blobs() -> HashMap<String, String> {
        [("src/cart.ts", "b1"), ("src/cart.test.ts", "b2"), ("pnpm-lock.yaml", "b3")]
            .into_iter()
            .map(|(path, blob)| (path.to_owned(), blob.to_owned()))
            .collect()
    }

    fn review_of(state: &ReviewState) -> serde_json::Value {
        serde_json::to_value(answer("1-2", DiffScope::Branch, &cart(), PATCH, state, History::default(), &blobs()))
            .expect("json")
    }

    #[test]
    fn the_review_counts_code_only_and_a_tick_holds_while_the_file_stays_the_same() {
        let mut state = ReviewState::default();
        let shown = review_of(&state);
        assert_eq!(shown["type"], "review");
        assert_eq!(shown["branch"], "abc-123-cart-total");
        assert_eq!(shown["base"], "main");
        assert_eq!(shown["pull_request"], 42);
        assert_eq!(shown["scope"], "branch");
        assert_eq!(
            shown["files"][0],
            json!({"path": "src/cart.ts", "kind": "code", "status": "modified", "added": 1, "removed": 1, "reviewed": false})
        );
        assert_eq!(shown["files"][1]["kind"], "test");
        assert_eq!(shown["files"][1]["status"], "added");
        assert_eq!(shown["files"][2]["kind"], "lockfile");
        // The test and the lock file aren't counted.
        assert_eq!((shown["left"].clone(), shown["total"].clone()), (json!(2), json!(2)));

        state.set_reviewed("src/cart.ts", "b1", true);
        let shown = review_of(&state);
        assert_eq!(shown["files"][0]["reviewed"], true);
        assert_eq!((shown["left"].clone(), shown["total"].clone()), (json!(0), json!(2)));

        // Ticked at another version: the file changed since, so it's to read again.
        state.set_reviewed("src/cart.ts", "b0", true);
        assert_eq!(review_of(&state)["files"][0]["reviewed"], false);
        assert_eq!(review_of(&state)["left"], 2);
    }

    #[test]
    fn a_comment_quotes_its_line_from_either_side_and_needs_words() {
        let mut state = ReviewState::default();
        let comment = |path: &str, line, removed, text: &str| Change::Comment {
            path: path.to_owned(),
            line,
            removed,
            text: text.to_owned(),
        };
        apply(&mut state, comment("src/cart.ts", Some(2), false, " Guard the empty cart. "), PATCH, None, 10)
            .expect("written");
        apply(&mut state, comment("src/cart.ts", Some(2), true, "Why was this zero?"), PATCH, None, 11)
            .expect("written");
        apply(&mut state, comment("src/cart.test.ts", None, false, "Test an empty cart too."), PATCH, None, 12)
            .expect("written");
        assert_eq!(
            apply(&mut state, comment("src/cart.ts", Some(2), false, "  "), PATCH, None, 13),
            Err("Write something to send.".to_owned())
        );

        assert_eq!(state.comments[0].code, ["const total = sum(items);"]);
        assert_eq!(state.comments[0].text, "Guard the empty cart.");
        assert_eq!(state.comments[1].code, ["const total = 0;"]);
        assert_eq!(state.comments[2].anchor, Anchor::File { path: "src/cart.test.ts".to_owned() });
        assert_eq!(state.comments[2].code, Vec::<String>::new());
        // A line the diff doesn't show is still commented on, without a quote.
        assert_eq!(code_at(PATCH, "src/cart.ts", 40, false), Vec::<String>::new());

        let shown = review_of(&state);
        assert_eq!(
            shown["comments"][1],
            json!({"id": "c2", "author": "you", "anchor": "lines", "path": "src/cart.ts", "line": 2, "end": 2,
                   "removed": true, "text": "Why was this zero?", "delivery": "queued"})
        );
        assert_eq!(shown["comments"][2]["anchor"], "file");

        apply(&mut state, Change::Remove { id: "c1".to_owned() }, PATCH, None, 14).expect("removed");
        assert_eq!(state.queued().len(), 2);
    }

    #[test]
    fn a_finding_goes_to_to_send_or_away_for_good() {
        let mut state = ReviewState::default();
        state.take_findings(vec![finding("f1", Agent::Codex), finding("f2", Agent::Antigravity)]);
        let act = |state: &mut ReviewState, id: &str, action, reason: Option<&str>| {
            let change = Change::Finding { id: id.to_owned(), action, reason: reason.map(str::to_owned) };
            apply(state, change, PATCH, None, 20)
        };
        act(&mut state, "f1", FindingAction::Send, None).expect("queued");
        act(&mut state, "f2", FindingAction::Dismiss, Some("Carts are never empty here")).expect("dismissed");
        assert_eq!(
            act(&mut state, "f9", FindingAction::Send, None),
            Err("That finding isn't in the review any more.".to_owned())
        );

        let shown = review_of(&state);
        assert_eq!(shown["findings"][0]["state"], "queued");
        assert_eq!(shown["findings"][0]["severity"], "high");
        assert_eq!(shown["findings"][0]["confidence"], "proven");
        assert_eq!(shown["findings"][0]["agent"], "codex");
        assert_eq!(shown["findings"][1]["state"], "dismissed");
        assert_eq!(shown["findings"][1]["reason"], "Carts are never empty here");
        assert_eq!(shown["comments"][0]["author"], "finding");
        assert_eq!(shown["comments"][0]["by"], "codex");
        assert_eq!(shown["comments"][0]["line"], 2);

        // Taken out of To send, the finding is open again.
        apply(&mut state, Change::Remove { id: "c1".to_owned() }, PATCH, None, 21).expect("removed");
        assert_eq!(review_of(&state)["findings"][0]["state"], "open");
    }

    #[test]
    fn to_send_goes_once_to_any_agent_and_is_sent_when_pasted() {
        for (tab, agent) in (1..).zip(Agent::ALL) {
            let mut state = ReviewState::default();
            let note = Change::Comment {
                path: "src/cart.ts".to_owned(),
                line: Some(2),
                removed: false,
                text: "Guard it.".to_owned(),
            };
            apply(&mut state, note, PATCH, None, 1).expect("written");
            let to = target(agent, tab);
            let (message, ids) = queue_for_send(&mut state, &to).expect("something to send");
            assert!(message.contains("src/cart.ts, line 2"), "{agent:?}: {message}");
            assert!(message.contains("const total = sum(items);"), "{agent:?}: {message}");
            assert!(message.contains("Guard it."), "{agent:?}: {message}");
            assert_eq!(ids, ["c1"]);
            assert_eq!(review_of(&state)["comments"][0]["delivery"], "waiting");
            // Sent again before the agent was idle, nothing goes twice.
            assert_eq!(queue_for_send(&mut state, &to), None);

            // Another pane's paste doesn't mark it.
            mark_sent(&mut state, &ids, &target(agent, tab + 10), 5, 3);
            assert_eq!(review_of(&state)["comments"][0]["delivery"], "waiting");
            mark_sent(&mut state, &ids, &to, 5, 3);
            assert_eq!(state.comments[0].delivery, Delivery::Sent { target: to.clone(), at: 5, turn: 3 });
            assert_eq!(review_of(&state)["comments"][0]["delivery"], "sent");
            assert_eq!(state.target, Some(to));
        }
    }

    /// A review with every file kind and status, anchor, author, delivery and finding state the Mac
    /// can send, for the phone's fixture.
    const EVERY_PATCH: &str = "diff --git a/src/upload.ts b/src/upload.ts
index 1111111..2222222 100644
--- a/src/upload.ts
+++ b/src/upload.ts
@@ -1,3 +1,4 @@
 import { send } from './send'
-export const upload = send
+import { retry } from './retry'
+export const upload = retry(send)
 export default upload
diff --git a/tests/upload.test.ts b/tests/upload.test.ts
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/tests/upload.test.ts
@@ -0,0 +1,2 @@
+test('retries a failed upload');
+expect(sent).toBe(3);
diff --git a/src/api.generated.ts b/src/api.generated.ts
deleted file mode 100644
index 4444444..0000000
--- a/src/api.generated.ts
+++ /dev/null
@@ -1 +0,0 @@
-export const api = 1;
diff --git a/src/backoff.ts b/src/retry.ts
similarity index 80%
rename from src/backoff.ts
rename to src/retry.ts
index 5555555..6666666 100644
--- a/src/backoff.ts
+++ b/src/retry.ts
@@ -1,2 +1,2 @@
 export function wait(attempt: number) {
-  return 100;
+  return 100 * 2 ** attempt;
diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml
index 7777777..8888888 100644
--- a/pnpm-lock.yaml
+++ b/pnpm-lock.yaml
@@ -1 +1 @@
-lock: 1
+lock: 2
";

    /// A comment of every author, anchor and delivery.
    fn every_comment() -> Vec<Comment> {
        let lines = |path: &str, start, end, removed| Anchor::Lines { path: path.to_owned(), start, end, removed };
        let comment = |id: &str, author, anchor, text: &str, delivery| Comment {
            id: id.to_owned(),
            author,
            anchor,
            code: Vec::new(),
            text: text.to_owned(),
            delivery,
            written: 1_798_000_100,
        };
        vec![
            comment("c1", Author::You, lines("src/upload.ts", 3, 4, false), "Wait longer each time.", Delivery::Queued),
            comment(
                "c2",
                Author::GitHub { login: "sam-acme".to_owned(), thread: Some("PRRT_1".to_owned()) },
                lines("src/upload.ts", 2, 2, true),
                "Why did this go?",
                Delivery::Sent { target: target(Agent::Claude, 1), at: 1_798_000_200, turn: 1 },
            ),
            comment(
                "c3",
                Author::Finding { agent: Agent::Codex, id: "f1".to_owned() },
                lines("src/upload.ts", 4, 4, false),
                "A failed upload is never reported",
                Delivery::Queued,
            ),
            comment(
                "c4",
                Author::You,
                Anchor::File { path: "tests/upload.test.ts".to_owned() },
                "Test the third failure too.",
                Delivery::Waiting { target: target(Agent::Antigravity, 2) },
            ),
            comment(
                "c5",
                Author::You,
                Anchor::Commit { hash: "a1b2c3d4e5f6a7b8c9d0".to_owned() },
                "Split this commit.",
                Delivery::Addressed { turn: 2 },
            ),
            comment("c6", Author::You, Anchor::Turn { number: 1 }, "Keep the old name.", Delivery::Queued),
            comment("c7", Author::You, Anchor::Note, "Squash before merging.", Delivery::Queued),
        ]
    }

    /// A finding of every state, severity, confidence and agent.
    fn every_finding() -> Vec<Finding> {
        let finding = |id: &str, agent, line, severity, confidence, headline: &str, state| Finding {
            id: id.to_owned(),
            agent,
            path: "src/upload.ts".to_owned(),
            line,
            severity,
            confidence,
            headline: headline.to_owned(),
            scenario: format!("Seen on line {line}."),
            state,
        };
        vec![
            finding(
                "f1",
                Agent::Codex,
                4,
                Severity::High,
                Confidence::Proven,
                "A failed upload is never reported",
                FindingState::Queued { comment: "c3".to_owned() },
            ),
            finding(
                "f2",
                Agent::Claude,
                3,
                Severity::Medium,
                Confidence::WorthChecking,
                "The retry never gives up",
                FindingState::Open,
            ),
            finding(
                "f3",
                Agent::Antigravity,
                1,
                Severity::Low,
                Confidence::WorthChecking,
                "The import is unused",
                FindingState::Dismissed { reason: Some("Not reachable".to_owned()) },
            ),
            finding(
                "f4",
                Agent::Claude,
                5,
                Severity::Low,
                Confidence::Proven,
                "The default export is new",
                FindingState::Dismissed { reason: None },
            ),
        ]
    }

    fn every_state() -> (Subject, ReviewState, Vec<Turn>, Vec<Commit>, HashMap<String, String>) {
        let subject = Subject {
            repo: PathBuf::from("/work/acme-web"),
            checkout: PathBuf::from("/work/acme-web"),
            branch: "abc-123-retry-uploads".to_owned(),
            base: "main".to_owned(),
            pull_request: Some(166),
        };
        let mut state = ReviewState {
            comments: every_comment(),
            findings: every_finding(),
            last_looked: Some(1),
            ..ReviewState::default()
        };
        state.set_reviewed("src/retry.ts", "b4", true);
        let turn = |number, agent, asked: Option<&str>, files: &[&str]| Turn {
            number,
            agent,
            ended: 1_798_000_000 + i64::from(number) * 600,
            asked: asked.map(str::to_owned),
            before: format!("b{number}"),
            after: format!("a{number}"),
            files: files.iter().map(|file| (*file).to_owned()).collect(),
        };
        let turns = vec![
            turn(1, Agent::Claude, Some("Retry failed uploads"), &["src/upload.ts", "src/retry.ts"]),
            turn(2, Agent::Antigravity, None, &["tests/upload.test.ts"]),
        ];
        let blobs =
            [("src/upload.ts", "b1"), ("tests/upload.test.ts", "b2"), ("src/retry.ts", "b4"), ("pnpm-lock.yaml", "b5")]
                .into_iter()
                .map(|(path, blob)| (path.to_owned(), blob.to_owned()))
                .collect();
        // One commit no turn made: done by hand, between the turns.
        let commits = vec![Commit {
            hash: "c0ffee1234567890c0ffee1234567890c0ffee12".to_owned(),
            subject: "Bump the lock file".to_owned(),
            time: 1_798_000_900,
            files: 1,
            added: 1,
            removed: 1,
            seen: false,
        }];
        (subject, state, turns, commits, blobs)
    }

    /// The phone's test reads this file as the review the Mac sends (ios/AkybaTests/Fixtures), so it
    /// must be what `answer` writes today: a change to the message fails here until the fixture is
    /// written again (`AKYBA_WRITE_FIXTURES=1`) and the phone's test checked against it.
    #[test]
    fn the_phones_fixture_is_the_review_the_mac_sends() {
        let (subject, state, turns, commits, blobs) = every_state();
        let history = History { turns: &turns, commits: &commits, commit: None };
        let sent = serde_json::to_value(answer(
            "4294967297-2",
            DiffScope::Branch,
            &subject,
            EVERY_PATCH,
            &state,
            history,
            &blobs,
        ))
        .expect("json");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ios/AkybaTests/Fixtures/review.json");
        if std::env::var_os("AKYBA_WRITE_FIXTURES").is_some() {
            let written = serde_json::to_string_pretty(&sent).expect("json");
            fs::write(&fixture, written + "\n").expect("write the fixture");
        }
        let checked_in: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&fixture).expect("the fixture is checked in"))
                .expect("the fixture is JSON");
        assert_eq!(
            checked_in, sent,
            "ios/AkybaTests/Fixtures/review.json is stale: write it again with AKYBA_WRITE_FIXTURES=1 and update ReviewTests.swift"
        );
        // It covers every state the phone reads.
        let words = |list: &str, key: &str| -> Vec<String> {
            sent[list]
                .as_array()
                .expect("a list")
                .iter()
                .map(|item| item[key].as_str().unwrap_or("").to_owned())
                .collect()
        };
        for (list, key, every) in [
            ("files", "kind", &["code", "test", "generated", "lockfile"][..]),
            ("files", "status", &["added", "modified", "deleted", "moved"]),
            ("comments", "author", &["you", "github", "finding"]),
            ("comments", "anchor", &["lines", "file", "commit", "turn", "note"]),
            ("comments", "delivery", &["queued", "waiting", "sent", "addressed"]),
            ("comments", "to", &["claude", "antigravity"]),
            ("commits", "subject", &["Bump the lock file"]),
            ("findings", "state", &["open", "queued", "dismissed"]),
            ("findings", "severity", &["high", "medium", "low"]),
            ("findings", "confidence", &["proven", "worth_checking"]),
            ("findings", "agent", &["claude", "codex", "antigravity"]),
        ] {
            let found = words(list, key);
            for word in every {
                assert!(found.iter().any(|found| found == word), "no {list} with {key} {word}");
            }
        }
    }

    /// Runs git in `dir`, the way a person's settings can't change.
    fn git(dir: &Path, args: &[&str]) {
        let output = crate::git::command(dir)
            .args(["-c", "user.email=test@example.com", "-c", "user.name=Test", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn a_branch_is_read_ticked_and_commented_on_and_kept_on_disk() {
        let work = tempfile::tempdir().expect("a temporary folder");
        fs::create_dir_all(work.path().join("acme-web")).expect("make the repo");
        let repo = work.path().join("acme-web").canonicalize().expect("the repo is there");
        let data = work.path().join("data");
        fs::write(repo.join("cart.ts"), "const total = 0;\n").expect("write");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "start"]);
        git(&repo, &["checkout", "-q", "-b", "abc-123-cart"]);
        fs::write(repo.join("cart.ts"), "const total = sum(items);\n").expect("write");

        let shown = serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::Branch, None).expect("a review"))
            .expect("json");
        assert_eq!(shown["branch"], "abc-123-cart");
        assert_eq!(shown["base"], "main");
        assert_eq!(shown["files"][0]["path"], "cart.ts");
        assert_eq!(shown["left"], 2);
        // No turns kept yet: the last turn shows nothing rather than failing.
        let last = serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::LastTurn, None).expect("a review"))
            .expect("json");
        assert_eq!(last["files"], json!([]));

        let mark = Change::Mark { path: "cart.ts".to_owned(), reviewed: true };
        let ticked =
            serde_json::to_value(change(&data, &repo, None, "1-2", DiffScope::Branch, mark, 1).expect("ticked"))
                .expect("json");
        assert_eq!(ticked["files"][0]["reviewed"], true);
        assert_eq!(ticked["left"], 0);
        let note =
            Change::Comment { path: "cart.ts".to_owned(), line: Some(1), removed: false, text: "Guard it.".to_owned() };
        change(&data, &repo, None, "1-2", DiffScope::Branch, note, 2).expect("written");

        // Read again from disk, as the Mac's page would: the tick and the comment are there.
        let again = serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::Branch, None).expect("a review"))
            .expect("json");
        assert_eq!(again["files"][0]["reviewed"], true);
        assert_eq!(again["comments"][0]["text"], "Guard it.");
        let subject = subject(&repo, None).expect("a branch");
        assert_eq!(ReviewState::load(&data, &subject).comments[0].code, ["const total = sum(items);"]);

        // The agent changes the file again: it's to read again.
        fs::write(repo.join("cart.ts"), "const total = sum(items) ?? 0;\n").expect("write");
        let changed = serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::Branch, None).expect("a review"))
            .expect("json");
        assert_eq!(changed["files"][0]["reviewed"], false);

        // Work done outside Akyba's panes: no turns, so the branch's commits are listed, and one
        // commit's review and diff hold only what it changed.
        fs::write(repo.join("cart.ts"), "const total = sum(items);\n").expect("write");
        git(&repo, &["commit", "-qam", "Sum the cart\n\nWith a body the list leaves out."]);
        fs::write(repo.join("totals.ts"), "export const zero = 0;\n").expect("write");
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "Add the totals"]);
        let listed = serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::Branch, None).expect("a review"))
            .expect("json");
        let commits = listed["commits"].as_array().expect("commits");
        let subjects: Vec<&str> = commits.iter().map(|commit| commit["subject"].as_str().unwrap_or("")).collect();
        assert_eq!(subjects, ["Sum the cart", "Add the totals"]);
        assert_eq!((commits[1]["files"].clone(), commits[1]["added"].clone()), (json!(1), json!(1)));
        let second = commits[1]["hash"].as_str().expect("a hash").to_owned();
        let one =
            serde_json::to_value(read(&data, &repo, None, "1-2", DiffScope::Branch, Some(&second)).expect("a review"))
                .expect("json");
        assert_eq!(one["commit"], second.as_str());
        assert_eq!(one["files"].as_array().map(Vec::len), Some(1));
        assert_eq!(one["files"][0]["path"], "totals.ts");
        assert_eq!(one["commits"], listed["commits"], "the list stays the branch's");
        assert!(commit_patch(&subject, &second).contains("+export const zero = 0;"));
        // Words that aren't a commit's hash never reach git.
        assert_eq!(commit_patch(&subject, "--output=/tmp/x"), "");

        // Outside a repository there's no review.
        assert!(read(&data, work.path(), None, "1-2", DiffScope::Branch, None).is_none());
    }
}
