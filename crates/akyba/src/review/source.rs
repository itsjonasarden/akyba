//! Where the Review page gets its data and does what it can't do itself: the one place the page
//! calls into the review logic, so it can be pointed at `akyba_core::review` in one file. Every
//! function here may be slow (git, `gh`, an agent); the page calls them off the main thread.

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::assistants::wire::Stop;
use akyba_core::git::pull_request::ChecksState;
pub use akyba_core::review::files::{files, lines_left};
pub use akyba_core::review::github::MergeMethod;
use akyba_core::review::patch;
pub use akyba_core::review::patch::{TOP_OF_FILE, enclosing};
use akyba_core::review::store::ReviewState;
use akyba_core::review::{
    AskState, Comment, Commit, Finding, FindingState, Guide, ReviewFile, Scope, Shown, Subject, Turn, ask as asking,
    commits as branch_commits, findings as found, github, moves, scope, sending, turns,
};

/// Everything the page shows of one review at one scope, read together.
#[derive(Clone, Default)]
pub struct Loaded {
    /// The pull request's title, else the branch's last commit's.
    pub title: String,
    /// The scope read: the one asked for, or the one kept for the review on a first reading.
    pub scope: Scope,
    /// The changes shown, as `git diff` writes them.
    pub patch: String,
    pub files: Vec<ReviewFile>,
    /// The author's turns on the branch, oldest first.
    pub turns: Vec<Turn>,
    /// The turn you last marked the review looked at.
    pub last_looked: Option<u32>,
    /// The branch's commits no kept turn made, oldest first: every commit on a branch whose work
    /// wasn't done in Akyba's panes. Each knows whether it was there when you last looked.
    pub log: Vec<Commit>,
    /// The branch's head commit: a guide written for another is out of date.
    pub head: String,
    /// Whether the settings have a guide made when a review opens without one.
    pub make_guide: bool,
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

/// Reads the review of `subject` as `shown` says, or at the scope kept for it without: its
/// changes, files, turns and what's kept for it.
#[must_use]
pub fn load(subject: &Subject, shown: Option<&Shown>) -> Loaded {
    if crate::spike::fake_review() {
        return super::fake::loaded(shown.unwrap_or(&Shown::Scope(Scope::WholeBranch)));
    }
    match folder() {
        Some(folder) => load_in(&folder, subject, shown),
        None => load_state(&ReviewState::default(), subject, shown),
    }
}

/// The scope `shown` is, when it's one rather than a turn or commit.
fn shown_scope(shown: &Shown) -> Option<Scope> {
    match shown {
        Shown::Scope(scope) => Some(*scope),
        _ => None,
    }
}

fn load_in(folder: &Path, subject: &Subject, shown: Option<&Shown>) -> Loaded {
    load_state(&ReviewState::load(folder, subject), subject, shown)
}

fn load_state(state: &ReviewState, subject: &Subject, shown: Option<&Shown>) -> Loaded {
    let shown = shown.cloned().unwrap_or(Shown::Scope(state.scope));
    let turns = turns::list(&subject.checkout, &subject.branch);
    let log = branch_commits::list(&subject.checkout, &subject.base, state.looked_head.as_deref());
    let log = branch_commits::outside_turns(&subject.checkout, log, &turns);
    let patch = scope::range_from(subject, &shown, &turns, state.last_looked, state.looked_head.as_deref())
        .map(|range| scope::patch(&subject.checkout, &range))
        .unwrap_or_default();
    let patch = patch::label_changes(&subject.checkout, &patch);
    let paths: Vec<String> = files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let blobs = akyba_core::review::files::blob_ids(&subject.checkout, &paths);
    let files = files(&patch, |path| blobs.get(path).is_some_and(|blob| state.is_reviewed(path, blob)));
    let moves = moves::detect(&patch)
        .into_iter()
        .map(|moved| Moved { from: moved.from, to: moved.to, to_start: moved.to_start, lines: moved.lines })
        .collect();
    let pull_request = subject.pull_request.and_then(|number| pull_request_facts(&subject.checkout, number));
    let title = pull_request.as_ref().map_or_else(|| patch::last_subject(&subject.checkout), |pr| pr.title.clone());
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
        scope: shown_scope(&shown).unwrap_or(state.scope),
        patch,
        files,
        author: turns.last().map(|turn| turn.agent),
        turns,
        last_looked: state.last_looked,
        log,
        head: akyba_core::git::head(&subject.checkout).unwrap_or_default(),
        make_guide: make_guide_setting(),
        guide: state.guide.clone(),
        comments,
        findings: state.findings.clone(),
        ask: state.ask.clone(),
        pull_request,
        moves,
        merge_methods,
        commits: patch::commits_past(&subject.checkout, &subject.base),
        counter: state.counter,
    }
}

