//! Pull requests from GitHub through the `gh` CLI, already signed in on most machines that use
//! GitHub. Without `gh`, or outside a GitHub repository, there is simply no pull request.

use std::path::Path;
use std::process::{Command, Output, Stdio};

use akyba_core::git::gh_release;
use akyba_core::git::github_issues;
use akyba_core::git::github_repos::{self, Gh, Repo, Trouble};
use akyba_core::git::open_pull_requests::{self, OpenPullRequest};
use akyba_core::git::pull_request::{self, GH_FIELDS, GH_LIST_FIELDS, PullRequest};
use akyba_core::tracker::Ticket;

/// A pull request by its branch, number or link, as `gh pr view` takes it, run in the repository
/// at `root` (a link works from any repository).
pub fn pull_request(root: &Path, which: &str) -> Option<PullRequest> {
    let output = gh(root, &["pr", "view", which, "--json", GH_FIELDS])?;
    pull_request::parse(&String::from_utf8_lossy(&output.stdout))
}

/// Where a pull request's commit is deployed for people to try, from GitHub's deployments.
pub fn deployment_preview(root: &Path, pr: &PullRequest) -> Option<pull_request::Preview> {
    let (owner, name) = pull_request::owner_and_name(&pr.url)?;
    let head = pr.head.as_deref()?;
    let output = gh(root, &["api", &format!("repos/{owner}/{name}/deployments?sha={head}&per_page=1")])?;
    let (id, environment) = pull_request::parse_deployment(&String::from_utf8_lossy(&output.stdout))?;
    let output = gh(root, &["api", &format!("repos/{owner}/{name}/deployments/{id}/statuses?per_page=1")])?;
    pull_request::parse_deployment_status(&String::from_utf8_lossy(&output.stdout), &environment)
}

