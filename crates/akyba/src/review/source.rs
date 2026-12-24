//! Where the Review page gets its data and does what it can't do itself: the one place the page
//! calls into the review logic, so it can be pointed at `akyba_core::review` in one file. Every
//! function here may be slow (git, `gh`, an agent); the page calls them off the main thread.

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::git::pull_request::ChecksState;
use akyba_core::review::{
    AskState, Comment, Delivery, FileKind, FileStatus, Finding, Guide, ReviewFile, Scope, Shown, Subject, Turn,
};

/// Everything the page shows of one review at one scope, read together.
#[derive(Clone, Default)]
pub struct Loaded {
    /// The pull request's title, else the branch's last commit's.
    pub title: String,
    /// The changes shown, as `git diff` writes them.
    pub patch: String,
    pub files: Vec<ReviewFile>,
    /// The author's turns on the branch, oldest first.
    pub turns: Vec<Turn>,
    /// The turn you last marked the review looked at.
    pub last_looked: Option<u32>,
    pub guide: Option<Guide>,
    pub comments: Vec<Comment>,
    pub findings: Vec<Finding>,
    pub ask: Option<AskState>,
    /// Who wrote the changes, when Akyba saw it.
    pub author: Option<Agent>,
    pub pull_request: Option<PullRequestFacts>,
    /// Blocks of lines that moved, to say where from rather than show them as new.
    pub moves: Vec<Moved>,
    /// How the pull request may be merged, as the repository allows.
    pub merge_methods: Vec<MergeMethod>,
}

/// What the top row says about a pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestFacts {
    pub number: u64,
    pub title: String,
    pub checks: Option<ChecksState>,
    /// The checks in words, for their mark's tooltip ("3 checks passed: build, test, lint").
    pub checks_words: String,
}

/// A block of lines that moved: shown once, where it went, with where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// Its first line where it is now, one-based.
    pub to_start: usize,
    pub lines: usize,
}

/// A way to merge a pull request on GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMethod {
    Squash,
    Merge,
    Rebase,
}

impl MergeMethod {
    /// Its line in the Merge menu.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Squash => "Squash and merge",
            Self::Merge => "Create a merge commit",
            Self::Rebase => "Rebase and merge",
        }
    }

    /// What it does to the base branch, in a few words.
    #[must_use]
    pub fn detail(self) -> &'static str {
        match self {
            Self::Squash => "One commit on the base branch",
            Self::Merge => "Keeps every commit, with a merge commit",
            Self::Rebase => "Every commit, no merge commit",
        }
    }

    /// What's said once it's done.
    #[must_use]
    pub fn done(self, base: &str) -> String {
        match self {
            Self::Squash => format!("Squashed and merged into {base}"),
            Self::Merge => format!("Merged into {base}"),
            Self::Rebase => format!("Rebased onto {base}"),
        }
    }

    fn flag(self) -> &'static str {
        match self {
            Self::Squash => "--squash",
            Self::Merge => "--merge",
            Self::Rebase => "--rebase",
        }
    }
}

/// The review of the branch checked out in `checkout`: its repository, its branch and the branch it
/// goes into. `None` outside a repository, or on no branch.
#[must_use]
pub fn subject(checkout: &Path, pull_request: Option<u64>) -> Option<Subject> {
    let branch = akyba_core::git::branch(checkout)?;
    let repo = akyba_core::git::main_worktree(checkout).unwrap_or_else(|| checkout.to_owned());
    let base = akyba_core::git::worktrees::default_branch(&repo).unwrap_or_else(|| "main".to_owned());
    Some(Subject { repo, checkout: checkout.to_owned(), branch, base, pull_request })
}

/// Reads the review of `subject` as `shown` says: its changes, files, turns and what's kept for it.
#[must_use]
pub fn load(subject: &Subject, shown: &Shown) -> Loaded {
    if crate::spike::fake_review() {
        return super::fake::loaded(shown);
    }
    let patch = match shown {
        Shown::Scope(Scope::WholeBranch) => akyba_core::git::patch(&subject.checkout, akyba_core::git::Scope::Branch),
        Shown::Scope(Scope::Uncommitted) => {
            akyba_core::git::patch(&subject.checkout, akyba_core::git::Scope::Uncommitted)
        }
        // Without the turns kept per branch there's nothing to measure these from yet.
        Shown::Scope(Scope::LastTurn | Scope::SinceLastLooked) | Shown::Turn(_) => String::new(),
        Shown::Commit(hash) => commit_patch(&subject.checkout, hash),
    };
    let files = files(&patch, |_| false);
    let pull_request = subject.pull_request.and_then(|number| pull_request_facts(&subject.checkout, number));
    let title = pull_request.as_ref().map_or_else(|| subject.branch.clone(), |pr| pr.title.clone());
    let merge_methods = if pull_request.is_some() { merge_methods(&subject.checkout) } else { Vec::new() };
    Loaded { title, patch, files, pull_request, merge_methods, ..Loaded::default() }
}