/// One thing decided on the page, kept at once. Each is applied to the review as saved at that
/// moment, read again first, so what the phone changed in the meantime stays.
pub enum Change {
    /// Comments written, edited, put in To send or sent (`changed`), and ones taken off (`gone`).
    Comments {
        changed: Vec<Comment>,
        gone: Vec<String>,
    },
    /// Findings as they stand now: open, in To send or dismissed (remembered by id, so a later
    /// review doesn't bring them back).
    Findings(Vec<Finding>),
    /// Files ticked or unticked; a tick holds for the version of the file read.
    Reviewed(Vec<(String, bool)>),
    /// A second agent's review: what it found replaces the last run's, and its guide.
    Asked {
        findings: Vec<Finding>,
        guide: Option<Guide>,
        ask: Option<AskState>,
    },
    Scope(Scope),
    /// A guide made on its own (Make a guide, or on opening the review).
    Guide(Guide),
}

/// What the page says when a review couldn't be kept.
const NOT_SAVED: &str = "Akyba couldn't save this review. What you changed shows until you leave it.";

/// Keeps `changes` in `subject`'s review: read, changed and written back, whole. Says why when it
/// can't be.
pub fn apply(subject: &Subject, changes: Vec<Change>) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let folder = folder().ok_or(NOT_SAVED)?;
    apply_in(&folder, subject, changes).map_err(|_| NOT_SAVED.to_owned())
}

fn apply_in(folder: &Path, subject: &Subject, changes: Vec<Change>) -> std::io::Result<()> {
    let _saving = sending::saving();
    let mut state = ReviewState::load(folder, subject);
    for change in changes {
        match change {
            Change::Comments { changed, gone } => {
                state.comments.retain(|kept| !gone.contains(&kept.id));
                for comment in changed.into_iter().filter(|comment| !is_github_queued(comment)) {
                    sending::keep(&mut state, comment);
                }
            }
            Change::Findings(findings) => {
                for finding in findings {
                    match &finding.state {
                        FindingState::Dismissed { reason } => {
                            state.dismissed.insert(finding.id.clone(), reason.clone());
                        }
                        _ => {
                            state.dismissed.remove(&finding.id);
                        }
                    }
                    match state.findings.iter_mut().find(|kept| kept.id == finding.id) {
                        Some(kept) => *kept = finding,
                        None => state.findings.push(finding),
                    }
                }
            }
            Change::Reviewed(ticks) => {
                let paths: Vec<String> = ticks.iter().map(|(path, _)| path.clone()).collect();
                let blobs = akyba_core::review::files::blob_ids(&subject.checkout, &paths);
                for (path, on) in ticks {
                    let blob = blobs.get(&path).cloned().unwrap_or_default();
                    state.set_reviewed(&path, &blob, on);
                }
            }
            Change::Asked { findings, guide, ask } => {
                state.take_findings(findings);
                if guide.is_some() {
                    state.guide = guide;
                }
                state.ask = ask;
            }
            Change::Scope(scope) => state.scope = scope,
            Change::Guide(guide) => state.guide = Some(guide),
        }
    }
    state.save(folder, subject)
}

/// Saves the page's `comments` as waiting for `target`'s agent, for the outbox to send once it can
/// take them: the ids now waiting. A made-up review keeps nothing, and so sends nothing.
pub fn wait_for(
    subject: &Subject,
    comments: Vec<Comment>,
    target: &akyba_core::review::Target,
) -> Result<Vec<String>, String> {
    if crate::spike::fake_review() {
        return Ok(Vec::new());
    }
    let folder = folder().ok_or(NOT_SAVED)?;
    sending::wait_in(&folder, subject, comments, target).map_err(|_| NOT_SAVED.to_owned())
}

