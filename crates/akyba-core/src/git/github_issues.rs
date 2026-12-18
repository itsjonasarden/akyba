//! GitHub's issues read into a tracker's tickets (`tracker::Ticket`), from what
//! `gh search issues --json` prints; running `gh` lives in the app. Issues are named `#12`, grouped
//! by their repository and tagged with their labels; GitHub has no priority or due date for them.

use serde::Deserialize;

use crate::tracker::{Scope, Ticket};

/// The fields `gh search issues` is asked for.
pub const GH_SEARCH_FIELDS: &str = "number,title,url,repository,labels,state";

/// The arguments to `gh` that search your open issues: in `repo` (`acme/acme-web`) unless the
/// scope reaches everywhere, or there's no GitHub repo to keep to.
pub fn search_args(scope: &Scope, repo: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> =
        ["search", "issues", "--assignee=@me", "--state=open", "--limit", "200"].map(str::to_owned).to_vec();
    if let Some(repo) = repo.filter(|_| !scope.everywhere) {
        args.push(format!("--repo={repo}"));
    }
    args.extend(["--json".to_owned(), GH_SEARCH_FIELDS.to_owned()]);
    args
}

/// A repo's `owner/name` on GitHub from its remote's address, in either form git writes it.
pub fn repo_of_remote(url: &str) -> Option<String> {
    let url = url.trim();
    let path = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.strip_prefix("https://github.com/"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty() && parts.next().is_none()).then(|| format!("{owner}/{name}"))
}

#[derive(Deserialize)]
struct IssueJson {
    number: u64,
    title: String,
    url: String,
    state: String,
    repository: RepositoryJson,
    #[serde(default)]
    labels: Vec<LabelJson>,
}

#[derive(Deserialize)]
struct RepositoryJson {
    #[serde(rename = "nameWithOwner")]
    name_with_owner: String,
}

#[derive(Deserialize)]
struct LabelJson {
    name: String,
}

/// The issues `gh search issues --json number,title,url,repository,labels,state` printed.
pub fn parse_search(json: &str) -> Result<Vec<Ticket>, serde_json::Error> {
    let issues: Vec<IssueJson> = serde_json::from_str(json)?;
    Ok(issues
        .into_iter()
        .map(|issue| Ticket {
            // The link is the one thing unique across repositories.
            id: issue.url.clone(),
            key: format!("#{}", issue.number),
            title: issue.title,
            status: issue.state,
            status_color: None,
            source: "GitHub Issues".to_owned(),
            stage: None,
            url: issue.url,
            group: Some(issue.repository.name_with_owner),
            list: None,
            priority: None,
            tags: issue.labels.into_iter().map(|label| label.name).collect(),
            due: None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"[
        {"number": 12, "title": "Filter on every list page", "state": "open",
         "url": "https://github.com/acme/acme-web/issues/12",
         "repository": {"name": "acme-web", "nameWithOwner": "acme/acme-web"},
         "labels": [{"name": "frontend", "color": "1d76db"}]},
        {"number": 7, "title": "Retry failed webhooks", "state": "open",
         "url": "https://github.com/acme/acme-api/issues/7",
         "repository": {"name": "acme-api", "nameWithOwner": "acme/acme-api"}, "labels": []}
    ]"#;

    #[test]
    fn issues_become_tickets_named_by_number_and_grouped_by_repository() {
        let tickets = parse_search(SEARCH).expect("parses");
        assert_eq!(tickets[0].key(), "#12");
        assert_eq!(tickets[0].group.as_deref(), Some("acme/acme-web"));
        assert_eq!(tickets[0].tags, ["frontend"]);
        assert_eq!(tickets[0].status, "open");
        assert_eq!(tickets[1].id, "https://github.com/acme/acme-api/issues/7");
        assert!(tickets[1].priority.is_none() && tickets[1].due.is_none() && tickets[1].list.is_none());
    }

    #[test]
    fn the_search_keeps_to_this_repo_unless_told_otherwise() {
        let here = search_args(&Scope::default(), Some("acme/acme-web"));
        assert!(here.contains(&"--repo=acme/acme-web".to_owned()));
        let everywhere = search_args(&Scope { everywhere: true, ..Scope::default() }, Some("acme/acme-web"));
        assert!(!everywhere.iter().any(|arg| arg.starts_with("--repo")));
        assert!(!search_args(&Scope::default(), None).iter().any(|arg| arg.starts_with("--repo")));
    }

    #[test]
    fn remotes_name_their_repo() {
        assert_eq!(repo_of_remote("git@github.com:acme/acme-web.git").as_deref(), Some("acme/acme-web"));
        assert_eq!(repo_of_remote("https://github.com/acme/acme-web").as_deref(), Some("acme/acme-web"));
        assert_eq!(repo_of_remote("ssh://git@github.com/acme/acme-web.git").as_deref(), Some("acme/acme-web"));
        assert_eq!(repo_of_remote("git@gitlab.com:acme/acme-web.git"), None);
    }

    #[test]
    fn nothing_assigned_is_no_tickets() {
        assert_eq!(parse_search("[]").expect("parses"), Vec::<Ticket>::new());
    }
}
