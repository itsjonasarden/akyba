//! What a source's fetch brings, split into items and kept only when new, without a model. MCP
//! answers are content blocks, not a known shape, so the split is generic: a JSON array, or an
//! object with one array in it, is one item per element; anything else is one item per block. An
//! item is known by its id field when it has one, else by its text, so a server that answers its
//! whole window every time still yields only what's new.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use super::home::{read_json, write_json};

/// The fields that name an item, in the order they're looked for.
pub const ID_FIELDS: [&str; 6] = ["id", "message_id", "messageId", "ts", "url", "uid"];

/// The fields that give an item its title, in the order they're looked for.
const TITLE_FIELDS: [&str; 6] = ["subject", "title", "name", "summary", "text", "snippet"];

/// How many seen items a source remembers; past that the oldest are forgotten, which a window of
/// that many items never reaches.
pub const SEEN_CAP: usize = 2000;

/// One thing a source brought.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Item {
    /// What it's known by: a hash of its id, else of its text.
    pub key: String,
    /// The source it came from (its label: "Mail").
    pub source: String,
    /// A line to show it by.
    pub title: String,
    /// Everything it said, as the server gave it; untrusted.
    pub text: String,
    /// The job whose look found it, by its id; empty in what was queued before jobs said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    /// What the same look brought last time, when all it brings is one block that couldn't be split into
    /// messages: only what's new since is news.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub before: String,
}