/// How many times the phone changed a review: the page reads its review again when the count moves
/// past what it saw.
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Notes that a saved review changed (the page, or the phone through its handler).
pub fn changed_elsewhere() {
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// How many changes came from elsewhere so far.
#[must_use]
pub fn changes_elsewhere() -> u64 {
    CHANGES.load(std::sync::atomic::Ordering::Relaxed)
}

/// A reviewer's thread from GitHub, waiting in To send: read again each time rather than kept.
fn is_github_queued(comment: &Comment) -> bool {
    matches!(comment.author, akyba_core::review::Author::GitHub { .. })
        && comment.delivery == akyba_core::review::Delivery::Queued
}

/// Notes that you've looked at the branch as it is now, for "Since I last looked". Says why when it
/// can't be kept.
pub fn mark_looked(subject: &Subject) -> Result<(), String> {
    if crate::spike::fake_review() {
        return Ok(());
    }
    let folder = folder().ok_or(NOT_SAVED)?;
    let turn = turns::list(&subject.checkout, &subject.branch).last().map(|turn| turn.number);
    let head = akyba_core::git::head(&subject.checkout).unwrap_or_default();
    let _saving = sending::saving();
    let mut state = ReviewState::load(&folder, subject);
    state.mark_looked(turn, &head);
    state.save(&folder, subject).map_err(|_| NOT_SAVED.to_owned())
}

/// Shows the file at `path` whole in `loaded`: its part of the patch read again with every unchanged
/// line, so the lines folded between its changes can be read.
pub fn expand(subject: &Subject, shown: &Shown, path: &str, loaded: &mut Loaded) {
    let whole = if crate::spike::fake_review() {
        super::fake::expanded(shown, path)
    } else {
        patch::whole_file(subject, shown, path)
    };
    if let Some(whole) = whole {
        loaded.patch = patch::replace_section(&loaded.patch, path, &whole);
    }
}

/// How many lines of the branch in `checkout` are still to read, for a pane's Review chip: none
/// when there's nothing to review. A file ticked at the version there now is read.
#[must_use]
pub fn unreviewed_lines(checkout: &Path) -> Option<usize> {
    let lines = if crate::spike::fake_review() {
        lines_left(&super::fake::loaded(&Shown::Scope(Scope::WholeBranch)).files).0
    } else {
        let subject = subject(checkout, None)?;
        patch::lines_to_read(&folder()?, &subject)
    };
    Some(lines).filter(|lines| *lines > 0)
}

/// The comments as one message to the agent, each with where it's about and the code it quotes; a
/// finding says how bad it is and how it fails.
#[must_use]
pub fn message(comments: &[&Comment], findings: &[Finding]) -> String {
    sending::message(comments, findings)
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
    let range = scope::range_from(subject, shown, &turns, state.last_looked, state.looked_head.as_deref())
        .ok_or("There's nothing to review here yet.")?;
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

/// Whether a review opened without a guide has one made, as the settings say. A spike says so itself
/// (`AKYBA_REVIEW_GUIDE=manual` or `failed` makes none), and only ever makes one with a made-up agent.
pub(super) fn make_guide_setting() -> bool {
    let spiked = std::env::var("AKYBA_REVIEW_GUIDE").ok();
    crate::settings::load().make_guides && !matches!(spiked.as_deref(), Some("manual" | "failed"))
}

/// What the page says of the wait before a guide is made: "186 files, about 5 minutes".
#[must_use]
pub fn guide_estimate(files: &[ReviewFile]) -> String {
    akyba_core::review::guide::estimate(files.len(), files.iter().map(ReviewFile::lines).sum())
}

/// Has `agent` read the whole branch, read-only, in a worktree of its own, and write a guide through
/// it; stopped early when `stop` is asked. Blocks for as long as the agent takes. A spike never
/// starts an agent: a made-up one answers after a moment (`AKYBA_REVIEW_GUIDE_TAKES` seconds).
pub fn make_guide(agent: Agent, subject: &Subject, stop: &Stop) -> Result<Guide, String> {
    if crate::spike::is_automated() {
        return made_up_guide(agent, subject, stop);
    }
    let turns = turns::list(&subject.checkout, &subject.branch);
    let range = scope::range(subject, &Shown::Scope(Scope::WholeBranch), &turns, None)
        .ok_or("There's nothing on this branch to guide through yet.")?;
    let patch = scope::patch(&subject.checkout, &range);
    if patch.trim().is_empty() {
        return Err("There's nothing on this branch to guide through yet.".to_owned());
    }
    let worktree = asking::worktree(&subject.checkout, &subject.branch)?;
    let paths: Vec<String> = files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let head = akyba_core::git::head(&subject.checkout).unwrap_or_default();
    let prompt = asking::prompt(asking::Purpose::Guide, subject, "the whole branch", &patch, &[]);
    let path_env = crate::awaited_login_path();
    let answer = asking::run_until(agent, asking::Purpose::Guide, &worktree, &prompt, &path_env, None, stop)
        .map_err(|why| format!("{} stopped: {why}", short_name(agent)))?;
    akyba_core::review::guide::parse(&answer, &head, &paths)
}

/// The guide a spike's made-up agent writes: the made-up review's own, or a chapter per folder of a
/// real branch. `AKYBA_REVIEW_GUIDE_FAIL=1` has it fail.
fn made_up_guide(agent: Agent, subject: &Subject, stop: &Stop) -> Result<Guide, String> {
    let takes = std::env::var("AKYBA_REVIEW_GUIDE_TAKES").ok().and_then(|secs| secs.parse::<u64>().ok()).unwrap_or(1);
    for _ in 0..takes * 10 {
        if stop.is_asked() {
            return Err("Stopped.".to_owned());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if std::env::var_os("AKYBA_REVIEW_GUIDE_FAIL").is_some() {
        return Err(format!("{} stopped: its plan's limit is reached until 14:00.", short_name(agent)));
    }
    if crate::spike::fake_review() {
        return Ok(super::fake::guide());
    }
    let loaded = load(subject, Some(&Shown::Scope(Scope::WholeBranch)));
    let mut chapters: Vec<akyba_core::review::Chapter> = Vec::new();
    for file in loaded.files.iter().filter(|file| file.kind.counted()) {
        let folder = file.path.rsplit_once('/').map_or("The top folder", |(folder, _)| folder).to_owned();
        match chapters.iter_mut().find(|chapter| chapter.title == folder) {
            Some(chapter) => chapter.files.push(file.path.clone()),
            None => chapters.push(akyba_core::review::Chapter {
                about: format!("What changed in {folder}."),
                title: folder,
                files: vec![file.path.clone()],
            }),
        }
    }
    Ok(Guide {
        head: loaded.head,
        title: loaded.title,
        summary: "The branch, read folder by folder.".to_owned(),
        before: Vec::new(),
        after: Vec::new(),
        chapters,
    })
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
    fn a_change_is_made_to_the_review_as_saved_so_the_phones_stay() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let subject = Subject {
            repo: folder.path().join("acme-web"),
            checkout: folder.path().join("acme-web"),
            branch: "fix-login".to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        };
        // The phone writes a comment the page never read.
        let mut saved = ReviewState::default();
        let phones = saved.add_comment(
            akyba_core::review::Author::You,
            akyba_core::review::Anchor::Note,
            Vec::new(),
            "From the phone",
            1,
        );
        saved.save(folder.path(), &subject).expect("saved");
        let mine = Comment {
            id: "c7".to_owned(),
            author: akyba_core::review::Author::You,
            anchor: akyba_core::review::Anchor::File { path: "src/a.ts".to_owned() },
            code: Vec::new(),
            text: "From the Mac".to_owned(),
            delivery: akyba_core::review::Delivery::Queued,
            written: 2,
        };
        apply_in(folder.path(), &subject, vec![Change::Comments { changed: vec![mine], gone: Vec::new() }])
            .expect("kept");
        let kept = ReviewState::load(folder.path(), &subject);
        let ids: Vec<&str> = kept.comments.iter().map(|comment| comment.id.as_str()).collect();
        assert_eq!(ids, [phones.as_str(), "c7"]);
        // The next id given out comes after the Mac's.
        assert_eq!(kept.counter, 7);
        apply_in(folder.path(), &subject, vec![Change::Comments { changed: Vec::new(), gone: vec![phones] }])
            .expect("kept");
        assert_eq!(ReviewState::load(folder.path(), &subject).comments.len(), 1);
    }

    #[test]
    fn a_review_opens_at_the_scope_it_was_left_at() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let subject = Subject {
            repo: folder.path().join("acme-web"),
            checkout: folder.path().join("acme-web"),
            branch: "fix-login".to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        };
        assert_eq!(load_in(folder.path(), &subject, None).scope, Scope::WholeBranch, "nothing kept yet");
        apply_in(folder.path(), &subject, vec![Change::Scope(Scope::Uncommitted)]).expect("kept");
        assert_eq!(load_in(folder.path(), &subject, None).scope, Scope::Uncommitted, "after a restart");
        // Asked for another, it's that one.
        let asked = Shown::Scope(Scope::LastTurn);
        assert_eq!(load_in(folder.path(), &subject, Some(&asked)).scope, Scope::LastTurn);
    }
}