/// A pull request's description as it is on GitHub.
pub fn pr_body(root: &Path, number: u64) -> Option<String> {
    let output = gh(root, &["pr", "view", &number.to_string(), "--json", "body", "--jq", ".body"])?;
    Some(String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
}

/// Replaces a pull request's description on GitHub, saying why when it can't.
pub fn set_pr_body(root: &Path, number: u64, body: &str) -> Result<(), String> {
    let file = std::env::temp_dir().join(format!("akyba-pr-{number}-{}.md", std::process::id()));
    std::fs::write(&file, body).map_err(|error| error.to_string())?;
    let done = gh(root, &["pr", "edit", &number.to_string(), "--body-file", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(&file);
    done.map(|_| ())
        .ok_or_else(|| "GitHub didn't take it. Check that gh is signed in and may edit this pull request.".to_owned())
}

/// What reviewers left open on a pull request: its unresolved threads and requests for changes.
pub fn review_notes(root: &Path, pr: &PullRequest) -> Option<pull_request::ReviewNotes> {
    let (owner, name) = pull_request::owner_and_name(&pr.url)?;
    let output = gh(
        root,
        &[
            "api",
            "graphql",
            "-f",
            &format!("query={}", pull_request::REVIEW_QUERY),
            "-F",
            &format!("owner={owner}"),
            "-F",
            &format!("name={name}"),
            "-F",
            &format!("number={}", pr.number),
        ],
    )?;
    pull_request::parse_review_notes(&String::from_utf8_lossy(&output.stdout))
}

/// Whether `gh` is there and signed in, asked once (off the main thread: it runs `gh`). A spike's
/// made-up pull requests (`AKYBA_FAKE_PULL_REQUESTS=1`) count as signed in.
pub fn ready() -> bool {
    let known = READY.lock().ok().and_then(|known| *known);
    made_up()
        || known.unwrap_or_else(|| {
            let found = gh(&GitHubIssues::home(), &["auth", "status"]).is_some();
            note_ready(found);
            found
        })
}

/// Notes whether `gh` is signed in: setup signs it in while Akyba runs.
fn note_ready(ready: bool) {
    if let Ok(mut known) = READY.lock() {
        *known = Some(ready);
    }
}

/// What `ready` found, without asking (for the main thread): false until it has been asked.
pub fn known_ready() -> bool {
    made_up() || READY.lock().ok().and_then(|known| *known).unwrap_or(false)
}

static READY: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Where the one-time code is entered.
pub const DEVICE_PAGE: &str = "https://github.com/login/device";

/// What installs `gh` here, and how its terminal shows it: Homebrew where there is one, else GitHub's
/// own release (`akyba_core::git::gh_release`). Asks the Mac.
pub fn install_command() -> (&'static str, String) {
    if crate::editor::lsp::login_path().split(':').any(|folder| Path::new(folder).join("brew").is_file()) {
        return ("brew install gh", "brew install gh".to_owned());
    }
    let chip = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.optional.arm64"]).output();
    let chip = chip.map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default();
    (gh_release::SHOWN, gh_release::install(gh_release::Chip::of(&chip)))
}

/// What a spike stands in for `gh` when choosing a repository (`AKYBA_GH`: `missing`, `signed-out`,
/// `loading`, `offline`, `empty`, or `ready`, what any automated run gets): never the real one, unless
/// it brings its own on the shell's `PATH` (`stand-in`).
fn made_up_gh() -> Option<String> {
    let wanted = std::env::var("AKYBA_GH").ok();
    if wanted.as_deref() == Some("stand-in") {
        return None;
    }
    wanted.or_else(|| crate::spike::is_automated().then(|| "ready".to_owned()))
}

/// Where `gh` stands, asked of this Mac alone, so it says the same offline (off the main thread: it
/// runs `gh`). The token it would print goes nowhere.
pub fn standing() -> Gh {
    match made_up_gh().as_deref() {
        Some("missing") => return Gh::Missing,
        Some("signed-out") => return Gh::SignedOut,
        Some(_) => return Gh::Ready,
        None => {}
    }
    let signed_in = gh_command(&GitHubIssues::home())
        .args(["auth", "token", "--hostname", "github.com"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match signed_in {
        Ok(status) if status.success() => {
            note_ready(true);
            Gh::Ready
        }
        Ok(_) => Gh::SignedOut,
        Err(_) => Gh::Missing,
    }
}

/// A page of the person's repositories, from 1 (off the main thread: it runs `gh`).
pub fn repositories(page: usize) -> Result<Vec<Repo>, Trouble> {
    match made_up_gh().as_deref() {
        Some("loading") => {
            std::thread::sleep(std::time::Duration::from_mins(1));
            return Ok(Vec::new());
        }
        Some("offline") => return Err(Trouble::Offline),
        Some("empty") => return Ok(Vec::new()),
        Some(_) => return Ok(if page == 1 { made_up_repositories() } else { Vec::new() }),
        None => {}
    }
    let output = gh_command(&GitHubIssues::home())
        .args(["api", &format!("{}&page={page}", github_repos::ENDPOINT), "--jq", "[.[] | {full_name, private}]"])
        .output()
        .map_err(|error| Trouble::Said(error.to_string()))?;
    if !output.status.success() {
        return Err(github_repos::trouble(&String::from_utf8_lossy(&output.stderr)));
    }
    github_repos::parse_page(&String::from_utf8_lossy(&output.stdout)).ok_or(Trouble::Said(String::new()))
}

fn made_up_repositories() -> Vec<Repo> {
    [
        ("acme", "acme-web", true),
        ("acme", "acme-api", true),
        ("acme", "acme-data", true),
        ("sam-codes", "notes", false),
        ("acme-labs", "web-kit", false),
        ("acme", "design-tokens", false),
        ("sam-codes", "dotfiles", true),
        ("acme-labs", "charts", false),
        ("acme", "infrastructure", true),
        ("sam-codes", "photo-grid", false),
    ]
    .map(|(owner, name, private)| Repo { owner: owner.to_owned(), name: name.to_owned(), private })
    .to_vec()
}

/// Clones `full` into `target`, saying how far it is, 0–100, as it goes (off the main thread). A
/// folder that's that repository's already is left as it is, and that's fine.
pub fn clone(full: &str, target: &Path, far: impl Fn(u8)) -> Result<(), String> {
    if target.read_dir().is_ok_and(|mut entries| entries.next().is_some()) {
        let origin = Command::new("git").arg("-C").arg(target).args(["remote", "get-url", "origin"]).output();
        let same = origin.is_ok_and(|output| {
            github_issues::repo_of_remote(&String::from_utf8_lossy(&output.stdout))
                .is_some_and(|repo| repo.eq_ignore_ascii_case(full))
        });
        let home = GitHubIssues::home();
        return if same {
            Ok(())
        } else {
            let folder = akyba_core::files::shown_path::shown(target, Some(&home), 60);
            Err(format!("{folder} is there already, with something else in it. Open it with Open folder…, or move it."))
        };
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("It didn't clone: {error}."))?;
    }
    let mut command = gh_command(&GitHubIssues::home());
    // Nobody is there to answer a question git or ssh would ask: it fails and says why instead.
    command.env("GIT_TERMINAL_PROMPT", "0");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    let mut child = command
        .args(["repo", "clone", full])
        .arg(target)
        .args(["--", "--progress"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("It didn't clone: {error}."))?;
    // git redraws its line with a carriage return: each is a line here.
    let mut said = String::new();
    if let Some(stderr) = child.stderr.take() {
        let mut line = Vec::new();
        for byte in std::io::Read::bytes(std::io::BufReader::new(stderr)).map_while(Result::ok) {
            if byte != b'\r' && byte != b'\n' {
                line.push(byte);
                continue;
            }
            let words = String::from_utf8_lossy(&line).into_owned();
            line.clear();
            if let Some(percent) = github_repos::progress(&words) {
                far(percent);
            } else {
                said.push_str(&words);
                said.push('\n');
            }
        }
        said.push_str(&String::from_utf8_lossy(&line));
    }
    match child.wait() {
        Ok(status) if status.success() => Ok(()),
        _ => Err(github_repos::trouble(&said).clone_words()),
    }
}

/// Who `gh` is signed in as. Settings and setup ask as they open, so GitHub's card can say what
/// turning it on will do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    /// Not asked yet, or still asking.
    #[default]
    Unknown,
    SignedOut,
    /// Signed in on this Mac, but GitHub couldn't be asked who it is.
    Unreachable,
    As(String),
}

/// What `check_sign_in` last found, without asking (for the main thread).
pub fn sign_in() -> SignIn {
    SIGNED_IN_AS.lock().map(|known| known.clone()).unwrap_or_default()
}

/// Asks `gh` who it's signed in as and keeps the answer (off the main thread: it runs `gh`).
pub fn check_sign_in() {
    let found = match GitHubIssues::stand_in().as_deref() {
        Some("signed-out") => SignIn::SignedOut,
        Some(account) => SignIn::As(account.to_owned()),
        None => who(),
    };
    if let Ok(mut known) = SIGNED_IN_AS.lock() {
        *known = found;
    }
}

/// Asks GitHub who `gh` is signed in as.
fn who() -> SignIn {
    let asked = gh_command(&GitHubIssues::home()).args(["api", "user", "--jq", ".login"]).output();
    let Ok(output) = asked else { return SignIn::SignedOut };
    let login = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() && !login.is_empty() {
        SignIn::As(login)
    } else if github_repos::trouble(&String::from_utf8_lossy(&output.stderr)) == Trouble::SignedOut {
        SignIn::SignedOut
    } else {
        SignIn::Unreachable
    }
}

static SIGNED_IN_AS: std::sync::Mutex<SignIn> = std::sync::Mutex::new(SignIn::Unknown);

/// Which repos have a remote on GitHub, once asked: a repo only on this Mac has no pull requests.
static ON_GITHUB: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, bool>>> =
    std::sync::LazyLock::new(Default::default);

/// Whether the repo at `root` has a remote on GitHub, asked of git (not on the main thread), and
/// kept for `on_github`. A spike's made-up pull requests count as on GitHub.
pub fn has_github_remote(root: &Path) -> bool {
    let on = made_up()
        || Command::new("git").arg("-C").arg(root).args(["remote", "-v"]).output().is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout).lines().any(|line| {
                line.split_whitespace()
                    .nth(1)
                    .is_some_and(|url| akyba_core::git::github_issues::repo_of_remote(url).is_some())
            })
        });
    if let Ok(mut known) = ON_GITHUB.lock() {
        known.insert(root.to_owned(), on);
    }
    on
}

/// What `has_github_remote` found for `root`, without asking: `None` until it has been.
pub fn on_github(root: &Path) -> Option<bool> {
    ON_GITHUB.lock().ok().and_then(|known| known.get(root).copied())
}

fn made_up() -> bool {
    std::env::var_os("AKYBA_FAKE_PULL_REQUESTS").is_some()
}

/// The repo's open pull requests, newest first (`None` when `gh` can't say).
pub fn open_pull_requests(root: &Path) -> Option<Vec<OpenPullRequest>> {
    if made_up() {
        return Some(made_up_pull_requests(root));
    }
    let output =
        gh(root, &["pr", "list", "--state", "open", "--limit", "50", "--json", open_pull_requests::GH_FIELDS])?;
    Some(open_pull_requests::parse(&String::from_utf8_lossy(&output.stdout)))
}

/// Puts a pull request's commits on the local branch `branch`, unless it's there already: from
/// GitHub's `pull/<number>/head`, which forks' pull requests have too. Made-up ones have no
/// remote: their branch starts where the repo is.
pub fn fetch_pull_request(root: &Path, number: u64, branch: &str) -> Result<(), String> {
    let git = |args: &[&str]| {
        Command::new("git").current_dir(root).args(args).output().ok().filter(|out| out.status.success())
    };
    if git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_some() {
        return Ok(());
    }
    let fetched = if made_up() {
        git(&["branch", branch])
    } else {
        git(&["fetch", "origin", &format!("pull/{number}/head:{branch}")])
    };
    fetched.map(|_| ()).ok_or_else(|| format!("Couldn't fetch pull request #{number}: is origin on GitHub?"))
}

/// Made-up open pull requests, for screenshots.
/// The made-up pull requests of the repo at `root`: the relay's own for `akyba-relay`, else the app's.
fn made_up_pull_requests(root: &Path) -> Vec<OpenPullRequest> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0);
    let checks = |passed: usize, running: &[&str], failed: &[&str]| pull_request::Checks {
        passed,
        running: running.iter().map(|name| (*name).to_owned()).collect(),
        failed: failed.iter().map(|name| pull_request::Check { name: (*name).to_owned(), url: None }).collect(),
    };
    let pr = |number, title: &str, author: &str, branch: &str, draft, checks, ago: i64| OpenPullRequest {
        number,
        title: title.to_owned(),
        url: format!("https://github.com/akyba-demo/akyba/pull/{number}"),
        author: author.to_owned(),
        branch: branch.to_owned(),
        draft,
        checks,
        updated: Some(now - ago),
        body: made_up_description(number).to_owned(),
    };
    if root.file_name().is_some_and(|name| name == "akyba-relay") {
        return vec![
            pr(
                31,
                "Reconnect after the Mac sleeps",
                "theo-codes",
                "aky-48-reconnect",
                false,
                checks(3, &[], &[]),
                2_400,
            ),
            pr(
                29,
                "Hold messages while a Mac is away",
                "mira-dev",
                "relay-queue",
                false,
                checks(2, &["load"], &[]),
                14_400,
            ),
            pr(27, "Pair by a one-time code", "ines-k", "pair-by-code", true, checks(0, &[], &[]), 259_200),
        ];
    }
    vec![
        pr(
            218,
            "Tour skips stops that aren't on screen",
            "mira-dev",
            "aky-44-tour-stops",
            false,
            checks(4, &[], &[]),
            1_500,
        ),
        pr(
            216,
            "Taps reach a linked Mac's simulator",
            "theo-codes",
            "aky-45-studio-taps",
            false,
            checks(2, &["ui-tests"], &[]),
            7_200,
        ),
        pr(
            214,
            "Release notes from docs/releases",
            "ines-k",
            "aky-47-release-notes",
            false,
            checks(3, &[], &["clippy"]),
            18_000,
        ),
        pr(
            212,
            "Dock badge counts agents that need you",
            "lukas-b",
            "aky-46-dock-badge",
            true,
            checks(0, &[], &[]),
            172_800,
        ),
    ]
}