fn hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// The elements of `value` when it's a list of items: an array, or an object with one array.
fn elements(value: &Value) -> Option<Vec<Value>> {
    match value {
        Value::Array(items) => Some(items.clone()),
        Value::Object(fields) => {
            let mut arrays = fields.values().filter_map(Value::as_array);
            let first = arrays.next()?;
            arrays.next().is_none().then(|| first.clone())
        }
        _ => None,
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn field_text(value: &Value, field: &str) -> Option<String> {
    match value.get(field)? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn item_of(value: &Value, source: &str, id_field: Option<&str>) -> Item {
    let text = text_of(value);
    let id = id_field
        .and_then(|field| field_text(value, field))
        .or_else(|| ID_FIELDS.iter().find_map(|field| field_text(value, field)));
    let title = TITLE_FIELDS
        .iter()
        .find_map(|field| field_text(value, field))
        .unwrap_or_else(|| text.lines().next().unwrap_or_default().to_owned());
    let title: String = title.chars().take(160).collect();
    Item {
        key: hash(id.as_deref().unwrap_or(&text)),
        source: source.to_owned(),
        title,
        text,
        job: String::new(),
        before: String::new(),
    }
}

/// The entries of a list written as text, as a search often answers: each from a line that starts with a
/// number ("1. DM with Sam") or a heading ("## #acme-web") to the next; what comes before the first, its
/// title, is left out. None when the text isn't such a list.
fn entries(text: &str) -> Vec<String> {
    let starts = |line: &str| {
        let line = line.trim_start();
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let numbered = (1..=3).contains(&digits) && matches!(line[digits..].chars().next(), Some('.' | ')'));
        numbered || line.starts_with("## ") || line.starts_with("### ")
    };
    let mut entries: Vec<String> = Vec::new();
    for line in text.lines() {
        match entries.last_mut() {
            _ if starts(line) => entries.push(line.trim().to_owned()),
            Some(entry) => {
                entry.push('\n');
                entry.push_str(line);
            }
            None => {}
        }
    }
    entries.iter().map(|entry| entry.trim_end().to_owned()).filter(|entry| !entry.is_empty()).collect()
}

/// The texts of a document that may hold a list written as text: itself, or its fields that are text.
fn texts_in(document: &Value) -> Vec<String> {
    match document {
        Value::String(text) => vec![text.clone()],
        Value::Object(fields) => fields.values().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// The items in a `tools/call` result, for the source labelled `source`. `items_at` (a JSON
/// pointer) and `id_field` are a source's own say, when the generic split isn't enough.
#[must_use]
pub fn split(result: &Value, source: &str, items_at: Option<&str>, id_field: Option<&str>) -> Vec<Item> {
    let blocks: Vec<&Value> =
        result.get("content").and_then(Value::as_array).map(|blocks| blocks.iter().collect()).unwrap_or_default();
    // Structured content first, then each text block that is JSON.
    let mut documents: Vec<Value> = result.get("structuredContent").cloned().into_iter().collect();
    let texts: Vec<&str> = blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text")?.as_str())
        .collect();
    documents.extend(texts.iter().filter_map(|text| serde_json::from_str::<Value>(text).ok()));
    for document in &documents {
        let listed = match items_at {
            Some(pointer) => document.pointer(pointer).and_then(elements),
            None => elements(document),
        };
        if let Some(listed) = listed {
            return listed.iter().map(|value| item_of(value, source, id_field)).collect();
        }
    }
    // A list written as text, inside JSON or not: each entry an item, a message of its own.
    let written = documents
        .iter()
        .flat_map(texts_in)
        .chain(texts.iter().filter(|text| serde_json::from_str::<Value>(text).is_err()).map(|text| (*text).to_owned()));
    let listed: Vec<String> = written.flat_map(|text| entries(&text)).collect();
    if !listed.is_empty() {
        // Known by its words without its number: a newer one on top numbers the others anew.
        let unnumbered = |entry: &str| entry.trim_start_matches(|letter: char| letter.is_ascii_digit()).to_owned();
        let item = |entry: &String| Item {
            key: hash(&unnumbered(entry)),
            ..item_of(&Value::String(entry.clone()), source, id_field)
        };
        return listed.iter().map(item).collect();
    }
    blocks
        .iter()
        .map(|block| match block.get("text") {
            Some(text) => item_of(
                &serde_json::from_str(text.as_str().unwrap_or_default()).unwrap_or_else(|_| text.clone()),
                source,
                id_field,
            ),
            None => item_of(block, source, id_field),
        })
        .collect()
}

/// What a source has seen, and when it last looked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// When the last fetch that worked was made, Unix seconds; 0 before the first.
    #[serde(default)]
    pub fetched: i64,
    /// When it was last tried, worked or not.
    #[serde(default)]
    pub tried: i64,
    /// The keys of items already seen, oldest first.
    #[serde(default)]
    pub seen: Vec<String>,
    /// What went wrong last time, in words; cleared when a fetch works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// How many times in a row it failed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub failing: u32,
    /// What the last look brought, when that was one block that couldn't be split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Until when its server is left alone for saying it's asked too often, Unix seconds; 0 when it isn't.
    #[serde(default, skip_serializing_if = "is_zero_time")]
    pub resting: i64,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks with a reference")]
fn is_zero_time(time: &i64) -> bool {
    *time == 0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks with a reference")]
fn is_zero(number: &u32) -> bool {
    *number == 0
}

/// Every source's cursor, by source id (`cursors.json`).
pub type Cursors = BTreeMap<String, Cursor>;

#[must_use]
pub fn load_cursors(path: &Path) -> Cursors {
    read_json(path).unwrap_or_default()
}

/// # Errors
/// When the file can't be written.
pub fn save_cursors(path: &Path, cursors: &Cursors) -> std::io::Result<()> {
    write_json(path, cursors)
}

impl Cursor {
    /// The items not seen before, each now seen, after a fetch that worked at `now`. The first
    /// fetch only learns what's already there: an assistant made today doesn't bring you last
    /// month's mail as news.
    pub fn fresh(&mut self, items: Vec<Item>, now: i64) -> Vec<Item> {
        let first = self.fetched == 0;
        self.fetched = now;
        self.tried = now;
        self.error = None;
        self.failing = 0;
        self.resting = 0;
        let mut fresh = Vec::new();
        for item in items {
            if self.seen.contains(&item.key) || fresh.iter().any(|known: &Item| known.key == item.key) {
                continue;
            }
            self.seen.push(item.key.clone());
            fresh.push(item);
        }
        let over = self.seen.len().saturating_sub(SEEN_CAP);
        self.seen.drain(..over);
        if first { Vec::new() } else { fresh }
    }

    /// Notes a fetch that failed at `now`. One its server refused for being asked too often leaves the
    /// server alone a while ([`super::watch::rest`]); any other is tried again at the usual pace.
    pub fn failed(&mut self, why: &str, now: i64) {
        self.tried = now;
        self.error = Some(why.to_owned());
        self.failing += 1;
        self.resting =
            if super::watch::is_rate_limited(why) { now + super::watch::rest(self.failing, why, jitter()) } else { 0 };
    }
}

/// A number from 0 to 1, by chance; 0 when there's no chance to be had.
fn jitter() -> f64 {
    let mut byte = [0_u8; 1];
    if getrandom::fill(&mut byte).is_err() {
        return 0.0;
    }
    f64::from(byte[0]) / 255.0
}

/// A source's arguments with its placeholders filled: `{since}` (Unix seconds of the last fetch
/// that worked, a day back before the first), `{since_iso}` and `{me}`. A string that is only a
/// placeholder for a number becomes that number.
#[must_use]
pub fn fill(arguments: &Value, since: i64, me: &str) -> Value {
    let iso = chrono::DateTime::from_timestamp(since, 0)
        .map(|at| at.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default();
    match arguments {
        Value::String(text) if text == "{since}" => Value::from(since),
        Value::String(text) => {
            Value::String(text.replace("{since_iso}", &iso).replace("{since}", &since.to_string()).replace("{me}", me))
        }
        Value::Array(values) => Value::Array(values.iter().map(|value| fill(value, since, me)).collect()),
        Value::Object(fields) => {
            Value::Object(fields.iter().map(|(name, value)| (name.clone(), fill(value, since, me))).collect())
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text_result(text: &str) -> Value {
        json!({"content": [{"type": "text", "text": text}]})
    }

    fn titles(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    #[test]
    fn a_list_written_as_text_is_split_into_its_messages_each_new_once() {
        let found = |first: &str| {
            let text = format!(
                "# Search results for: to:me\n\n{first}1. DM with Sam Park\n   yes 2\n\n2. DM with Ana\n   Can you look at \
                 ABC-123 today?\n\n### #acme-web\nLee: @you the deploy is green"
            );
            text_result(&json!({ "results": text }).to_string())
        };
        let items = split(&found(""), "Slack", None, None);
        assert_eq!(titles(&items), ["1. DM with Sam Park", "2. DM with Ana", "### #acme-web"]);
        assert!(items[0].text.contains("yes 2") && !items.iter().any(|item| item.text.contains("Search results")));
        let mut cursor = Cursor::default();
        assert!(cursor.fresh(items, 1).is_empty(), "the first look only learns what's there");
        // A look later, one more on top, which numbers the others anew: only it is new.
        let later = split(&found("1. DM with Lee\n   lunch?\n\n"), "Slack", None, None);
        let fresh = cursor.fresh(later, 2);
        assert_eq!(titles(&fresh), ["1. DM with Lee"]);
    }

    #[test]
    fn splits_the_three_shapes_servers_answer_in() {
        // A mail server: a JSON array in a text block.
        let mail = text_result(
            r#"[{"id": "m1", "subject": "ABC-123 is down in acme-web", "from": "sam@example.com"},
                                  {"id": "m2", "subject": "Weekly newsletter"}]"#,
        );
        assert_eq!(titles(&split(&mail, "Mail", None, None)), ["ABC-123 is down in acme-web", "Weekly newsletter"]);
        // A chat server: an object with one array, in structured content.
        let chat = json!({"content": [{"type": "text", "text": "2 messages"}],
                          "structuredContent": {"messages": [{"ts": "1797000000.0001", "text": "deploy at 4?"}, {"ts": "1797000000.0002", "text": "ok"}]}});
        assert_eq!(titles(&split(&chat, "Chat", None, None)), ["deploy at 4?", "ok"]);
        // A tracker that writes prose: one item per block.
        let tracker = json!({"content": [{"type": "text", "text": "ABC-123 moved to Review\nby sam"}, {"type": "text", "text": "ABC-124 opened"}]});
        assert_eq!(titles(&split(&tracker, "Tracker", None, None)), ["ABC-123 moved to Review", "ABC-124 opened"]);
        // A deeper shape, named by the source.
        let nested =
            text_result(r#"{"data": {"page": 1, "issues": [{"key": "ABC-7", "title": "Login fails"}]}, "next": null}"#);
        assert!(split(&nested, "Tracker", None, None).len() == 1, "the whole answer is one item");
        let named = split(&nested, "Tracker", Some("/data/issues"), Some("key"));
        assert_eq!(titles(&named), ["Login fails"]);
    }

    #[test]
    fn only_new_items_pass_after_the_first_fetch_learns_whats_there() {
        let window = |ids: &[&str]| {
            let mails: Vec<Value> = ids.iter().map(|id| json!({"id": id, "subject": format!("mail {id}")})).collect();
            split(&text_result(&Value::Array(mails).to_string()), "Mail", None, None)
        };
        let mut cursor = Cursor::default();
        assert!(cursor.fresh(window(&["m1", "m2"]), 100).is_empty(), "the first look only learns");
        assert_eq!(titles(&cursor.fresh(window(&["m1", "m2", "m3"]), 200)), ["mail m3"]);
        assert!(cursor.fresh(window(&["m2", "m3"]), 300).is_empty(), "the same window again brings nothing");
        // An item whose text changes but whose id doesn't is the same item.
        let edited = split(&text_result(r#"[{"id": "m3", "subject": "mail m3 (edited)"}]"#), "Mail", None, None);
        assert_eq!(cursor.fresh(edited, 400), []);
        // Without an id, the text is what's known.
        let plain = json!({"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "a"}]});
        assert_eq!(cursor.fresh(split(&plain, "Mail", None, None), 500).len(), 1, "twice in one answer is once");
        cursor.failed("the server didn't answer", 600);
        assert_eq!((cursor.fetched, cursor.tried), (500, 600));
    }

    #[test]
    fn the_seen_list_forgets_the_oldest_past_its_cap() {
        let mut cursor = Cursor { fetched: 1, ..Cursor::default() };
        let many: Vec<Item> = (0..SEEN_CAP + 5)
            .map(|number| Item {
                key: number.to_string(),
                source: "Mail".into(),
                title: String::new(),
                text: String::new(),
                ..Item::default()
            })
            .collect();
        assert_eq!(cursor.fresh(many, 2).len(), SEEN_CAP + 5);
        assert_eq!(cursor.seen.len(), SEEN_CAP);
        assert_eq!(cursor.seen[0], "5");
    }

    #[test]
    fn fills_placeholders_with_the_last_fetch_and_who_you_are() {
        let arguments =
            json!({"after": "{since}", "query": "to:{me} after:{since_iso}", "limit": 50, "tags": ["{me}"]});
        assert_eq!(
            fill(&arguments, 1_797_000_000, "sam@example.com"),
            json!({"after": 1_797_000_000, "query": "to:sam@example.com after:2026-12-11T14:40:00Z", "limit": 50, "tags": ["sam@example.com"]})
        );
    }
}
