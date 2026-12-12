//! Linear's issues read into a tracker's tickets (`tracker::Ticket`), through its GraphQL API
//! (`https://api.linear.app/graphql`); the calls live in the app. An issue's state is drawn by its
//! type (started is in progress) in Akyba's colours; its team is the group and its project the
//! list. Linear's sprints are cycles, so "open sprint only" is the active cycle.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tracker::{Choice, Scope, Stage, Ticket};

/// Where every call goes.
pub const ENDPOINT: &str = "https://api.linear.app/graphql";

/// One page of the issues the filter keeps, freshest first.
const ISSUES: &str = "query Issues($filter: IssueFilter, $after: String) {
  issues(filter: $filter, first: 100, after: $after, orderBy: updatedAt) {
    nodes {
      id identifier title url priority dueDate
      state { name type }
      team { name }
      project { name }
      labels { nodes { name } }
    }
    pageInfo { hasNextPage endCursor }
  }
}";

/// The teams you can see, for a scope to keep to.
pub const TEAMS: &str = "query Teams { teams(first: 250) { nodes { id name } } }";

/// Who the key or token belongs to.
pub const VIEWER: &str = "query Viewer { viewer { name displayName } }";

/// Issues assigned to you that aren't done, in the scope's teams and the active cycle.
pub fn filter(scope: &Scope) -> Value {
    let mut filter = json!({
        "assignee": { "isMe": { "eq": true } },
        "state": { "type": { "nin": ["completed", "canceled", "duplicate"] } },
    });
    if !scope.groups.is_empty() {
        filter["team"] = json!({ "id": { "in": scope.groups } });
    }
    if scope.current_only {
        filter["cycle"] = json!({ "isActive": { "eq": true } });
    }
    filter
}

/// The body of a request for one page of issues, after `after` when there was a page before.
pub fn issues_request(scope: &Scope, after: Option<&str>) -> String {
    json!({ "query": ISSUES, "variables": { "filter": filter(scope), "after": after } }).to_string()
}

/// The body of a request with no variables (`TEAMS`, `VIEWER`).
pub fn request(query: &str) -> String {
    json!({ "query": query }).to_string()
}

#[derive(Deserialize)]
struct Answer<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<Problem>,
}

#[derive(Deserialize)]
struct Problem {
    message: String,
}

/// What a GraphQL answer holds, or the first thing it says went wrong.
fn data<T: for<'de> Deserialize<'de>>(json: &str) -> Result<T, String> {
    let answer: Answer<T> = serde_json::from_str(json).map_err(|error| error.to_string())?;
    if let Some(problem) = answer.errors.into_iter().next() {
        return Err(problem.message);
    }
    answer.data.ok_or_else(|| "Linear answered with nothing.".to_owned())
}

