//! A repo's open pull requests, as `gh pr list` gives them, to start an agent on one: each in a
//! worktree of its own on the pull request's branch, as a task like any other.

use serde::Deserialize;

use crate::pull_request::Checks;

/// The fields Akyba asks `gh pr list` for.
pub const GH_FIELDS: &str = "number,title,url,author,headRefName,isDraft,updatedAt,statusCheckRollup";

/// An open pull request: who opened it, its branch, its checks, and when it last changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub branch: String,
    pub draft: bool,
    pub checks: Checks,
    /// When it last changed, in Unix seconds.
    pub updated: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    number: u64,
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    author: Option<Author>,
    head_ref_name: String,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    status_check_rollup: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Author {
    login: String,
}

/// Reads `gh pr list --json`'s answer; nothing when it isn't one.
#[must_use]
pub fn parse(json: &str) -> Vec<OpenPullRequest> {
    let listed: Vec<Listed> = serde_json::from_str(json).unwrap_or_default();
    listed
        .into_iter()
        .map(|pr| OpenPullRequest {
            number: pr.number,
            title: pr.title,
            url: pr.url,
            author: pr.author.map(|author| author.login).unwrap_or_default(),
            branch: pr.head_ref_name,
            draft: pr.is_draft,
            checks: Checks::from_rollup(&pr.status_check_rollup),
            updated: crate::session_usage::iso_to_unix(&pr.updated_at),
        })
        .collect()
}

/// The local branch a pull request is checked out on: its own branch's name, made safe for a
/// folder, and its number when the name leaves nothing.
#[must_use]
pub fn branch(pr: &OpenPullRequest) -> String {
    let name = crate::git::branch_for(&pr.branch);
    if name.is_empty() { format!("pr-{}", pr.number) } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_open_pull_request() {
        let json = r#"[{"number":158,"title":"Round VAT half up","author":{"login":"sam"},"headRefName":"abc-236/vat",
            "isDraft":false,"updatedAt":"2026-12-13T10:00:00Z","statusCheckRollup":[
            {"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":""},
            {"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":""}]}]"#;
        let prs = parse(json);
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].author, "sam");
        assert_eq!(prs[0].checks.passed, 1);
        assert_eq!(prs[0].checks.failed.len(), 1);
        assert!(prs[0].updated.is_some());
        assert_eq!(branch(&prs[0]), "abc-236-vat");
        assert_eq!(parse("not json"), []);
    }
}
