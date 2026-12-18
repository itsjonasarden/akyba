//! A tracker's tickets as Akyba needs them, whichever tracker they come from: a key to start an
//! agent on, a title, a status to show on the pane, and what the Tickets panel filters by. Each
//! tracker (`clickup`, and any added later) reads its own answers into this shape; nothing else in
//! Akyba knows which tracker it is.

pub mod clickup;
pub mod jira;
pub mod linear;
pub mod linked_actions;
pub mod links;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// One ticket, as the picker, the Tickets panel and the pane header show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    /// The tracker's own id, for its links and calls.
    pub id: String,
    /// What people call the ticket (`ABC-123`, `#12`): branches, worktrees and pull requests are
    /// matched on it.
    pub key: String,
    pub title: String,
    pub status: String,
    /// The status's colour in the tracker, `#rrggbb`, when it has one.
    pub status_color: Option<String>,
    /// The tracker it comes from, by name ("Jira"): with several connected, a ticket is told apart
    /// by its tracker and id, so ABC-123 in two trackers stays two tickets.
    pub source: String,
    /// Where the status sits in the work, for trackers that say it rather than give a colour: the
    /// square is then drawn in Akyba's own colours.
    pub stage: Option<Stage>,
    pub url: String,
    /// The tracker's largest grouping it sits in (a space, a team, a project), and its list within.
    pub group: Option<String>,
    pub list: Option<String>,
    /// `urgent`, `high`, `normal` or `low`, when it has one.
    pub priority: Option<String>,
    pub tags: Vec<String>,
    /// When it's due, in milliseconds since 1970.
    pub due: Option<i64>,
}

impl Ticket {
    /// Whether `other` is the same ticket: the same tracker and the same id there.
    pub fn same(&self, other: &Ticket) -> bool {
        self.source == other.source && self.id == other.id
    }

    /// What the ticket is called.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Whether a search matches its key, title or status, ignoring case.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || [self.key(), &self.title, &self.status].iter().any(|text| text.to_lowercase().contains(&query))
    }
}

/// Which of your tickets a repo shows, as its settings keep it per tracker. Nothing chosen is
/// everything assigned to you (on GitHub, everything in the repo's own issues).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Scope {
    /// The tracker's groups to keep to, by its own ids: Jira's project keys, ClickUp's spaces.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// Only what's in the current sprint (Jira).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub current_only: bool,
    /// GitHub: every repository's issues, not only this repo's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub everywhere: bool,
}

impl Scope {
    /// Whether nothing narrows it.
    pub fn is_open(&self) -> bool {
        self.groups.is_empty() && !self.current_only
    }
}

/// Something a scope can keep to, as Settings offers it: the tracker's id and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// Where a ticket's status sits in the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    ToDo,
    Doing,
    Done,
}

/// A day (`2026-12-20`, as Jira and Linear write due dates) as milliseconds since 1970, midnight
/// UTC, when it is one.
pub fn day_in_millis(date: &str) -> Option<i64> {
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

/// Tickets by the tracker they come from, in the order the trackers first appear.
pub fn by_source(tickets: &[Ticket]) -> Vec<(String, Vec<Ticket>)> {
    let mut sources: Vec<(String, Vec<Ticket>)> = Vec::new();
    for ticket in tickets {
        match sources.iter_mut().find(|(source, _)| *source == ticket.source) {
            Some((_, list)) => list.push(ticket.clone()),
            None => sources.push((ticket.source.clone(), vec![ticket.clone()])),
        }
    }
    sources
}

/// The priorities a tracker may give, most pressing first.
pub const PRIORITIES: [&str; 4] = ["urgent", "high", "normal", "low"];

/// When a ticket is due, as the filter offers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Due {
    Overdue,
    NextWeek,
    NoDate,
}

impl Due {
    pub const ALL: [Self; 3] = [Self::Overdue, Self::NextWeek, Self::NoDate];

    pub fn name(self) -> &'static str {
        match self {
            Self::Overdue => "Overdue",
            Self::NextWeek => "Next 7 days",
            Self::NoDate => "No due date",
        }
    }

    /// Where a ticket falls, at `now` (milliseconds); `None` when due later than a week out.
    pub fn of(ticket: &Ticket, now: i64) -> Option<Self> {
        const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;
        match ticket.due {
            None => Some(Self::NoDate),
            Some(due) if due < now => Some(Self::Overdue),
            Some(due) if due < now + WEEK => Some(Self::NextWeek),
            Some(_) => None,
        }
    }
}

/// Which tickets the Tickets panel shows. Within a kind any chosen value matches (to do or
/// review); across kinds all must (to do, and urgent). An empty kind lets everything through.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub statuses: BTreeSet<String>,
    pub priorities: BTreeSet<String>,
    /// Read from `spaces` too, as settings before trackers were one shape saved it.
    #[serde(alias = "spaces")]
    pub groups: BTreeSet<String>,
    pub lists: BTreeSet<String>,
    pub tags: BTreeSet<String>,
    pub due: BTreeSet<Due>,
}

impl Filter {
    /// How many values are chosen, for the filter button's badge.
    pub fn count(&self) -> usize {
        self.statuses.len()
            + self.priorities.len()
            + self.groups.len()
            + self.lists.len()
            + self.tags.len()
            + self.due.len()
    }