/// Shows the file at `path` whole in `loaded`: its part of the patch read again with every unchanged
/// line, so the lines folded between its changes can be read.
pub fn expand(subject: &Subject, shown: &Shown, path: &str, loaded: &mut Loaded) {
    let whole = if crate::spike::fake_review() {
        super::fake::expanded(shown, path)
    } else {
        let base = match shown {
            Shown::Scope(Scope::Uncommitted) => Some("HEAD".to_owned()),
            Shown::Scope(Scope::WholeBranch) => akyba_core::git::merge_base(&subject.checkout),
            _ => None,
        };
        base.and_then(|base| {
            let out = std::process::Command::new("git")
                .current_dir(&subject.checkout)
                .args(["diff", "--no-color", "--no-ext-diff", "-M", "-U100000", &base, "--", path])
                .output()
                .ok()
                .filter(|out| out.status.success())?;
            Some(String::from_utf8_lossy(&out.stdout).into_owned()).filter(|patch| !patch.is_empty())
        })
    };
    if let Some(whole) = whole {
        loaded.patch = replace_section(&loaded.patch, path, &whole);
    }
}

/// `patch` with the part about `path` swapped for `section`.
fn replace_section(patch: &str, file: &str, section: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    let mut replaced = false;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            skipping = line.trim_end().ends_with(&format!(" b/{file}"));
            if skipping && !replaced {
                out.push_str(section);
                replaced = true;
            }
        }
        if !skipping {
            out.push_str(line);
        }
    }
    out
}

fn commit_patch(checkout: &Path, hash: &str) -> String {
    std::process::Command::new("git")
        .current_dir(checkout)
        .args(["show", "--no-color", "--no-ext-diff", "-M", "--format=", hash])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

/// What a file is, for counting: tests, generated files and lock files are left out of the lines.
#[must_use]
pub fn kind(path: &str) -> FileKind {
    let name = path.rsplit('/').next().unwrap_or(path);
    let locks = [
        "Cargo.lock",
        "pnpm-lock.yaml",
        "package-lock.json",
        "yarn.lock",
        "Gemfile.lock",
        "poetry.lock",
        "go.sum",
        "composer.lock",
        "uv.lock",
    ];
    if locks.contains(&name) {
        return FileKind::Lockfile;
    }
    let in_folder = |folder: &str| path.starts_with(&format!("{folder}/")) || path.contains(&format!("/{folder}/"));
    if name.contains(".generated.") || name.ends_with(".pb.go") || name.ends_with(".min.js") || in_folder("dist") {
        return FileKind::Generated;
    }
    let test_name = name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || (name.starts_with("test_")
            && std::path::Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("py")));
    if test_name || in_folder("tests") || in_folder("__tests__") || in_folder("spec") {
        return FileKind::Test;
    }
    FileKind::Code
}

/// The files a patch changes, in its order, with how many lines each adds and removes. A rename is
/// one file, moved, with where it came from.
#[must_use]
pub fn files(patch: &str, reviewed: impl Fn(&str) -> bool) -> Vec<ReviewFile> {
    let mut files: Vec<ReviewFile> = Vec::new();
    let mut moved_from = None;
    let mut old_path = None;
    let mut status = FileStatus::Modified;
    // Inside a hunk, a line is a line of code, whatever it starts with ("--- " is a removed "-- ").
    let mut in_hunk = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            (moved_from, old_path, status, in_hunk) = (None, None, FileStatus::Modified, false);
        } else if line.starts_with("@@") {
            in_hunk = true;
        } else if in_hunk {
            if let Some(file) = files.last_mut() {
                if line.starts_with('+') {
                    file.added += 1;
                } else if line.starts_with('-') {
                    file.removed += 1;
                }
            }
        } else if let Some(from) = line.strip_prefix("rename from ") {
            moved_from = Some(from.to_owned());
            status = FileStatus::Moved;
        } else if line.starts_with("new file mode") {
            status = FileStatus::Added;
        } else if line.starts_with("deleted file mode") {
            status = FileStatus::Deleted;
        } else if let Some(from) = line.strip_prefix("--- ") {
            old_path = from.strip_prefix("a/").map(str::to_owned);
        } else if let Some(to) = line.strip_prefix("+++ ") {
            // A deleted file goes to /dev/null: it's known by its old name.
            let Some(name) = to.strip_prefix("b/").map(str::to_owned).or_else(|| old_path.take()) else { continue };
            files.push(ReviewFile {
                kind: kind(&name),
                reviewed: reviewed(&name),
                path: name,
                moved_from: moved_from.take(),
                added: 0,
                removed: 0,
                status,
            });
        }
    }
    files
}