#[derive(Deserialize)]
struct IssuesData {
    issues: Connection<IssueJson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Connection<T> {
    nodes: Vec<T>,
    page_info: Option<PageInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueJson {
    id: String,
    identifier: String,
    title: String,
    url: String,
    #[serde(default)]
    priority: f64,
    due_date: Option<String>,
    state: Option<StateJson>,
    team: Option<Named>,
    project: Option<Named>,
    labels: Option<Labels>,
}

#[derive(Deserialize)]
struct StateJson {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Labels {
    nodes: Vec<Named>,
}

/// Linear's priorities on Akyba's scale: 1 urgent, 2 high, 3 medium, 4 low; 0 is none.
fn priority(value: f64) -> Option<String> {
    let ours = match value.round() {
        1.0 => "urgent",
        2.0 => "high",
        3.0 => "normal",
        4.0 => "low",
        _ => return None,
    };
    Some(ours.to_owned())
}

/// A page of issues, and the cursor for the next when there is one.
pub fn parse_issues(json: &str) -> Result<(Vec<Ticket>, Option<String>), String> {
    let issues = data::<IssuesData>(json)?.issues;
    let next = issues.page_info.filter(|page| page.has_next_page).and_then(|page| page.end_cursor);
    let tickets = issues
        .nodes
        .into_iter()
        .map(|issue| {
            let stage = issue.state.as_ref().map(|state| match state.kind.as_str() {
                "started" => Stage::Doing,
                "completed" | "canceled" | "duplicate" => Stage::Done,
                _ => Stage::ToDo,
            });
            Ticket {
                id: issue.id,
                key: issue.identifier,
                title: issue.title,
                status: issue.state.map(|state| state.name).unwrap_or_default(),
                status_color: None,
                source: "Linear".to_owned(),
                stage,
                url: issue.url,
                group: issue.team.map(|team| team.name),
                list: issue.project.map(|project| project.name),
                priority: priority(issue.priority),
                tags: issue
                    .labels
                    .map(|labels| labels.nodes.into_iter().map(|label| label.name).collect())
                    .unwrap_or_default(),
                due: issue.due_date.as_deref().and_then(crate::tracker::day_in_millis),
            }
        })
        .collect();
    Ok((tickets, next))
}

/// The teams a scope can keep to.
pub fn parse_teams(json: &str) -> Result<Vec<Choice>, String> {
    #[derive(Deserialize)]
    struct TeamsData {
        teams: Connection<Team>,
    }
    #[derive(Deserialize)]
    struct Team {
        id: String,
        name: String,
    }
    Ok(data::<TeamsData>(json)?.teams.nodes.into_iter().map(|team| Choice { id: team.id, name: team.name }).collect())
}

/// Who the key or token belongs to.
pub fn parse_viewer(json: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct ViewerData {
        viewer: Viewer,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Viewer {
        name: Option<String>,
        display_name: Option<String>,
    }
    let viewer = data::<ViewerData>(json)?.viewer;
    viewer
        .name
        .or(viewer.display_name)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "Linear didn't say whose key it is.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"{"data": {"issues": {
        "nodes": [
            {"id": "a1", "identifier": "ABC-123", "title": "Filter on every list page",
             "url": "https://linear.app/acme/issue/ABC-123", "priority": 1, "dueDate": "2026-12-20",
             "state": {"name": "In Progress", "type": "started"}, "team": {"name": "Acme Web"},
             "project": {"name": "Checkout"}, "labels": {"nodes": [{"name": "frontend"}]}},
            {"id": "a2", "identifier": "ABC-124", "title": "Retry failed webhooks",
             "url": "https://linear.app/acme/issue/ABC-124", "priority": 0, "dueDate": null,
             "state": {"name": "Todo", "type": "unstarted"}, "team": {"name": "Acme Web"},
             "project": null, "labels": {"nodes": []}}
        ],
        "pageInfo": {"hasNextPage": true, "endCursor": "c2"}}}}"#;

    #[test]
    fn issues_become_tickets() {
        let (tickets, next) = parse_issues(PAGE).expect("parses");
        let first = &tickets[0];
        assert_eq!((first.key(), first.status.as_str(), first.stage), ("ABC-123", "In Progress", Some(Stage::Doing)));
        assert_eq!(first.status_color, None, "never Linear's own colour");
        assert_eq!((first.group.as_deref(), first.list.as_deref()), (Some("Acme Web"), Some("Checkout")));
        assert_eq!(
            (first.priority.as_deref(), first.tags.as_slice()),
            (Some("urgent"), ["frontend".to_owned()].as_slice())
        );
        assert_eq!(first.due, Some(1_797_724_800_000));
        let second = &tickets[1];
        assert_eq!((second.stage, second.priority.as_deref(), second.list.as_deref()), (Some(Stage::ToDo), None, None));
        assert_eq!(next.as_deref(), Some("c2"));
    }

    #[test]
    fn an_error_says_what_linear_said() {
        let json = r#"{"data": null, "errors": [{"message": "Authentication required, not authenticated"}]}"#;
        assert_eq!(parse_issues(json).err().as_deref(), Some("Authentication required, not authenticated"));
    }

    #[test]
    fn the_scope_narrows_the_filter() {
        let open = filter(&Scope::default());
        assert_eq!(open["assignee"]["isMe"]["eq"], true);
        assert_eq!(open["state"]["type"]["nin"], json!(["completed", "canceled", "duplicate"]));
        assert!(open.get("team").is_none() && open.get("cycle").is_none());
        let narrowed = filter(&Scope { groups: vec!["t1".into()], current_only: true, everywhere: false });
        assert_eq!(narrowed["team"]["id"]["in"], json!(["t1"]));
        assert_eq!(narrowed["cycle"]["isActive"]["eq"], true);
        let body: Value = serde_json::from_str(&issues_request(&Scope::default(), Some("c2"))).expect("json");
        assert_eq!(body["variables"]["after"], "c2");
    }

    #[test]
    fn teams_and_the_viewer() {
        let teams =
            parse_teams(r#"{"data": {"teams": {"nodes": [{"id": "t1", "name": "Acme Web"}]}}}"#).expect("parses");
        assert_eq!(teams, vec![Choice { id: "t1".into(), name: "Acme Web".into() }]);
        assert_eq!(
            parse_viewer(r#"{"data": {"viewer": {"name": "Alex Doe", "displayName": "alex"}}}"#).as_deref(),
            Ok("Alex Doe")
        );
    }
}
