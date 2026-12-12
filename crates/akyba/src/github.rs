//! Pull requests from GitHub through the `gh` CLI, already signed in on most machines that use
//! GitHub. Without `gh`, or outside a GitHub repository, there is simply no pull request.

use std::path::Path;
use std::process::{Command, Output};

use akyba_core::github_issues;
use akyba_core::pull_request::{self, GH_FIELDS, GH_LIST_FIELDS, PullRequest};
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
    done.map(|_| ()).ok_or_else(|| "gh couldn't save it (signed in, and allowed to edit the pull request?)".to_owned())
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
            .ok_or("gh isn't signed in: run gh auth login in a terminal.")?;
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

fn gh(root: &Path, args: &[&str]) -> Option<Output> {
    let mut command = Command::new("gh");
    command.args(args).current_dir(root);
    // Started from Finder, Akyba's own PATH lacks Homebrew's bin, where `gh` usually lives.
    let path =
        crate::LOGIN_PATH.get().cloned().unwrap_or_else(|| "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin".to_owned());
    command.env("PATH", path).env("GH_PROMPT_DISABLED", "1");
    let output = command.output().ok()?;
    output.status.success().then_some(output)
}