/// The lines left to read and the lines in all, of the files counted.
#[must_use]
pub fn lines_left(files: &[ReviewFile]) -> (usize, usize) {
    files.iter().filter(|file| file.kind.counted()).fold((0, 0), |(left, all), file| {
        let lines = if file.status == FileStatus::Moved && file.lines() == 0 { 0 } else { file.lines() };
        (if file.reviewed { left } else { left + lines }, all + lines)
    })
}

/// How many lines of the branch in `checkout` are still to read, for a pane's Review chip: none
/// when there's nothing to review.
#[must_use]
pub fn unreviewed_lines(checkout: &Path) -> Option<usize> {
    if crate::spike::fake_review() {
        let loaded = super::fake::loaded(&Shown::Scope(Scope::WholeBranch));
        return Some(lines_left(&loaded.files).0).filter(|lines| *lines > 0);
    }
    let patch = akyba_core::git::patch(checkout, akyba_core::git::Scope::Branch);
    Some(lines_left(&files(&patch, |_| false)).0).filter(|lines| *lines > 0)
}

/// What a change with no function above it is labelled.
pub const TOP_OF_FILE: &str = "Top of the file";

/// The function a change is in, from its `@@` line: what git found above it, or the file's top.
#[must_use]
pub fn enclosing(label: &str) -> String {
    let context = label.splitn(3, "@@").nth(2).map(str::trim).unwrap_or_default();
    if context.is_empty() { TOP_OF_FILE.to_owned() } else { context.to_owned() }
}

/// The comments as one message to the agent, each with where it's about and the code it quotes.
#[must_use]
pub fn message(comments: &[&Comment], findings: &[Finding]) -> String {
    let quoted: Vec<akyba_core::git::review::Comment> = comments
        .iter()
        .map(|comment| {
            let (path, lines, removed) = match &comment.anchor {
                akyba_core::review::Anchor::Lines { path, start, end, removed } => {
                    (path.clone(), (*start, *end), *removed)
                }
                akyba_core::review::Anchor::File { path } => (path.clone(), (1, 1), false),
                _ => (String::new(), (0, 0), false),
            };
            let text = match &comment.author {
                akyba_core::review::Author::Finding { id, .. } => {
                    findings.iter().find(|finding| finding.id == *id).map_or_else(
                        || comment.text.clone(),
                        |finding| format!("{} {}", finding.headline, finding.scenario),
                    )
                }
                akyba_core::review::Author::GitHub { login, .. } => format!("{login} on GitHub: {}", comment.text),
                akyba_core::review::Author::You => comment.text.clone(),
            };
            akyba_core::git::review::Comment { path, lines, removed, code: comment.code.clone(), text }
        })
        .collect();
    akyba_core::git::review::message(&quoted)
}

/// Marks the comments sent, at `at`, to `target`.
pub fn mark_sent(comments: &mut [Comment], ids: &[String], target: &akyba_core::review::Target, at: i64, turn: u32) {
    for comment in comments.iter_mut().filter(|comment| ids.contains(&comment.id)) {
        comment.delivery = Delivery::Sent { target: target.clone(), at, turn };
    }
}

/// What `gh` says about a pull request, for the top row.
fn pull_request_facts(checkout: &Path, number: u64) -> Option<PullRequestFacts> {
    let pr = crate::git::github::pull_request(checkout, &number.to_string())?;
    let checks = pr.checks.state();
    let total = pr.checks.passed + pr.checks.running.len() + pr.checks.failed.len();
    let checks_words = match checks {
        Some(ChecksState::Passed) => format!("{total} checks passed"),
        Some(ChecksState::Running) => format!("{} of {total} checks running", pr.checks.running.len()),
        Some(ChecksState::Failed) => format!("{} of {total} checks failed", pr.checks.failed.len()),
        None => String::new(),
    };
    Some(PullRequestFacts { number, title: pr.title, checks, checks_words })
}

