//! A repo's open pull requests, as `gh pr list` gives them, to start an agent on one: each in a
//! worktree of its own on the pull request's branch, as a task like any other.

use serde::Deserialize;

use crate::git::pull_request::Checks;

/// The fields Akyba asks `gh pr list` for.
pub const GH_FIELDS: &str = "number,title,url,author,headRefName,isDraft,updatedAt,statusCheckRollup,body";

/// An open pull request: who opened it, its branch, its checks, when it last changed, and its
/// description, which a search looks in.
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
    /// Its description, as written on GitHub; empty when it has none.
    pub body: String,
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
    /// `null` from older `gh`s and for a pull request without one.
    #[serde(default)]
    body: Option<String>,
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
            updated: crate::agents::session_usage::iso_to_unix(&pr.updated_at),
            body: pr.body.unwrap_or_default(),
        })
        .collect()
}

impl OpenPullRequest {
    /// Whether a search finds this pull request; see [`matches`].
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        matches(self.number, &self.title, &self.body, query)
    }
}

/// Whether a search finds a pull request, ignoring case: every word of it must be in its title or
/// description, or, written as a number (`123` or `#123`), be how its number starts, so the list
/// narrows as the number is typed. Nothing typed finds them all. The iPhone's search
/// (`PullRequestList.Item.matches`) does the same.
#[must_use]
pub fn matches(number: u64, title: &str, body: &str, query: &str) -> bool {
    let (title, body) = (title.to_lowercase(), body.to_lowercase());
    let number = number.to_string();
    query.to_lowercase().split_whitespace().all(|word| {
        let digits = word.strip_prefix('#').unwrap_or(word);
        let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        (is_number && number.starts_with(digits)) || title.contains(word) || body.contains(word)
    })
}

/// The local branch a pull request is checked out on: its own branch's name, made safe for a
/// folder, and its number when the name leaves nothing.
#[must_use]
pub fn branch(pr: &OpenPullRequest) -> String {
    let name = crate::git::branch_for(&pr.branch);
    if name.is_empty() { format!("pr-{}", pr.number) } else { name }
}

/// The first message an agent started on a pull request gets, unless the person changed it.
pub const FIRST_MESSAGE: &str = "Review pull request #{number} ({title}): read the changes, run the tests, and list the problems. Don't change anything yet.";

/// `template` with the pull request filled in: `{number}`, `{title}`, `{branch}` and `{url}`. Nothing
/// when it's empty, so the agent starts without a message.
#[must_use]
pub fn first_message(template: &str, pull_request: &OpenPullRequest) -> Option<String> {
    let template = template.trim();
    (!template.is_empty()).then(|| {
        template
            .replace("{number}", &pull_request.number.to_string())
            .replace("{title}", &pull_request.title)
            .replace("{branch}", &pull_request.branch)
            .replace("{url}", &pull_request.url)
    })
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
        assert_eq!(prs[0].body, "");
        let described =
            parse(r#"[{"number":159,"title":"Round VAT","headRefName":"vat","body":"Rounds **half up**."}]"#);
        assert_eq!(described[0].body, "Rounds **half up**.");
        assert_eq!(parse("not json"), []);
    }

    #[test]
    fn a_search_finds_a_pull_request_by_number_title_or_description() {
        let pull_request = OpenPullRequest {
            number: 168,
            title: "Filter on every list page".to_owned(),
            url: String::new(),
            author: "riley-acme".to_owned(),
            branch: "abc-244-list-filters".to_owned(),
            draft: false,
            checks: Checks::default(),
            updated: None,
            body: "Adds a status filter to the Orders and Invoices pages.".to_owned(),
        };
        let finds = |query: &str| pull_request.matches(query);
        // Nothing typed finds everything.
        assert!(finds(""));
        assert!(finds("   "));
        // Its number, with or without #, and as it's being typed.
        assert!(finds("168"));
        assert!(finds("#168"));
        assert!(finds("#16"));
        assert!(!finds("#169"));
        assert!(!finds("1680"));
        // Its title and its description, whatever the case.
        assert!(finds("list page"));
        assert!(finds("FILTER"));
        assert!(finds("invoices"));
        // Every word, wherever each is.
        assert!(finds("filter invoices"));
        assert!(finds("#168 orders"));
        assert!(!finds("filter refunds"));
        assert!(!finds("#169 orders"));
        // A number in its words finds it too.
        let numbered = OpenPullRequest { body: "Fixes ABC-123 and 404s.".to_owned(), ..pull_request.clone() };
        assert!(numbered.matches("404"));
        assert!(numbered.matches("abc-123"));
        // No match.
        assert!(!finds("payments"));
        // Neither the author nor the branch is searched.
        assert!(!finds("riley"));
    }

    #[test]
    fn a_first_message_names_the_pull_request() {
        let pull_request = OpenPullRequest {
            number: 168,
            title: "Filter on every list page".to_owned(),
            url: "https://github.com/acme/acme-web/pull/168".to_owned(),
            author: "riley-acme".to_owned(),
            branch: "abc-244-list-filters".to_owned(),
            draft: false,
            checks: Checks::default(),
            updated: None,
            body: String::new(),
        };
        assert_eq!(
            first_message(FIRST_MESSAGE, &pull_request).as_deref(),
            Some(
                "Review pull request #168 (Filter on every list page): read the changes, run the tests, and list the problems. Don't change anything yet."
            )
        );
        assert_eq!(
            first_message("Check {branch} at {url}", &pull_request).as_deref(),
            Some("Check abc-244-list-filters at https://github.com/acme/acme-web/pull/168")
        );
        assert_eq!(first_message("  ", &pull_request), None);
    }
}
