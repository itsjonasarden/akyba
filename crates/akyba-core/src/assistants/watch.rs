//! Watching without a model: which sources are due a fetch, how what they bring is batched for
//! triage, and how often one source may notify at once. Triage runs only when a fetch found
//! something new, and takes every new item found in the same minute in one turn, up to a cap;
//! what's past the cap waits its turn in `pending.jsonl`.
//!
//! A look without a model costs no tokens (Akyba calls the tool itself, over the agent's own
//! connection), so a chat is looked at every minute: someone writing to you expects to be heard
//! soon. Mail comes every two minutes, anything else every five. A server that says it's asked too
//! often (a 429, "rate limited") is left alone for a while that grows with each refusal.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Source;
use super::items::{Cursors, Item};

/// The shortest a source's interval may be, in minutes, but for a chat's ([`Kind::floor`]).
pub const FLOOR_MINUTES: u32 = 2;

/// What a source is given when nobody says, read as its kind's own pace ([`Kind::every`]). Every
/// source got five minutes before paces went by kind, so a five kept from then reads the same way.
pub const EVERY: u32 = 5;

/// How often a source is looked at when nobody says where each look takes a model
/// ([`super::reach::Upstream::takes_a_model`]): seldom enough that a day of it stays small.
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

/// The longest a server that keeps refusing is left alone, in seconds.
pub const REST_MOST: i64 = 30 * 60;

/// What a source is, for how often it's looked at: told from its server's and tool's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Slack, Teams, Discord and other chats: someone waits for an answer.
    Chat,
    Mail,
    /// Trackers, calendars, documents: nobody is waiting on the minute.
    Other,
}

/// Words in a server's or tool's name that make it a chat, or mail.
const CHAT_WORDS: [&str; 12] = [
    "slack",
    "teams",
    "discord",
    "chat",
    "mattermost",
    "telegram",
    "whatsapp",
    "zulip",
    "rocketchat",
    "matrix",
    "signal",
    "imessage",
];
const MAIL_WORDS: [&str; 7] = ["mail", "gmail", "email", "outlook", "inbox", "imap", "fastmail"];

impl Kind {
    /// The kind of a source on `server` (its key: `claude_ai_Slack`) looking with `tool`; the tool's
    /// name counts too, for an agent that gathers many apps under one server (`slack.search`).
    #[must_use]
    pub fn of(server: &str, tool: &str) -> Self {
        let words: Vec<String> = format!("{server} {tool}")
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .map(str::to_ascii_lowercase)
            .collect();
        let has = |listed: &[&str]| words.iter().any(|word| listed.contains(&word.as_str()));
        if has(&CHAT_WORDS) {
            Self::Chat
        } else if has(&MAIL_WORDS) {
            Self::Mail
        } else {
            Self::Other
        }
    }

    /// How often, in minutes, when nobody says.
    #[must_use]
    pub fn every(self) -> u32 {
        match self {
            Self::Chat => 1,
            Self::Mail => 2,
            Self::Other => EVERY,
        }
    }

    /// The shortest interval, in minutes.
    #[must_use]
    pub fn floor(self) -> u32 {
        match self {
            Self::Chat => 1,
            Self::Mail | Self::Other => FLOOR_MINUTES,
        }
    }
}

/// How often `source` is looked at, in minutes: its own say, or its kind's pace when it has none,
/// never under its kind's floor. Where a look takes a model, `fetch` holds it to
/// [`FLOOR_WITH_MODEL`] besides.
#[must_use]
pub fn interval(source: &Source) -> u32 {
    let kind = Kind::of(&source.server, &source.tool);
    let every = if source.every_minutes == EVERY { kind.every() } else { source.every_minutes };
    every.max(kind.floor())
}

/// The sources due a fetch at `now`: each whose last try is at least its interval ago, and whose
/// server isn't being left alone for refusing.
#[must_use]
pub fn due<'a>(sources: &'a [Source], cursors: &Cursors, now: i64) -> Vec<&'a Source> {
    sources
        .iter()
        .filter(|source| {
            let every = i64::from(interval(source)) * 60;
            cursors.get(&source.id).is_none_or(|cursor| now - cursor.tried >= every && now >= cursor.resting)
        })
        .collect()
}

/// Whether a failed look's words say the server is asked too often.
#[must_use]
pub fn is_rate_limited(why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    let words = why.split(|letter: char| !letter.is_ascii_alphanumeric());
    why.contains("rate limit")
        || why.contains("rate-limit")
        || why.contains("rate_limit")
        || why.contains("ratelimit")
        || why.contains("too many requests")
        || words.into_iter().any(|word| word == "429")
}