/// A made-up pull request's description, so a search can find words that aren't in its title.
fn made_up_description(number: u64) -> &'static str {
    match number {
        31 => "Waits for the network after the Mac wakes, then joins the relay again.",
        29 => "Keeps up to a hundred messages for a Mac that's asleep and hands them over when it's back.",
        27 => "A six-digit code pairs a phone with the relay once, then expires.",
        218 => "The tour stepped onto panels that were hidden. It now skips them and says how many are left.",
        216 => "A tap on a simulator that runs on Studio goes to Studio, at the right point for its scale.",
        214 => "The update window reads the version's notes from docs/releases instead of the changelog.",
        212 => "Shows the count of agents waiting for you on the Dock icon, like unread mail.",
        _ => "",
    }
}

/// Every branch's pull request in the repository at `root` (the newest 200), in one call.
pub fn pull_requests_by_branch(root: &Path) -> std::collections::HashMap<String, PullRequest> {
    gh(root, &["pr", "list", "--state", "all", "--limit", "200", "--json", GH_LIST_FIELDS])
        .map(|output| pull_request::by_branch(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

/// The pull request about a ticket in the repository at `root`: one that names it, open first.
pub fn pull_request_for_ticket(root: &Path, ticket: &str) -> Option<PullRequest> {
    let output =
        gh(root, &["pr", "list", "--state", "all", "--limit", "20", "--search", ticket, "--json", GH_LIST_FIELDS])?;
    pull_request::for_ticket(&String::from_utf8_lossy(&output.stdout), ticket)
}

/// The pull request whose branch is at `commit` in the repository at `root`.
pub fn pull_request_for_commit(root: &Path, commit: &str) -> Option<PullRequest> {
    let output =
        gh(root, &["pr", "list", "--state", "all", "--limit", "20", "--search", commit, "--json", GH_LIST_FIELDS])?;
    pull_request::for_commit(&String::from_utf8_lossy(&output.stdout), commit)
}

/// GitHub's issues as a tracker: the open issues assigned to you in every repository, through
/// `gh`, which keeps the sign-in. A spike (`AKYBA_GH_ACCOUNT=octo-dev`) stands in a made-up account
/// and made-up issues (`signed-out` for none), so no real one is ever asked or shown.
pub struct GitHubIssues;

impl GitHubIssues {
    fn stand_in() -> Option<String> {
        std::env::var("AKYBA_GH_ACCOUNT").ok().filter(|account| !account.is_empty())
    }

    /// Where `gh` runs: the home folder, since searching issues needs no repository.
    fn home() -> std::path::PathBuf {
        std::env::var_os("HOME").map_or_else(|| std::path::PathBuf::from("/"), std::path::PathBuf::from)
    }
}

impl crate::tracker::Tracker for GitHubIssues {
    fn name(&self) -> &'static str {
        "GitHub Issues"
    }

    fn group_name(&self) -> &'static str {
        "Repository"
    }

    fn account(&self) -> Result<String, String> {
        if let Some(account) = Self::stand_in() {
            // The spike's "signed-out" shows the sign-in row without asking gh.
            return if account == "signed-out" { Err("gh isn't signed in.".to_owned()) } else { Ok(account) };
        }
        let output = gh(&Self::home(), &["api", "user", "--jq", ".login"])
            .ok_or("Akyba isn't signed in to GitHub. Sign in in Settings → Integrations.")?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn keeps_to_repo(&self) -> bool {
        true
    }

    fn my_tickets(&self, reach: &crate::tracker::Reach) -> Result<Vec<Ticket>, String> {
        let repo = reach.repo.as_deref().filter(|_| !reach.scope.everywhere);
        if Self::stand_in().is_some() {
            let mut issues = made_up_issues();
            issues.retain(|issue| repo.is_none_or(|repo| issue.group.as_deref() == Some(repo)));
            return Ok(issues);
        }
        let args = github_issues::search_args(&reach.scope, reach.repo.as_deref());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = gh(&Self::home(), &args).ok_or("GitHub didn't answer: is gh signed in?")?;
        github_issues::parse_search(&String::from_utf8_lossy(&output.stdout)).map_err(|error| error.to_string())
    }
}

/// The spike's made-up issues, in two made-up repositories.
fn made_up_issues() -> Vec<Ticket> {
    let issue = |repo: &str, number: u64, title: &str, labels: &[&str]| Ticket {
        id: format!("https://github.com/acme/{repo}/issues/{number}"),
        key: format!("#{number}"),
        title: title.to_owned(),
        status: "open".to_owned(),
        status_color: None,
        source: "GitHub Issues".to_owned(),
        stage: None,
        url: format!("https://github.com/acme/{repo}/issues/{number}"),
        group: Some(format!("acme/{repo}")),
        list: None,
        priority: None,
        tags: labels.iter().map(|&label| label.to_owned()).collect(),
        due: None,
    };
    vec![
        issue("acme-web", 12, "Filter on every list page", &["frontend"]),
        issue("acme-web", 15, "Show refunds on the order page", &["frontend", "billing"]),
        issue("acme-api", 7, "Retry failed webhooks with backoff", &["backend"]),
        issue("acme-api", 9, "Export the customer list as CSV", &[]),
    ]
}

/// `gh`, run in `root`, never asking anything.
fn gh_command(root: &Path) -> Command {
    let mut command = Command::new("gh");
    command.current_dir(root);
    // Started from Finder, Akyba's own PATH lacks Homebrew's bin, where `gh` usually lives.
    let path = crate::editor::lsp::login_path();
    command.env("PATH", path).env("GH_PROMPT_DISABLED", "1");
    command
}

/// What `gh` prints for `args` in `root`, when it succeeds: for the Review page's calls.
pub fn run(root: &Path, args: &[&str]) -> Option<String> {
    gh(root, args).map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[profiling::function]
fn gh(root: &Path, args: &[&str]) -> Option<Output> {
    let output = gh_command(root).args(args).output().ok()?;
    output.status.success().then_some(output)
}
