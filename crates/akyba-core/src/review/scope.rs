//! Which two revisions the review's diff is between, for each scope and for one turn or commit
//! picked in the sidebar, and the diff itself.

use std::path::Path;

use super::model::{Range, Scope, Shown, Subject, Turn};

/// The revisions `shown` covers on `subject`'s branch, given the branch's turns (oldest first) and
/// the turn you last looked at. `None` when there's nothing to show: no turns yet for the last
/// turn, never looked for since last looked, a commit or turn that isn't there.
#[must_use]
pub fn range(subject: &Subject, shown: &Shown, turns: &[Turn], last_looked: Option<u32>) -> Option<Range> {
    range_from(subject, shown, turns, last_looked, None)
}

/// [`range`], with the head commit when you last looked (`looked_head`): since you last looked, a
/// branch with no turn to measure from is measured from that commit.
#[must_use]
pub fn range_from(
    subject: &Subject,
    shown: &Shown,
    turns: &[Turn],
    last_looked: Option<u32>,
    looked_head: Option<&str>,
) -> Option<Range> {
    let checkout = &subject.checkout;
    let turn = |number: u32| turns.iter().find(|turn| turn.number == number);
    match shown {
        Shown::Scope(Scope::WholeBranch) => Some(Range { from: base(checkout, &subject.base)?, to: None }),
        Shown::Scope(Scope::Uncommitted) => Some(Range { from: crate::git::head(checkout)?, to: None }),
        Shown::Scope(Scope::LastTurn) => turns
            .iter()
            .max_by_key(|turn| turn.number)
            .map(|turn| Range { from: turn.before.clone(), to: Some(turn.after.clone()) }),
        // Everything since: later turns and anything done by hand after them.
        Shown::Scope(Scope::SinceLastLooked) => match last_looked.and_then(turn) {
            Some(looked) => Some(Range { from: looked.after.clone(), to: None }),
            None => looked_head.map(|head| Range { from: head.to_owned(), to: None }),
        },
        Shown::Turn(number) => {
            turn(*number).map(|turn| Range { from: turn.before.clone(), to: Some(turn.after.clone()) })
        }
        Shown::Commit(hash) => {
            let to =
                run(checkout, &["rev-parse", "--verify", "--quiet", &format!("{hash}^{{commit}}")])?.trim().to_owned();
            // The first commit is measured against nothing at all.
            let from = run(checkout, &["rev-parse", "--verify", "--quiet", &format!("{to}^")])
                .or_else(|| run(checkout, &["hash-object", "-t", "tree", "/dev/null"]))?
                .trim()
                .to_owned();
            Some(Range { from, to: Some(to) })
        }
    }
}

/// Where the branch left `base`; the default branch's merge base when `base` isn't there, and the
/// head itself when there's neither.
pub(super) fn base(checkout: &Path, base: &str) -> Option<String> {
    run(checkout, &["merge-base", "HEAD", base])
        .map(|sha| sha.trim().to_owned())
        .or_else(|| crate::git::merge_base(checkout))
        .or_else(|| crate::git::head(checkout))
}

