//! What you did while reviewing a branch, kept on disk per branch so it's there after a restart:
//! your comments and the ones taken from GitHub or a second agent's findings, the files you ticked
//! as reviewed (each at the version you read), when you last marked the review looked at, the
//! findings and which you dismissed, the guide, and the scope you had picked.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::model::{Anchor, AskState, Author, Comment, Delivery, Finding, FindingState, Guide, Scope, Subject, Target};

/// One branch's review, as it's saved.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewState {
    /// To send, sent and addressed, in the order they were written.
    pub comments: Vec<Comment>,
    /// Files ticked as reviewed, each with the blob id of the version you read (see
    /// `files::blob_ids`): a tick holds only while the file stays that version.
    pub reviewed: BTreeMap<String, String>,
    /// The turn number the branch was at when you last marked it looked at.
    pub last_looked: Option<u32>,
    /// The head commit then, for a branch without turns.
    pub looked_head: Option<String>,
    pub findings: Vec<Finding>,
    /// Findings taken off, by id, with the reason given, so a later run doesn't bring them back.
    pub dismissed: BTreeMap<String, Option<String>>,
    pub ask: Option<AskState>,
    pub guide: Option<Guide>,
    pub scope: Scope,
    /// The pane comments were last sent to.
    pub target: Option<Target>,
    /// The last comment number given out: ids are never reused, even after a comment is removed.
    pub counter: u64,
}

impl ReviewState {
    /// Where `subject`'s review is kept, under the app's data `folder`: one file per branch, in a
    /// folder per repository.
    #[must_use]
    pub fn path(folder: &Path, subject: &Subject) -> PathBuf {
        folder.join("reviews").join(repo_key(&subject.repo)).join(format!("{}.json", key(&subject.branch)))
    }

    /// The saved review, or a new one when there's none or it can't be read.
    #[must_use]
    pub fn load(folder: &Path, subject: &Subject) -> Self {
        Self::load_at(&Self::path(folder, subject))
    }

    /// Saves it, whole or not at all: written beside and moved into place, so a crash mid-write
    /// never leaves half a file.
    pub fn save(&self, folder: &Path, subject: &Subject) -> io::Result<()> {
        self.save_at(&Self::path(folder, subject))
    }