/// The seconds a refusal asks to wait, where its words say ("Retry-After: 30", "retry after 30 seconds").
fn retry_after(why: &str) -> Option<i64> {
    let why = why.to_ascii_lowercase().replace(['-', '_'], " ");
    let after = &why[why.find("retry after")? + "retry after".len()..];
    let digits: String = after
        .trim_start_matches(|letter: char| !letter.is_ascii_digit())
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// How long a server is left alone after its `refusals`-th refusal in a row, in seconds: a minute,
/// doubling each time, up to [`REST_MOST`], or longer where it asks; then up to a quarter more by
/// `jitter` (0 to 1), so sources that were refused together don't all come back together.
#[must_use]
pub fn rest(refusals: u32, why: &str, jitter: f64) -> i64 {
    let doubled = 60_i64.saturating_mul(1 << refusals.saturating_sub(1).min(10)).min(REST_MOST);
    let wait = retry_after(why).map_or(doubled, |asked| asked.clamp(doubled, 24 * 3600));
    #[expect(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "seconds, far from the limits")]
    let more = (wait as f64 * 0.25 * jitter.clamp(0.0, 1.0)) as i64;
    wait + more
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

    fn on(id: &str, server: &str, tool: &str, every: u32) -> Source {
        Source { server: server.into(), tool: tool.into(), ..source(id, every) }
    }

    fn ids(due: Vec<&Source>) -> Vec<String> {
        due.into_iter().map(|source| source.id.clone()).collect()
    }

    #[test]
    fn a_source_is_due_after_its_interval_and_never_more_often_than_the_floor() {
        let sources = [source("mail", 10), on("tracker", "acme-desk", "list_tickets", 1)];
        let mut cursors = Cursors::new();
        assert_eq!(ids(due(&sources, &cursors, 1000)), ["mail", "tracker"], "never fetched: both");
        cursors.insert("mail".into(), Cursor { tried: 1000, ..Cursor::default() });
        cursors.insert("tracker".into(), Cursor { tried: 1000, ..Cursor::default() });
        assert!(due(&sources, &cursors, 1060).is_empty(), "a minute on: a tracker's floor is two");
        assert_eq!(ids(due(&sources, &cursors, 1120)), ["tracker"]);
        assert_eq!(ids(due(&sources, &cursors, 1600)), ["mail", "tracker"]);
    }

    #[test]
    fn chats_are_looked_at_every_minute_mail_every_two_and_the_rest_every_five() {
        assert_eq!(Kind::of("claude_ai_Slack", "slack_search_public"), Kind::Chat);
        assert_eq!(Kind::of("codex_apps", "slack.search_messages"), Kind::Chat, "by its tool, under one server");
        assert_eq!(Kind::of("microsoft-teams", "list_chats"), Kind::Chat);
        assert_eq!(Kind::of("discord", "read_messages"), Kind::Chat);
        assert_eq!(Kind::of("claude_ai_Gmail", "search_threads"), Kind::Mail);
        assert_eq!(Kind::of("outlook", "list_messages"), Kind::Mail);
        assert_eq!(Kind::of("acme-desk", "list_tickets"), Kind::Other);
        assert_eq!(Kind::of("acme-desk", "list_teammates"), Kind::Other, "a word inside another isn't it");
        // A source given the default goes at its kind's pace; one given its own keeps it.
        let chat = on("chat", "slack", "search_messages", EVERY);
        assert_eq!(
            [interval(&chat), interval(&source("mail", EVERY)), interval(&on("t", "acme-desk", "list", EVERY))],
            [1, 2, 5]
        );
        assert_eq!(interval(&on("chat", "slack", "search_messages", 15)), 15);
        assert_eq!(interval(&source("mail", 1)), FLOOR_MINUTES, "only a chat goes under two");
        let mut cursors = Cursors::new();
        cursors.insert("chat".into(), Cursor { tried: 1000, ..Cursor::default() });
        assert_eq!(ids(due(&[chat], &cursors, 1060)), ["chat"], "a minute on");
    }

    #[test]
    fn a_server_that_refuses_is_left_alone_longer_each_time_with_a_little_jitter() {
        assert!(is_rate_limited("HTTP 429 Too Many Requests") && is_rate_limited("Slack: ratelimited"));
        assert!(is_rate_limited("rate limit exceeded, try later"));
        assert!(!is_rate_limited("Slack isn't answering in Claude Code.") && !is_rate_limited("item 4290 not found"));
        assert_eq!([rest(1, "429", 0.0), rest(2, "429", 0.0), rest(3, "429", 0.0)], [60, 120, 240]);
        assert_eq!(rest(9, "429", 0.0), REST_MOST, "never more than half an hour");
        assert_eq!(rest(1, "429", 1.0), 75, "up to a quarter more");
        assert_eq!(rest(1, "rate limited; Retry-After: 300", 0.0), 300, "it asked for longer");
        assert_eq!(rest(3, "retry after 10 seconds", 0.0), 240, "never less than the doubling");

        let sources = [on("chat", "slack", "search_messages", EVERY)];
        let mut cursor = Cursor { fetched: 900, ..Cursor::default() };
        cursor.failed("HTTP 429 Too Many Requests", 1000);
        assert!((1060..=1075).contains(&cursor.resting), "a minute and a little: {}", cursor.resting);
        let mut cursors = Cursors::from([("chat".to_owned(), cursor.clone())]);
        assert!(due(&sources, &cursors, 1059).is_empty(), "left alone");
        assert_eq!(ids(due(&sources, &cursors, 1080)), ["chat"]);
        cursor.failed("HTTP 429 Too Many Requests", 1080);
        assert!(cursor.resting >= 1200, "two minutes the second time");
        cursor.fresh(Vec::new(), 1300);
        assert_eq!((cursor.resting, cursor.failing), (0, 0), "a look that works ends it");
        cursor.failed("offline", 1400);
        cursors.insert("chat".into(), cursor);
        assert_eq!(ids(due(&sources, &cursors, 1460)), ["chat"], "any other failure is tried at the usual pace");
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