/// The unified diff of `range`, with renames found. A range ending at the working tree includes
/// files git doesn't track yet, the way an agent's new file is part of its work.
#[must_use]
pub fn patch(checkout: &Path, range: &Range) -> String {
    // The working tree is saved as it is first, untracked files and all, so a range from a turn's
    // snapshot (which holds files git doesn't track) compares like with like.
    let now = range.to.is_none().then(|| now(checkout)).flatten();
    let mut args = vec!["diff", "--no-color", "--no-ext-diff", "-M", range.from.as_str()];
    if let Some(to) = range.to.as_ref().or(now.as_ref()) {
        args.push(to);
    }
    let mut patch = run(checkout, &args).unwrap_or_default();
    if range.to.is_none() && now.is_none() {
        let untracked = run(checkout, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
        for file in untracked.split('\0').filter(|file| !file.is_empty()) {
            // `--no-index` exits with 1 when the files differ, which they always do here.
            if let Ok(output) = crate::git::command(checkout)
                .args(["diff", "--no-color", "--no-index", "--", "/dev/null", file])
                .output()
            {
                patch.push_str(&String::from_utf8_lossy(&output.stdout));
            }
        }
    }
    patch
}

/// The working tree as it is, as a commit, or `None` when it can't be saved (no commit yet). The ref
/// a snapshot is kept under is let go at once: the diff only needs the commit for a moment.
fn now(checkout: &Path) -> Option<String> {
    static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let taken = TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("review-now/{}-{taken}", std::process::id());
    let saved = crate::grid::snapshot::take(checkout, &name).ok()?;
    run(checkout, &["update-ref", "-d", &crate::grid::snapshot::kept_as(&name)]);
    Some(saved.commit)
}

/// Runs git in `dir` and returns what it printed, when it succeeds.
pub(super) fn run(dir: &Path, args: &[&str]) -> Option<String> {
    let output = crate::git::command(dir).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::agents::Agent;
    use crate::grid::snapshot;
    use crate::review::turns;

    /// A repository in a temporary folder, for the review's tests.
    pub(crate) struct Repo {
        _dir: tempfile::TempDir,
        pub path: PathBuf,
    }

    impl Repo {
        /// A repository on `main` with one commit holding `files`.
        pub(crate) fn new(files: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().expect("a temporary folder");
            let path = dir.path().canonicalize().expect("the folder is there");
            let repo = Self { _dir: dir, path };
            repo.git(&["init", "-q", "-b", "main"]);
            for (name, text) in files {
                repo.write(name, text);
            }
            repo.commit("start");
            repo
        }

        pub(crate) fn git(&self, args: &[&str]) -> String {
            let output = crate::git::command(&self.path)
                .args(["-c", "user.email=test@example.com", "-c", "user.name=Test", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .expect("git runs");
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }

        pub(crate) fn write(&self, name: &str, text: &str) {
            let file = self.path.join(name);
            fs::create_dir_all(file.parent().expect("a file is in a folder")).expect("make the folder");
            fs::write(file, text).expect("write");
        }

        /// Commits everything and returns the commit.
        pub(crate) fn commit(&self, message: &str) -> String {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", message]);
            self.git(&["rev-parse", "HEAD"])
        }

        /// An agent's turn: the files before, `work` done, the files after, kept as a numbered turn.
        pub(crate) fn turn(
            &self,
            branch: &str,
            agent: Agent,
            asked: &str,
            work: impl FnOnce(&Self),
        ) -> Result<Turn, String> {
            // Named apart: a snapshot's index file is named after it, and tests run side by side.
            static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let taken = TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let before = snapshot::take(&self.path, &format!("test/{taken}/before")).expect("saved");
            work(self);
            let after = snapshot::take(&self.path, &format!("test/{taken}/after")).expect("saved");
            turns::record(&self.path, branch, agent, Some(asked.to_owned()), &before, &after, 1_800_000_000)
        }

        pub(crate) fn subject(&self, branch: &str) -> Subject {
            Subject {
                repo: self.path.clone(),
                checkout: self.path.clone(),
                branch: branch.to_owned(),
                base: "main".to_owned(),
                pull_request: None,
            }
        }
    }

    /// The files a patch touches, in its order.
    fn touched(patch: &str) -> Vec<String> {
        patch
            .lines()
            .filter_map(|line| line.strip_prefix("diff --git a/"))
            .map(|rest| rest.split(" b/").next().unwrap_or_default().to_owned())
            .collect()
    }

    fn shows(repo: &Path, range: Option<Range>) -> Vec<String> {
        touched(&patch(repo, &range.expect("there's something to show")))
    }

    #[test]
    fn every_scope_turn_and_commit_shows_its_own_changes() {
        let repo = Repo::new(&[("base.ts", "base\n")]);
        let root = repo.git(&["rev-parse", "HEAD"]);
        repo.git(&["checkout", "-q", "-b", "feat/cart"]);
        repo.write("committed.ts", "one\n");
        let commit = repo.commit("a commit on the branch");
        let subject = repo.subject("feat/cart");

        // Nothing has turns yet, and nothing was looked at.
        assert_eq!(range(&subject, &Shown::Scope(Scope::LastTurn), &[], None), None);
        assert_eq!(range(&subject, &Shown::Scope(Scope::SinceLastLooked), &[], None), None);

        let first = repo.turn("feat/cart", Agent::Claude, "add x", |repo| repo.write("x.ts", "x\n")).expect("kept");
        let second = repo.turn("feat/cart", Agent::Codex, "change y", |repo| repo.write("y.ts", "y\n")).expect("kept");
        // Work by hand after the turns: a change to a tracked file and a new one.
        repo.write("base.ts", "base, edited\n");
        repo.write("mine.ts", "mine\n");
        let turns = [first, second];
        let shown = |shown: Shown, looked| shows(&repo.path, range(&subject, &shown, &turns, looked));

        assert_eq!(
            shown(Shown::Scope(Scope::WholeBranch), None),
            ["base.ts", "committed.ts", "mine.ts", "x.ts", "y.ts"]
        );
        assert_eq!(shown(Shown::Scope(Scope::Uncommitted), None), ["base.ts", "mine.ts", "x.ts", "y.ts"]);
        assert_eq!(shown(Shown::Scope(Scope::LastTurn), None), ["y.ts"]);
        // Not x.ts: turn 1 made it, and it hasn't changed since.
        assert_eq!(shown(Shown::Scope(Scope::SinceLastLooked), Some(1)), ["base.ts", "mine.ts", "y.ts"]);
        let refs = repo.git(&["for-each-ref", "--format=%(refname)"]);
        assert!(!refs.contains("review-now"), "the working tree's snapshots aren't kept: {refs}");
        assert_eq!(shown(Shown::Turn(1), None), ["x.ts"]);
        assert_eq!(shown(Shown::Commit(commit), None), ["committed.ts"]);
        assert_eq!(shown(Shown::Commit(root), None), ["base.ts"], "the first commit, against nothing");

        assert_eq!(range(&subject, &Shown::Turn(9), &turns, None), None);
        assert_eq!(range(&subject, &Shown::Scope(Scope::SinceLastLooked), &turns, Some(7)), None);
        assert_eq!(range(&subject, &Shown::Commit("not-a-commit".to_owned()), &turns, None), None);
    }
}
