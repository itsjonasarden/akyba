//! A pull request's side of the review on GitHub: the threads reviewers left open, as comments in
//! To send, and the ways the repository allows merging. Only the reading and the arguments live
//! here; `gh` itself runs in the app.

use serde_json::Value;

use super::model::{Anchor, Author, Comment, Delivery};

/// GitHub's GraphQL query for a pull request's review threads, for `gh api graphql` with `owner`,
/// `name` and `number`.
pub const THREADS_QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){reviewThreads(first:100){nodes{id isResolved path line startLine diffSide comments(first:1){nodes{body createdAt diffHunk author{login}}}}}}}}";

/// The arguments for `gh` to fetch `THREADS_QUERY` for pull request `number` of the repository it
/// runs in (`gh` fills in `{owner}` and `{repo}`).
#[must_use]
pub fn threads_args(number: u64) -> Vec<String> {
    [
        "api".to_owned(),
        "graphql".to_owned(),
        "-f".to_owned(),
        format!("query={THREADS_QUERY}"),
        "-F".to_owned(),
        "owner={owner}".to_owned(),
        "-F".to_owned(),
        "name={repo}".to_owned(),
        "-F".to_owned(),
        format!("number={number}"),
    ]
    .into()
}

/// The unresolved threads in an answer to `THREADS_QUERY`, each as a comment in To send: on its
/// lines (or its file, once the lines are gone), from its reviewer, with the first comment's words
/// and the code it was left on. Nothing when the answer can't be read.
#[must_use]
pub fn threads(json: &str) -> Vec<Comment> {
    let Ok(value) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let nodes = value
        .pointer("/data/repository/pullRequest/reviewThreads/nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    nodes
        .iter()
        .filter(|thread| !thread.get("isResolved").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|thread| {
            let text = |node: &Value, key: &str| node.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            let id = text(thread, "id");
            let path = text(thread, "path");
            let first = thread.pointer("/comments/nodes/0")?;
            let body = text(first, "body").trim().to_owned();
            if path.is_empty() || body.is_empty() {
                return None;
            }
            let number =
                |key: &str| thread.get(key).and_then(Value::as_u64).and_then(|line| usize::try_from(line).ok());
            let anchor = match number("line") {
                Some(end) => Anchor::Lines {
                    path,
                    start: number("startLine").unwrap_or(end).min(end),
                    end,
                    removed: text(thread, "diffSide") == "LEFT",
                },
                // GitHub gives no line once the code it was on has changed.
                None => Anchor::File { path },
            };
            let code = match &anchor {
                Anchor::Lines { start, end, removed, .. } => {
                    quoted(&text(first, "diffHunk"), end + 1 - start, *removed)
                }
                _ => Vec::new(),
            };
            let written =
                chrono::DateTime::parse_from_rfc3339(&text(first, "createdAt")).map_or(0, |at| at.timestamp());
            let login = first.pointer("/author/login").and_then(Value::as_str).unwrap_or("someone").to_owned();
            Some(Comment {
                id: format!("github-{id}"),
                author: Author::GitHub { login, thread: (!id.is_empty()).then_some(id) },
                anchor,
                code,
                text: body,
                delivery: Delivery::Queued,
                written,
            })
        })
        .collect()
}

/// The last `count` lines of the side commented on, out of the hunk GitHub sends with a thread: it
/// ends at the thread's line.
fn quoted(hunk: &str, count: usize, removed: bool) -> Vec<String> {
    let skip = if removed { '+' } else { '-' };
    let lines: Vec<&str> =
        hunk.lines().skip(1).filter(|line| !line.starts_with(skip) && !line.starts_with('\\')).collect();
    lines[lines.len().saturating_sub(count)..].iter().map(|line| line.get(1..).unwrap_or_default().to_owned()).collect()
}

/// A way of merging a pull request on GitHub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MergeMethod {
    Squash,
    Merge,
    Rebase,
}

impl MergeMethod {
    /// Its words in the Merge menu.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Squash => "Squash and merge",
            Self::Merge => "Create a merge commit",
            Self::Rebase => "Rebase and merge",
        }
    }

    /// What it does with the branch's `commits`, under its label.
    #[must_use]
    pub fn detail(self, commits: usize) -> String {
        let commits = if commits == 1 { "1 commit".to_owned() } else { format!("{commits} commits") };
        match self {
            Self::Squash => "one commit on main".to_owned(),
            Self::Merge => format!("keeps all {commits}"),
            Self::Rebase => format!("{commits}, no merge commit"),
        }
    }

    /// The arguments for `gh` to merge pull request `number` this way.
    #[must_use]
    pub fn gh_args(self, number: u64) -> Vec<String> {
        let how = match self {
            Self::Squash => "--squash",
            Self::Merge => "--merge",
            Self::Rebase => "--rebase",
        };
        vec!["pr".to_owned(), "merge".to_owned(), number.to_string(), how.to_owned()]
    }
}