/// How the repository lets pull requests be merged; squash alone when `gh` can't say.
fn merge_methods(checkout: &Path) -> Vec<MergeMethod> {
    let Some(json) = crate::git::github::run(
        checkout,
        &["repo", "view", "--json", "squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed"],
    ) else {
        return vec![MergeMethod::Squash];
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else { return vec![MergeMethod::Squash] };
    let allowed = |key: &str| value.get(key).and_then(serde_json::Value::as_bool).unwrap_or(false);
    [
        ("squashMergeAllowed", MergeMethod::Squash),
        ("mergeCommitAllowed", MergeMethod::Merge),
        ("rebaseMergeAllowed", MergeMethod::Rebase),
    ]
    .into_iter()
    .filter(|(key, _)| allowed(key))
    .map(|(_, method)| method)
    .collect()
}

/// Approves the pull request on GitHub, saying why when it can't.
pub fn approve(subject: &Subject) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let number = subject.pull_request.ok_or("There's no pull request to approve.")?.to_string();
    crate::git::github::run(&subject.checkout, &["pr", "review", &number, "--approve"])
        .map(|_| ())
        .ok_or_else(|| "GitHub didn't take the approval. You can't approve your own pull request.".to_owned())
}

/// Merges the pull request on GitHub the way `method` does.
pub fn merge(subject: &Subject, method: MergeMethod) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let number = subject.pull_request.ok_or("There's no pull request to merge.")?.to_string();
    crate::git::github::run(&subject.checkout, &["pr", "merge", &number, method.flag()])
        .map(|_| ())
        .ok_or_else(|| format!("GitHub didn't merge #{number}. Its checks or reviews may not allow it yet."))
}

/// Has `agent` review the branch read-only and returns what it found.
pub fn ask(agent: Agent, subject: &Subject) -> Result<Vec<Finding>, String> {
    let _ = subject;
    Err(format!("{} couldn't review this branch.", short_name(agent)))
}

/// A pull request's branch, fetched from GitHub and checked out in a worktree of its own, as
/// starting an agent on it does: where its review reads the code.
pub fn pull_request_checkout(repo: &Path, number: u64, branch: &str, title: &str) -> Result<PathBuf, String> {
    crate::git::github::fetch_pull_request(repo, number, branch)?;
    let work = akyba_core::git::ticket_work(branch, title);
    akyba_core::git::work_worktree(repo, &work).map(|(dir, _)| dir)
}

/// An agent's name as the review says it: "Claude", "Codex", "Antigravity".
#[must_use]
pub fn short_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "Claude",
        Agent::Codex => "Codex",
        Agent::Antigravity => "Antigravity",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_lists_its_files_with_a_rename_as_one_moved_file() {
        let patch = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,2 +1,2 @@\n-old\n+new\n keep\n\
diff --git a/src/session.ts b/src/auth/session.ts\nsimilarity index 90%\nrename from src/session.ts\nrename to src/auth/session.ts\n\
--- a/src/session.ts\n+++ b/src/auth/session.ts\n@@ -1 +1,2 @@\n+// moved\n same\n\
diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml\n--- a/pnpm-lock.yaml\n+++ b/pnpm-lock.yaml\n@@ -1 +1 @@\n-a\n+b\n";
        let files = files(patch, |path| path == "src/a.ts");
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["src/a.ts", "src/auth/session.ts", "pnpm-lock.yaml"]);
        assert_eq!((files[0].added, files[0].removed, files[0].reviewed), (1, 1, true));
        assert_eq!(files[1].moved_from.as_deref(), Some("src/session.ts"));
        assert_eq!((files[1].status, files[1].added), (FileStatus::Moved, 1));
        assert_eq!(files[2].kind, FileKind::Lockfile);
        // The lock file isn't counted, and a ticked file is read: 1 line of 3 is left.
        assert_eq!(lines_left(&files), (1, 3));
    }

    #[test]
    fn a_file_shown_whole_takes_its_place_in_the_patch() {
        let patch = "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/b b/b\n@@ -9 +9 @@\n-p\n+q\n";
        let whole = "diff --git a/a b/a\n@@ -1,3 +1,3 @@\n-x\n+y\n k\n k\n";
        assert_eq!(
            replace_section(patch, "a", whole),
            "diff --git a/a b/a\n@@ -1,3 +1,3 @@\n-x\n+y\n k\n k\ndiff --git a/b b/b\n@@ -9 +9 @@\n-p\n+q\n"
        );
    }

    #[test]
    fn a_change_is_labelled_by_the_function_git_found_above_it() {
        assert_eq!(
            enclosing("@@ -32,7 +34,12 @@ export async function afterSignIn(user) {"),
            "export async function afterSignIn(user) {"
        );
        assert_eq!(enclosing("@@ -1,3 +1,4 @@"), "Top of the file");
    }
}