    pub fn keeps(&self, ticket: &Ticket, now: i64) -> bool {
        let one_of = |chosen: &BTreeSet<String>, value: Option<&String>| {
            chosen.is_empty() || value.is_some_and(|value| chosen.contains(value))
        };
        one_of(&self.statuses, Some(&ticket.status))
            && one_of(&self.priorities, ticket.priority.as_ref())
            && one_of(&self.groups, ticket.group.as_ref())
            && one_of(&self.lists, ticket.list.as_ref())
            && (self.tags.is_empty() || ticket.tags.iter().any(|tag| self.tags.contains(tag)))
            && (self.due.is_empty() || Due::of(ticket, now).is_some_and(|due| self.due.contains(&due)))
    }
}

/// Adds `value` to `set`, or takes it out if it's there.
pub fn toggle<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

/// Groups tickets by status for the picker, keeping the tracker's order of first appearance.
pub fn by_status(tickets: &[Ticket]) -> Vec<(&str, Vec<&Ticket>)> {
    let mut groups: Vec<(&str, Vec<&Ticket>)> = Vec::new();
    for ticket in tickets {
        match groups.iter_mut().find(|(status, _)| *status == ticket.status) {
            Some((_, group)) => group.push(ticket),
            None => groups.push((&ticket.status, vec![ticket])),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets_from_two_trackers_stay_apart() {
        let in_jira = ticket("ABC-123", "To do");
        let in_linear = Ticket { source: "Linear".into(), ..in_jira.clone() };
        assert!(in_jira.same(&in_jira.clone()));
        assert!(!in_jira.same(&in_linear), "the same key and id in another tracker is another ticket");
        let mixed = [in_jira.clone(), in_linear.clone(), Ticket { id: "2".into(), ..in_jira.clone() }];
        let sources: Vec<(String, usize)> =
            by_source(&mixed).into_iter().map(|(source, tickets)| (source, tickets.len())).collect();
        assert_eq!(sources, [(in_jira.source.clone(), 2), ("Linear".to_owned(), 1)]);
    }

    #[test]
    fn days_count_from_1970() {
        assert_eq!(day_in_millis("1970-01-01"), Some(0));
        assert_eq!(day_in_millis("2000-03-01"), Some(951_868_800_000));
        assert_eq!(day_in_millis("not a date"), None);
    }

    #[test]
    fn a_missing_scope_is_everything() {
        let scope: Scope = serde_json::from_str("{}").expect("parses");
        assert!(scope.is_open() && !scope.everywhere);
        assert_eq!(serde_json::to_string(&Scope::default()).expect("writes"), "{}");
        let narrowed = Scope { groups: vec!["ABC".into()], current_only: true, everywhere: false };
        assert_eq!(
            serde_json::from_str::<Scope>(&serde_json::to_string(&narrowed).expect("writes")).expect("reads"),
            narrowed
        );
    }

    fn ticket(key: &str, status: &str) -> Ticket {
        Ticket {
            id: key.to_lowercase(),
            key: key.to_owned(),
            title: format!("Work on {key}"),
            status: status.to_owned(),
            status_color: None,
            source: "Tracker".to_owned(),
            stage: None,
            url: String::new(),
            group: None,
            list: None,
            priority: None,
            tags: Vec::new(),
            due: None,
        }
    }

    #[test]
    fn search_looks_at_the_key_the_title_and_the_status() {
        let one = ticket("ABC-123", "in progress");
        assert!(one.matches("abc-123") && one.matches("work on") && one.matches("PROGRESS"));
        assert!(!one.matches("review"));
    }

    #[test]
    fn filters_by_every_kind_and_by_any_value_within_one() {
        let mut one = ticket("ABC-123", "to do");
        (one.priority, one.tags, one.due) = (Some("urgent".into()), vec!["billing".into()], Some(1000));
        let mut filter = Filter::default();
        assert!(filter.keeps(&one, 0));
        toggle(&mut filter.statuses, "to do".to_owned());
        toggle(&mut filter.statuses, "review".to_owned());
        assert!(filter.keeps(&one, 0), "any chosen status matches");
        toggle(&mut filter.priorities, "low".to_owned());
        assert!(!filter.keeps(&one, 0), "every kind must match");
        toggle(&mut filter.priorities, "low".to_owned());
        filter.due.insert(Due::Overdue);
        assert!(filter.keeps(&one, 5000) && !filter.keeps(&one, 0));
        assert_eq!(filter.count(), 3);
    }

    #[test]
    fn a_filter_saved_with_spaces_reads_them_as_groups() {
        let filter: Filter = serde_json::from_str(r#"{"spaces": ["Shop"]}"#).expect("reads");
        assert!(filter.groups.contains("Shop"));
    }

    #[test]
    fn tickets_group_by_status_in_order() {
        let tickets = [ticket("ABC-1", "building"), ticket("ABC-2", "ready"), ticket("ABC-3", "building")];
        let groups = by_status(&tickets);
        assert_eq!(groups.iter().map(|(status, _)| *status).collect::<Vec<_>>(), ["building", "ready"]);
    }
}
