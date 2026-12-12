//! Jira's issues read into a tracker's tickets (`tracker::Ticket`), from what its search
//! (`/rest/api/3/search/jql`) returns; the calls live in the app. An issue's status is drawn by its
//! category (to do, in progress, done) in Akyba's colours, never Jira's; its project is the group
//! and its type (bug, story) the list.

use serde::Deserialize;

use crate::tracker::{Stage, Ticket};

/// What the search asks for: open issues assigned to you, freshest first.
pub const JQL: &str = "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC";
/// The fields each issue comes with.
pub const FIELDS: &str = "summary,status,priority,duedate,labels,project,issuetype";

/// One page of a search, and the token for the next when there is one.
pub struct Page {
    pub tickets: Vec<Ticket>,
    pub next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchJson {
    #[serde(default)]
    issues: Vec<IssueJson>,
    next_page_token: Option<String>,
    #[serde(default)]
    is_last: Option<bool>,
}

#[derive(Deserialize)]
struct IssueJson {
    id: String,
    key: String,
    fields: FieldsJson,
}

#[derive(Deserialize)]
struct FieldsJson {
    #[serde(default)]
    summary: String,
    status: Option<StatusJson>,
    priority: Option<NamedJson>,
    duedate: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    project: Option<NamedJson>,
    issuetype: Option<NamedJson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusJson {
    name: String,
    status_category: Option<CategoryJson>,
}

#[derive(Deserialize)]
struct CategoryJson {
    key: String,
}

#[derive(Deserialize)]
struct NamedJson {
    name: String,
}

/// Jira's priorities on Akyba's scale: Highest is urgent, Lowest is low.
fn priority(name: &str) -> Option<String> {
    let ours = match name.to_lowercase().as_str() {
        "highest" | "blocker" | "critical" => "urgent",
        "high" | "major" => "high",
        "medium" => "normal",
        "low" | "lowest" | "minor" | "trivial" => "low",
        _ => return None,
    };
    Some(ours.to_owned())
}

/// `2026-12-20` as milliseconds since 1970 (midnight UTC), when it is a date.
fn due(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some((era * 146_097 + day_of_era - 719_468) * 86_400_000)
}

/// A page of what the search returned, with each issue's link under `site`
/// (`https://acme.atlassian.net`).
pub fn parse_search(json: &str, site: &str) -> Result<Page, serde_json::Error> {
    let search: SearchJson = serde_json::from_str(json)?;
    let site = site.trim_end_matches('/');
    let tickets = search
        .issues
        .into_iter()
        .map(|issue| {
            let fields = issue.fields;
            let stage =
                fields.status.as_ref().and_then(|status| status.status_category.as_ref()).map(
                    |category| match category.key.as_str() {
                        "indeterminate" => Stage::Doing,
                        "done" => Stage::Done,
                        _ => Stage::ToDo,
                    },
                );
            Ticket {
                url: format!("{site}/browse/{}", issue.key),
                id: issue.id,
                key: issue.key,
                title: fields.summary,
                status: fields.status.map(|status| status.name).unwrap_or_default(),
                status_color: None,
                stage,
                group: fields.project.map(|project| project.name),
                list: fields.issuetype.map(|kind| kind.name),
                priority: fields.priority.and_then(|named| priority(&named.name)),
                tags: fields.labels,
                due: fields.duedate.as_deref().and_then(due),
            }
        })
        .collect();
    let next = search.next_page_token.filter(|_| search.is_last != Some(true));
    Ok(Page { tickets, next })
}

/// Who the email and token belong to, from `/rest/api/3/myself`.
pub fn parse_myself(json: &str) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Myself {
        display_name: Option<String>,
        email_address: Option<String>,
    }
    let myself: Myself = serde_json::from_str(json).ok()?;
    myself.display_name.or(myself.email_address).filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"{"issues": [
        {"id": "10001", "key": "ABC-123", "fields": {
            "summary": "Filter on every list page",
            "status": {"name": "In Review", "statusCategory": {"key": "indeterminate"}},
            "priority": {"name": "Highest"}, "duedate": "2026-12-20", "labels": ["frontend"],
            "project": {"name": "Acme Web"}, "issuetype": {"name": "Story"}}},
        {"id": "10002", "key": "ABC-124", "fields": {
            "summary": "Retry failed webhooks",
            "status": {"name": "Backlog", "statusCategory": {"key": "new"}},
            "priority": {"name": "Medium"}, "duedate": null, "labels": [],
            "project": {"name": "Acme Web"}, "issuetype": {"name": "Bug"}}}
    ], "nextPageToken": "abc", "isLast": false}"#;

    #[test]
    fn issues_become_tickets() {
        let page = parse_search(PAGE, "https://acme.atlassian.net/").expect("parses");
        let first = &page.tickets[0];
        assert_eq!(first.key(), "ABC-123");
        assert_eq!(first.url, "https://acme.atlassian.net/browse/ABC-123");
        assert_eq!(first.status, "In Review");
        assert_eq!(first.stage, Some(Stage::Doing));
        assert_eq!(first.status_color, None, "never Jira's own colour");
        assert_eq!(first.priority.as_deref(), Some("urgent"));
        assert_eq!(first.group.as_deref(), Some("Acme Web"));
        assert_eq!(first.list.as_deref(), Some("Story"));
        assert_eq!(first.tags, ["frontend"]);
        assert_eq!(first.due, Some(1_797_724_800_000));
        let second = &page.tickets[1];
        assert_eq!((second.stage, second.priority.as_deref(), second.due), (Some(Stage::ToDo), Some("normal"), None));
        assert_eq!(page.next.as_deref(), Some("abc"));
    }

    #[test]
    fn the_last_page_has_no_next() {
        let page =
            parse_search(r#"{"issues": [], "nextPageToken": "x", "isLast": true}"#, "https://acme.atlassian.net")
                .expect("parses");
        assert_eq!((page.tickets.len(), page.next), (0, None));
    }

    #[test]
    fn dates_count_from_1970() {
        assert_eq!(due("1970-01-01"), Some(0));
        assert_eq!(due("2000-03-01"), Some(951_868_800_000));
        assert_eq!(due("not a date"), None);
    }

    #[test]
    fn priorities_land_on_our_scale() {
        assert_eq!(priority("Lowest").as_deref(), Some("low"));
        assert_eq!(priority("Custom"), None);
    }

    #[test]
    fn myself_is_the_display_name() {
        assert_eq!(
            parse_myself(r#"{"displayName": "Alex Doe", "emailAddress": "alex@acme.test"}"#).as_deref(),
            Some("Alex Doe")
        );
        assert_eq!(parse_myself("{}"), None);
    }
}
