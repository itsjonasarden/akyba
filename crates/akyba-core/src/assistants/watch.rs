//! Watching without a model: which sources are due a fetch, how what they bring is batched for
//! triage, and how often one source may notify at once. Triage runs only when a fetch found
//! something new, and takes every new item found in the same minute in one turn, up to a cap;
//! what's past the cap waits its turn in `pending.jsonl`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Source;
use super::items::{Cursors, Item};

/// The shortest a source's interval may be, in minutes.
pub const FLOOR_MINUTES: u32 = 2;

/// How often a source is looked at when nobody says: where each look takes a model
/// ([`super::reach::Upstream::takes_a_model`]), seldom enough that a day of it stays small.
pub const EVERY: u32 = 5;
pub const EVERY_WITH_MODEL: u32 = 30;

/// The shortest interval where each look takes a model.
pub const FLOOR_WITH_MODEL: u32 = 15;

/// How many items one triage turn takes.
pub const BATCH_ITEMS: usize = 40;

/// How much text one triage turn takes, items cut to `frame::ITEM_CHARACTERS` counted.
pub const BATCH_CHARACTERS: usize = 30_000;

/// How many urgent notifications one source may send in an hour; the rest go to the digest,
/// marked as having been urgent. The worst a hostile mail can do is make itself urgent, and this
/// keeps that from becoming a flood.
pub const URGENT_PER_HOUR: usize = 3;

/// The sources due a fetch at `now`: each whose last try is at least its interval ago.
#[must_use]
pub fn due<'a>(sources: &'a [Source], cursors: &Cursors, now: i64) -> Vec<&'a Source> {
    sources
        .iter()
        .filter(|source| {
            let every = i64::from(source.every_minutes.max(FLOOR_MINUTES)) * 60;
            cursors.get(&source.id).is_none_or(|cursor| now - cursor.tried >= every)
        })
        .collect()
}

/// The first batch of `waiting` for one triage turn, and what's left for the next.
#[must_use]
pub fn batch(mut waiting: Vec<Item>) -> (Vec<Item>, Vec<Item>) {
    let mut characters = 0;
    let mut taken = 0;
    for item in &waiting {
        let size = item.text.chars().count().min(super::frame::ITEM_CHARACTERS);
        if taken == BATCH_ITEMS || (taken > 0 && characters + size > BATCH_CHARACTERS) {
            break;
        }
        characters += size;
        taken += 1;
    }
    let rest = waiting.split_off(taken);
    (waiting, rest)
}

/// When each source last notified at once, Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Urgent {
    #[serde(default)]
    pub by_source: BTreeMap<String, Vec<i64>>,
}

impl Urgent {
    /// Whether `source` may notify at once at `now`; when it may, it's counted.
    pub fn allow(&mut self, source: &str, now: i64) -> bool {
        let times = self.by_source.entry(source.to_owned()).or_default();
        times.retain(|at| now - at < 3600);
        if times.len() >= URGENT_PER_HOUR {
            return false;
        }
        times.push(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::items::Cursor;

    fn source(id: &str, every: u32) -> Source {
        Source {
            id: id.into(),
            server: "mail".into(),
            tool: "list_messages".into(),
            arguments: serde_json::json!({}),
            every_minutes: every,
            label: "Mail".into(),
            items_at: None,
            id_field: None,
            ..Default::default()
        }
    }

    fn item(size: usize) -> Item {
        Item {
            key: size.to_string(),
            source: "Mail".into(),
            title: String::new(),
            text: "x".repeat(size),
            ..Default::default()
        }
    }

    #[test]
    fn a_source_is_due_after_its_interval_and_never_more_often_than_the_floor() {
        let sources = [source("mail", 5), source("chat", 1)];
        let mut cursors = Cursors::new();
        let ids = |due: Vec<&Source>| due.into_iter().map(|source| source.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(due(&sources, &cursors, 1000)), ["mail", "chat"], "never fetched: both");
        cursors.insert("mail".into(), Cursor { tried: 1000, ..Cursor::default() });
        cursors.insert("chat".into(), Cursor { tried: 1000, ..Cursor::default() });
        assert!(due(&sources, &cursors, 1060).is_empty(), "a minute on: chat's floor is two");
        assert_eq!(ids(due(&sources, &cursors, 1120)), ["chat"]);
        assert_eq!(ids(due(&sources, &cursors, 1300)), ["mail", "chat"]);
    }

    #[test]
    fn a_batch_stops_at_forty_items_or_thirty_thousand_characters() {
        let (first, rest) = batch((0..45).map(|_| item(10)).collect());
        assert_eq!((first.len(), rest.len()), (40, 5));
        // Items count only up to the length the prompt cuts them to.
        let (first, rest) = batch((0..30).map(|_| item(5000)).collect());
        assert_eq!((first.len(), rest.len()), (20, 10));
        let (first, rest) = batch(vec![item(10), item(29_995)]);
        assert_eq!((first.len(), rest.len()), (2, 0));
        assert_eq!(batch(Vec::new()).0.len(), 0);
    }

    #[test]
    fn a_source_notifies_at_once_three_times_an_hour_at_most() {
        let mut urgent = Urgent::default();
        assert!(urgent.allow("mail", 0) && urgent.allow("mail", 10) && urgent.allow("mail", 20));
        assert!(!urgent.allow("mail", 30), "the fourth in the hour waits for the digest");
        assert!(urgent.allow("chat", 30), "each source counts alone");
        assert!(urgent.allow("mail", 3600), "an hour after the first");
    }
}