/// The ways the repository allows merging, from `gh repo view --json
/// squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed`, in the menu's order. All of them when
/// the answer can't be read: GitHub refuses one it doesn't allow, and says why.
#[must_use]
pub fn merge_methods(json: &str) -> Vec<MergeMethod> {
    let Ok(value) = serde_json::from_str::<Value>(json) else {
        return vec![MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase];
    };
    [
        ("squashMergeAllowed", MergeMethod::Squash),
        ("mergeCommitAllowed", MergeMethod::Merge),
        ("rebaseMergeAllowed", MergeMethod::Rebase),
    ]
    .into_iter()
    .filter(|(key, _)| value.get(key).and_then(Value::as_bool).unwrap_or(false))
    .map(|(_, method)| method)
    .collect()
}

/// The arguments for `gh` to approve pull request `number`.
#[must_use]
pub fn approve_args(number: u64) -> Vec<String> {
    vec!["pr".to_owned(), "review".to_owned(), number.to_string(), "--approve".to_owned()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREADS: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[
      {"id":"T1","isResolved":false,"path":"src/cart.ts","line":14,"startLine":13,"diffSide":"RIGHT",
       "comments":{"nodes":[{"body":" Round once, at the end. ","createdAt":"2026-12-20T10:00:00Z",
         "diffHunk":"@@ -10,4 +10,5 @@ fn total\n a\n-b\n+total = round(total)\n+return total","author":{"login":"octo"}}]}},
      {"id":"T2","isResolved":true,"path":"src/cart.ts","line":2,"startLine":null,"diffSide":"RIGHT",
       "comments":{"nodes":[{"body":"Done already","createdAt":"2026-12-20T10:00:00Z","diffHunk":"","author":{"login":"octo"}}]}},
      {"id":"T3","isResolved":false,"path":"src/old.ts","line":null,"startLine":null,"diffSide":"RIGHT",
       "comments":{"nodes":[{"body":"Why is this here?","createdAt":"2026-12-21T09:30:00Z","diffHunk":"@@ -1 +1 @@","author":null}]}},
      {"id":"T4","isResolved":false,"path":"src/tax.ts","line":11,"startLine":null,"diffSide":"LEFT",
       "comments":{"nodes":[{"body":"Keep this check","createdAt":"bad","diffHunk":"@@ -10,2 +10,1 @@\n ok\n-if (rate < 0) throw\n+ok2","author":{"login":"rev"}}]}},
      {"id":"T5","isResolved":false,"path":"src/x.ts","line":1,"comments":{"nodes":[]}}
    ]}}}}}"#;

    /// A comment as the test sees it: id, author, anchor, code, words, when written.
    type Row<'a> = (&'a str, &'a Author, &'a Anchor, Vec<&'a str>, &'a str, i64);

    #[test]
    fn reads_open_threads_into_comments() {
        let comments = threads(THREADS);
        let summary: Vec<Row> = comments
            .iter()
            .map(|comment| {
                (
                    comment.id.as_str(),
                    &comment.author,
                    &comment.anchor,
                    comment.code.iter().map(String::as_str).collect(),
                    comment.text.as_str(),
                    comment.written,
                )
            })
            .collect();
        let github =
            |login: &str, thread: &str| Author::GitHub { login: login.to_owned(), thread: Some(thread.to_owned()) };
        assert_eq!(
            summary,
            [
                (
                    "github-T1",
                    &github("octo", "T1"),
                    &Anchor::Lines { path: "src/cart.ts".to_owned(), start: 13, end: 14, removed: false },
                    vec!["total = round(total)", "return total"],
                    "Round once, at the end.",
                    1_797_760_800,
                ),
                (
                    "github-T3",
                    &github("someone", "T3"),
                    &Anchor::File { path: "src/old.ts".to_owned() },
                    vec![],
                    "Why is this here?",
                    1_797_845_400,
                ),
                (
                    "github-T4",
                    &github("rev", "T4"),
                    &Anchor::Lines { path: "src/tax.ts".to_owned(), start: 11, end: 11, removed: true },
                    vec!["if (rate < 0) throw"],
                    "Keep this check",
                    0,
                ),
            ]
        );
        assert!(comments.iter().all(|comment| comment.delivery == Delivery::Queued), "they go in To send");
        assert_eq!(threads("not json"), []);
        assert_eq!(threads(r#"{"data":{"repository":null}}"#), []);
    }

    #[test]
    fn offers_the_merge_methods_the_repository_allows() {
        let allowed =
            merge_methods(r#"{"mergeCommitAllowed":false,"rebaseMergeAllowed":true,"squashMergeAllowed":true}"#);
        assert_eq!(allowed, [MergeMethod::Squash, MergeMethod::Rebase]);
        assert_eq!(merge_methods("gh: not found"), [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase]);
        assert_eq!(MergeMethod::Rebase.gh_args(42), ["pr", "merge", "42", "--rebase"]);
        assert_eq!(MergeMethod::Merge.detail(5), "keeps all 5 commits");
        assert_eq!(approve_args(42), ["pr", "review", "42", "--approve"]);
    }
}
