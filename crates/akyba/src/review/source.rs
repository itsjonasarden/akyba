//! Where the Review page gets its data and does what it can't do itself: the one place the page
//! calls into the review logic, so it can be pointed at `akyba_core::review` in one file. Every
//! function here may be slow (git, `gh`, an agent); the page calls them off the main thread.

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::git::pull_request::ChecksState;
pub use akyba_core::review::files::{files, lines_left};
pub use akyba_core::review::github::MergeMethod;
use akyba_core::review::store::ReviewState;
use akyba_core::review::{
    AskState, Comment, Delivery, Finding, FindingState, Guide, ReviewFile, Scope, Shown, Subject, Turn, ask as asking,
    findings as found, github, moves, outline, scope, turns,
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
    /// The commits the branch has past its base, for the Merge menu's words.
    pub commits: usize,
    /// The last comment number given out, so a new one never takes an old one's id.
    pub counter: u64,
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

/// What's said once a pull request is merged `method`'s way into `base`.
#[must_use]
pub fn merged_words(method: MergeMethod, base: &str) -> String {
    match method {
        MergeMethod::Squash => format!("Squashed and merged into {base}"),
        MergeMethod::Merge => format!("Merged into {base}"),
        MergeMethod::Rebase => format!("Rebased onto {base}"),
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

/// Where reviews are kept: the app's data folder, a spike's or a test's own.
fn folder() -> Option<PathBuf> {
    crate::settings::data_dir()
}

/// What's kept for `subject`'s review: comments, ticks, findings, the guide.
fn saved(subject: &Subject) -> ReviewState {
    folder().map(|folder| ReviewState::load(&folder, subject)).unwrap_or_default()
}

/// Reads the review of `subject` as `shown` says: its changes, files, turns and what's kept for it.
#[must_use]
pub fn load(subject: &Subject, shown: &Shown) -> Loaded {
    if crate::spike::fake_review() {
        return super::fake::loaded(shown);
    }
    let state = saved(subject);
    let turns = turns::list(&subject.checkout, &subject.branch);
    let patch = scope::range(subject, shown, &turns, state.last_looked)
        .map(|range| scope::patch(&subject.checkout, &range))
        .unwrap_or_default();
    let patch = label_changes(&subject.checkout, &patch);
    let paths: Vec<String> = files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let blobs = akyba_core::review::files::blob_ids(&subject.checkout, &paths);
    let files = files(&patch, |path| blobs.get(path).is_some_and(|blob| state.is_reviewed(path, blob)));
    let moves = moves::detect(&patch)
        .into_iter()
        .map(|moved| Moved { from: moved.from, to: moved.to, to_start: moved.to_start, lines: moved.lines })
        .collect();
    let pull_request = subject.pull_request.and_then(|number| pull_request_facts(&subject.checkout, number));
    let title = pull_request.as_ref().map_or_else(|| last_subject(&subject.checkout), |pr| pr.title.clone());
    let merge_methods = if pull_request.is_some() { merge_methods(&subject.checkout) } else { Vec::new() };
    // Reviewers' unresolved threads join To send, once each: a kept one keeps where it stands.
    let mut comments = state.comments.clone();
    if let Some(number) = subject.pull_request {
        let args = github::threads_args(number);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let threads = crate::git::github::run(&subject.checkout, &args).map(|json| github::threads(&json));
        for thread in threads.unwrap_or_default() {
            if !comments.iter().any(|kept| kept.id == thread.id) {
                comments.push(thread);
            }
        }
    }
    Loaded {
        title,
        patch,
        files,
        author: turns.last().map(|turn| turn.agent),
        turns,
        last_looked: state.last_looked,
        guide: state.guide.clone(),
        comments,
        findings: state.findings.clone(),
        ask: state.ask.clone(),
        pull_request,
        moves,
        merge_methods,
        commits: commits_past(&subject.checkout, &subject.base),
        counter: state.counter,
    }
}

/// What the page decided, to keep: written over what's saved for the branch.
pub struct Decided {
    pub comments: Vec<Comment>,
    pub findings: Vec<Finding>,
    /// The files ticked, by path; each tick is kept with the version read.
    pub reviewed: Vec<String>,
    pub ask: Option<AskState>,
    pub guide: Option<Guide>,
    pub scope: Scope,
    pub counter: u64,
}

/// Keeps what the page decided for `subject`. Dismissed findings are remembered by id, so a later
/// review doesn't bring them back.
pub fn save(subject: &Subject, decided: Decided) {
    if crate::spike::fake_review() {
        return;
    }
    let Some(folder) = folder() else { return };
    let mut state = ReviewState::load(&folder, subject);
    let blobs = akyba_core::review::files::blob_ids(&subject.checkout, &decided.reviewed);
    state.reviewed = blobs.into_iter().collect();
    for finding in &decided.findings {
        match &finding.state {
            FindingState::Dismissed { reason } => {
                state.dismissed.insert(finding.id.clone(), reason.clone());
            }
            _ => {
                state.dismissed.remove(&finding.id);
            }
        }
    }
    state.comments = decided.comments.into_iter().filter(|comment| !is_github(comment)).collect();
    state.findings = decided.findings;
    state.ask = decided.ask.filter(|ask| !matches!(ask, AskState::Running { .. }));
    if decided.guide.is_some() {
        state.guide = decided.guide;
    }
    state.scope = decided.scope;
    state.counter = state.counter.max(decided.counter);
    let _ = state.save(&folder, subject);
}

/// A reviewer's thread from GitHub: read again each time rather than kept, unless it was sent.
fn is_github(comment: &Comment) -> bool {
    matches!(comment.author, akyba_core::review::Author::GitHub { .. }) && comment.delivery == Delivery::Queued
}

/// Notes that you've looked at the branch as it is now, for "Since I last looked".
pub fn mark_looked(subject: &Subject) {
    if crate::spike::fake_review() {
        return;
    }
    let Some(folder) = folder() else { return };
    let mut state = ReviewState::load(&folder, subject);
    let turn = turns::list(&subject.checkout, &subject.branch).last().map(|turn| turn.number);
    let head = akyba_core::git::head(&subject.checkout).unwrap_or_default();
    state.mark_looked(turn, &head);
    let _ = state.save(&folder, subject);
}

/// The patch with each change that git couldn't place labelled by the function, type or block
/// around it, read from the file as it is now.
fn label_changes(checkout: &Path, patch: &str) -> String {
    let mut out = String::with_capacity(patch.len());
    let mut text: Option<String> = None;
    let mut language = String::new();
    for line in patch.split_inclusive('\n') {
        if let Some(new) = line.strip_prefix("+++ b/") {
            let file = new.trim_end();
            text = std::fs::read_to_string(checkout.join(file)).ok();
            file.rsplit('.').next().unwrap_or_default().clone_into(&mut language);
        } else if line.starts_with("+++ ") {
            text = None;
        }
        if line.starts_with("@@")
            && enclosing(line) == TOP_OF_FILE
            && let Some(text) = &text
            && let Some(start) = new_start(line)
            && let Some(around) = outline::enclosing(text, start, &language)
        {
            out.push_str(line.trim_end());
            out.push(' ');
            out.push_str(&around);
            out.push('\n');
            continue;
        }
        out.push_str(line);
    }
    out
}

/// The first line of a hunk on the new side, from its `@@ -a,b +c,d @@` line.
fn new_start(header: &str) -> Option<usize> {
    let plus = header.split_whitespace().find(|part| part.starts_with('+'))?;
    plus.trim_start_matches('+').split(',').next()?.parse().ok()
}

/// The branch's last commit's subject, as a title when there's no pull request.
fn last_subject(checkout: &Path) -> String {
    git_out(checkout, &["log", "-1", "--format=%s"]).map(|subject| subject.trim().to_owned()).unwrap_or_default()
}

/// How many commits the branch has that `base` hasn't.
fn commits_past(checkout: &Path, base: &str) -> usize {
    git_out(checkout, &["rev-list", "--count", &format!("{base}..HEAD")])
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0)
}

fn git_out(checkout: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").current_dir(checkout).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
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

/// The comments as one message to the agent, each with where it's about and the code it quotes; a
/// finding says how bad it is and how it fails.
#[must_use]
pub fn message(comments: &[&Comment], findings: &[Finding]) -> String {
    let worded: Vec<Comment> = comments
        .iter()
        .map(|comment| {
            let mut comment = (*comment).clone();
            if let akyba_core::review::Author::Finding { id, .. } = &comment.author
                && let Some(finding) = findings.iter().find(|finding| finding.id == *id)
            {
                let severity = match finding.severity {
                    akyba_core::review::Severity::High => "High",
                    akyba_core::review::Severity::Medium => "Medium",
                    akyba_core::review::Severity::Low => "Low",
                };
                comment.text = format!("{severity} severity: {}\n{}", finding.headline.trim(), finding.scenario.trim());
            }
            comment
        })
        .collect();
    akyba_core::review::delivery::message(&worded.iter().collect::<Vec<_>>())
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

/// How the repository lets pull requests be merged, as `gh` says.
fn merge_methods(checkout: &Path) -> Vec<MergeMethod> {
    let json = crate::git::github::run(
        checkout,
        &["repo", "view", "--json", "squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed"],
    );
    github::merge_methods(&json.unwrap_or_default())
}

/// Approves the pull request on GitHub, saying why when it can't.
pub fn approve(subject: &Subject) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let number = subject.pull_request.ok_or("There's no pull request to approve.")?;
    let args = github::approve_args(number);
    crate::git::github::run(&subject.checkout, &args.iter().map(String::as_str).collect::<Vec<_>>())
        .map(|_| ())
        .ok_or_else(|| "GitHub didn't take the approval. You can't approve your own pull request.".to_owned())
}

/// Merges the pull request on GitHub the way `method` does.
pub fn merge(subject: &Subject, method: MergeMethod) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let number = subject.pull_request.ok_or("There's no pull request to merge.")?;
    let args = method.gh_args(number);
    crate::git::github::run(&subject.checkout, &args.iter().map(String::as_str).collect::<Vec<_>>())
        .map(|_| ())
        .ok_or_else(|| format!("GitHub didn't merge #{number}. Its checks or reviews may not allow it yet."))
}

/// What a second agent's review brings back: its findings, and a guide through the branch when it
/// wrote one.
pub struct Asked {
    pub findings: Vec<Finding>,
    pub guide: Option<Guide>,
}

/// Has `agent` review what `shown` covers, read-only, in a worktree of its own: its findings and,
/// at the same time, a guide through the branch. `dismissed` are the headlines already set aside.
/// Blocks for as long as the agent takes.
pub fn ask(agent: Agent, subject: &Subject, shown: &Shown, dismissed: &[String]) -> Result<Asked, String> {
    if crate::spike::fake_review() {
        return Ok(Asked { findings: super::fake::findings(), guide: Some(super::fake::guide()) });
    }
    let state = saved(subject);
    let turns = turns::list(&subject.checkout, &subject.branch);
    let range = scope::range(subject, shown, &turns, state.last_looked).ok_or("There's nothing to review here yet.")?;
    let patch = scope::patch(&subject.checkout, &range);
    if patch.trim().is_empty() {
        return Err("There's nothing to review here yet.".to_owned());
    }
    let worktree = asking::worktree(&subject.checkout, &subject.branch)?;
    let words = match shown {
        Shown::Scope(scope) => scope.label().to_lowercase(),
        Shown::Turn(number) => format!("turn {number}"),
        Shown::Commit(hash) => format!("commit {}", hash.get(..7).unwrap_or(hash)),
    };
    let path_env = crate::awaited_login_path();
    let paths: Vec<String> = files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let head = akyba_core::git::head(&subject.checkout).unwrap_or_default();
    // The guide is written beside the findings, by the same agent, so both are ready together.
    let (findings, guide) = std::thread::scope(|threads| {
        let guide = threads.spawn(|| {
            let prompt = asking::prompt(asking::Purpose::Guide, subject, &words, &patch, &[]);
            let answer = asking::run(agent, asking::Purpose::Guide, &worktree, &prompt, &path_env, None).ok()?;
            akyba_core::review::guide::parse(&answer, &head, &paths).ok()
        });
        let prompt = asking::prompt(asking::Purpose::Findings, subject, &words, &patch, dismissed);
        let findings = asking::run(agent, asking::Purpose::Findings, &worktree, &prompt, &path_env, None)
            .and_then(|answer| found::parse(agent, &answer, &worktree));
        (findings, guide.join().ok().flatten())
    });
    Ok(Asked { findings: findings?, guide })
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

    #[test]
    fn a_change_git_couldnt_place_is_labelled_from_the_file() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        std::fs::write(
            folder.path().join("cart.ts"),
            "export function total(items) {\n  let sum = 0;\n  return sum;\n}\n",
        )
        .expect("the file is written");
        let patch = "diff --git a/cart.ts b/cart.ts\n--- a/cart.ts\n+++ b/cart.ts\n@@ -2,2 +2,2 @@\n-  let sum = 1;\n+  let sum = 0;\n   return sum;\n";
        let labelled = label_changes(folder.path(), patch);
        let header = labelled.lines().find(|line| line.starts_with("@@")).expect("a hunk");
        assert_eq!(enclosing(header), "export function total(items) {");
        // Where git already found the function, its label stays.
        let placed = "+++ b/cart.ts\n@@ -2,2 +2,2 @@ function other() {\n";
        assert_eq!(label_changes(folder.path(), placed), placed);
    }
}