    /// The review saved in the file at `path` (see [`Self::path`]), or a new one.
    #[must_use]
    pub fn load_at(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// [`Self::save`] into the file at `path`.
    pub fn save_at(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().expect("a review's file is in its repository's folder");
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let temporary = dir.join(format!(".{name}.{}.tmp", std::process::id()));
        std::fs::write(&temporary, json)?;
        std::fs::rename(&temporary, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
    }

    /// Writes a comment into To send and returns its id.
    pub fn add_comment(&mut self, author: Author, anchor: Anchor, code: Vec<String>, text: &str, now: i64) -> String {
        self.counter += 1;
        let id = format!("c{}", self.counter);
        self.comments.push(Comment {
            id: id.clone(),
            author,
            anchor,
            code,
            text: text.trim().to_owned(),
            delivery: Delivery::Queued,
            written: now,
        });
        id
    }

    /// Takes a comment off. A finding it came from goes back to open.
    pub fn remove(&mut self, id: &str) {
        self.comments.retain(|comment| comment.id != id);
        for finding in &mut self.findings {
            if matches!(&finding.state, FindingState::Queued { comment } if comment == id) {
                finding.state = FindingState::Open;
            }
        }
    }

    /// The comments in To send, not sent yet.
    #[must_use]
    pub fn queued(&self) -> Vec<&Comment> {
        self.comments.iter().filter(|comment| comment.delivery == Delivery::Queued).collect()
    }

    /// Ticks `path` as reviewed at the version `blob`, or unticks it.
    pub fn set_reviewed(&mut self, path: &str, blob: &str, reviewed: bool) {
        if reviewed {
            self.reviewed.insert(path.to_owned(), blob.to_owned());
        } else {
            self.reviewed.remove(path);
        }
    }

    /// Whether `path` is ticked and still the version that was ticked.
    #[must_use]
    pub fn is_reviewed(&self, path: &str, blob: &str) -> bool {
        self.reviewed.get(path).is_some_and(|ticked| ticked == blob)
    }

    /// Notes that you've looked at the branch as it is: at turn `turn` and commit `head`.
    pub fn mark_looked(&mut self, turn: Option<u32>, head: &str) {
        self.last_looked = turn;
        self.looked_head = Some(head.to_owned());
    }

    /// Takes a new run's findings: ones you dismissed stay away, and ones seen before keep where
    /// they stood (put in To send, say).
    pub fn take_findings(&mut self, new: Vec<Finding>) {
        let before: BTreeMap<String, FindingState> =
            self.findings.drain(..).map(|finding| (finding.id, finding.state)).collect();
        self.findings = new
            .into_iter()
            .filter(|finding| !self.dismissed.contains_key(&finding.id))
            .map(|mut finding| {
                if let Some(state) = before.get(&finding.id) {
                    finding.state = state.clone();
                }
                finding
            })
            .collect();
    }

    /// Takes a finding off, for good: a later run finding the same thing doesn't show it again.
    /// Its comment, if it was put in To send and not sent yet, goes too.
    pub fn dismiss(&mut self, id: &str, reason: Option<&str>) {
        let reason = reason.map(|reason| reason.trim().to_owned()).filter(|reason| !reason.is_empty());
        self.dismissed.insert(id.to_owned(), reason.clone());
        let mut queued = None;
        for finding in self.findings.iter_mut().filter(|finding| finding.id == id) {
            if let FindingState::Queued { comment } = &finding.state {
                queued = Some(comment.clone());
            }
            finding.state = FindingState::Dismissed { reason: reason.clone() };
        }
        if let Some(comment) = queued {
            self.comments.retain(|kept| kept.id != comment || kept.delivery != Delivery::Queued);
        }
    }

    /// Brings a dismissed finding back.
    pub fn restore(&mut self, id: &str) {
        self.dismissed.remove(id);
        for finding in self.findings.iter_mut().filter(|finding| finding.id == id) {
            finding.state = FindingState::Open;
        }
    }

    /// Puts a finding in To send as a comment on its line, and returns the comment's id (the one
    /// it already has, when it's there). `None` for a finding that isn't in the review.
    pub fn queue_finding(&mut self, id: &str, now: i64) -> Option<String> {
        let finding = self.findings.iter().find(|finding| finding.id == id)?.clone();
        if let FindingState::Queued { comment } = &finding.state {
            return Some(comment.clone());
        }
        let text = format!(
            "{} severity: {}\n{}",
            severity_word(finding.severity),
            finding.headline.trim(),
            finding.scenario.trim()
        );
        let comment = self.add_comment(
            Author::Finding { agent: finding.agent, id: finding.id.clone() },
            Anchor::Lines { path: finding.path.clone(), start: finding.line, end: finding.line, removed: false },
            Vec::new(),
            text.trim(),
            now,
        );
        self.dismissed.remove(id);
        for kept in self.findings.iter_mut().filter(|kept| kept.id == id) {
            kept.state = FindingState::Queued { comment: comment.clone() };
        }
        Some(comment)
    }
}

fn severity_word(severity: super::model::Severity) -> &'static str {
    match severity {
        super::model::Severity::High => "High",
        super::model::Severity::Medium => "Medium",
        super::model::Severity::Low => "Low",
    }
}

/// A branch's name as one file or ref name: its slashes would make folders, and `feat` and
/// `feat/x` would then share one.
#[must_use]
pub fn key(branch: &str) -> String {
    branch.replace('%', "%25").replace('/', "%2F")
}

/// A repository's folder name: its own name, readable, and a short hash of where it is, so two
/// checkouts called `acme-web` don't share their reviews.
fn repo_key(repo: &Path) -> String {
    let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let digest = Sha256::digest(repo.to_string_lossy().as_bytes());
    let hash = digest.iter().take(6).fold(String::new(), |mut hash, byte| {
        let _ = write!(hash, "{byte:02x}");
        hash
    });
    format!("{}-{hash}", key(&name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Agent;
    use crate::review::model::{Confidence, Severity};

    fn subject(repo: &Path, branch: &str) -> Subject {
        Subject {
            repo: repo.to_path_buf(),
            checkout: repo.to_path_buf(),
            branch: branch.to_owned(),
            base: "main".to_owned(),
            pull_request: Some(42),
        }
    }

    fn finding(id: &str, line: usize) -> Finding {
        Finding {
            id: id.to_owned(),
            agent: Agent::Codex,
            path: "src/cart.ts".to_owned(),
            line,
            severity: Severity::High,
            confidence: Confidence::Proven,
            headline: "Totals round twice".to_owned(),
            scenario: "A cart of 3 x 0.335 shows 1.01.".to_owned(),
            state: FindingState::Open,
        }
    }

    #[test]
    fn a_review_comes_back_after_a_restart_per_branch() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let folder = folder.path();
        let repo = Path::new("/work/acme-web");
        let cart = subject(repo, "feat/cart");

        let mut state = ReviewState::load(folder, &cart);
        assert_eq!(state, ReviewState::default(), "nothing saved yet");
        let on_lines = state.add_comment(
            Author::You,
            Anchor::Lines { path: "src/cart.ts".to_owned(), start: 3, end: 4, removed: false },
            vec!["  return total;".to_owned()],
            " Round to cents here. ",
            100,
        );
        let on_commit = state.add_comment(
            Author::You,
            Anchor::Commit { hash: "abc1234".to_owned() },
            Vec::new(),
            "Split this",
            101,
        );
        let on_turn = state.add_comment(Author::You, Anchor::Turn { number: 2 }, Vec::new(), "Why this?", 102);
        let note = state.add_comment(Author::You, Anchor::Note, Vec::new(), "Squash before merging", 103);
        assert_eq!([on_lines.as_str(), &on_commit, &on_turn, &note], ["c1", "c2", "c3", "c4"]);
        state.remove(&on_commit);
        state.set_reviewed("src/cart.ts", "blob-1", true);
        state.scope = Scope::LastTurn;
        state.mark_looked(Some(2), "head-1");
        state.take_findings(vec![finding("f1", 3), finding("f2", 9)]);
        state.dismiss("f2", Some(" not a bug "));
        state.save(folder, &cart).expect("saved");

        // A restart: read again from disk.
        let mut again = ReviewState::load(folder, &cart);
        assert_eq!(again, state);
        assert_eq!(again.queued().iter().map(|comment| comment.id.as_str()).collect::<Vec<_>>(), ["c1", "c3", "c4"]);
        assert_eq!(again.comments[0].text, "Round to cents here.");
        assert_eq!(again.dismissed.get("f2"), Some(&Some("not a bug".to_owned())));
        assert_eq!(
            (again.scope, again.last_looked, again.looked_head.as_deref()),
            (Scope::LastTurn, Some(2), Some("head-1"))
        );
        // Ids aren't reused after a removal, across a restart too.
        assert_eq!(again.add_comment(Author::You, Anchor::Note, Vec::new(), "More", 104), "c5");

        // The scope switched back, saved again, read again.
        again.scope = Scope::WholeBranch;
        again.save(folder, &cart).expect("saved");
        assert_eq!(ReviewState::load(folder, &cart).scope, Scope::WholeBranch);

        // Other branches keep their own, a branch called like the folder of another too.
        assert_eq!(ReviewState::load(folder, &subject(repo, "feat")), ReviewState::default());
        assert_ne!(ReviewState::path(folder, &subject(repo, "feat")), ReviewState::path(folder, &cart));
        assert_eq!(
            ReviewState::load(folder, &subject(Path::new("/other/acme-web"), "feat/cart")),
            ReviewState::default()
        );
        // A file that can't be read starts over rather than failing.
        std::fs::write(ReviewState::path(folder, &cart), "{ not json").expect("write");
        assert_eq!(ReviewState::load(folder, &cart), ReviewState::default());
        let leftovers: Vec<_> = std::fs::read_dir(ReviewState::path(folder, &cart).parent().expect("a folder"))
            .expect("listed")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "nothing half-written left beside");
    }

    #[test]
    fn findings_keep_their_state_and_dismissed_ones_stay_away() {
        let mut state = ReviewState::default();
        state.take_findings(vec![finding("f1", 3), finding("f2", 9), finding("f3", 12)]);
        let comment = state.queue_finding("f1", 200).expect("in the review");
        assert_eq!(state.queue_finding("f1", 201).as_deref(), Some(comment.as_str()), "queued once");
        assert_eq!(state.queue_finding("nope", 201), None);
        let queued = state.queued();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].author, Author::Finding { agent: Agent::Codex, id: "f1".to_owned() });
        assert_eq!(
            queued[0].anchor,
            Anchor::Lines { path: "src/cart.ts".to_owned(), start: 3, end: 3, removed: false }
        );
        assert_eq!(queued[0].text, "High severity: Totals round twice\nA cart of 3 x 0.335 shows 1.01.");
        state.dismiss("f2", None);

        // The next run finds f1 and f2 again, and something new.
        state.take_findings(vec![finding("f1", 3), finding("f2", 9), finding("f4", 20)]);
        let states: Vec<(&str, &FindingState)> =
            state.findings.iter().map(|found| (found.id.as_str(), &found.state)).collect();
        assert_eq!(
            states,
            [("f1", &FindingState::Queued { comment: comment.clone() }), ("f4", &FindingState::Open)],
            "f2 was dismissed, f3 wasn't found again"
        );

        // Taking its comment off opens the finding again; dismissing a queued one takes its comment.
        state.remove(&comment);
        assert_eq!(state.findings[0].state, FindingState::Open);
        let again = state.queue_finding("f4", 300).expect("in the review");
        state.dismiss("f4", Some("on purpose"));
        assert!(state.comments.iter().all(|kept| kept.id != again));
        assert_eq!(state.findings[1].state, FindingState::Dismissed { reason: Some("on purpose".to_owned()) });
        state.restore("f4");
        assert_eq!(state.findings[1].state, FindingState::Open);
        assert!(!state.dismissed.contains_key("f4"));
    }
}
