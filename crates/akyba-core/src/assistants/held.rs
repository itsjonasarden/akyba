//! A call an assistant holds for your yes, as a person reads it, the same on the Mac and the phone:
//! what it does and on which server, everything it would send by name, and the whole of it as it's
//! sent. What's shown is what goes: a character that can't be seen is written out, so nothing reads as
//! something else than it is, and nothing is cut.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use serde_json::{Map, Value};

/// Groups within groups past this leave a value no room: they're shown as they're sent.
const DEEPEST: usize = 3;

/// A held call, ready to be shown.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldCall {
    /// "Update issue on Tracker?"
    pub question: String,
    /// The tool's exact name.
    pub tool: String,
    pub inputs: Vec<Input>,
    /// The arguments as they're sent; empty when it sends none.
    pub exact: String,
}

/// One thing it would send.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// `None` for a call that sends one thing without a name.
    pub name: Option<String>,
    pub value: Shown,
}

/// How a value is shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Text(String),
    /// Nothing, said in a word, so an input without a value isn't mistaken for a missing one.
    Nothing(&'static str),
    /// Values in a row, a line each.
    List(Vec<Shown>),
    /// Inputs of its own.
    Group(Vec<Input>),
    /// Deeper than rows can show: as it's sent.
    Code(String),
}

impl HeldCall {
    #[must_use]
    pub fn new(server: &str, tool: &str, arguments: &Value) -> Self {
        let inputs = match arguments {
            Value::Null => Vec::new(),
            Value::Object(fields) => inputs(fields, 1),
            _ => vec![Input { name: None, value: shown(arguments, 1) }],
        };
        // A command on the Mac is Akyba's own call, not a server's.
        let question = if server == super::gateway::OWN && tool == super::commands::TOOL {
            "Run this command?".to_owned()
        } else {
            format!("{} on {}?", spoken(tool), spoken(server))
        };
        Self {
            question,
            tool: visible_strictly(tool),
            exact: if inputs.is_empty() { String::new() } else { written(arguments) },
            inputs,
        }
    }
}

fn inputs(fields: &Map<String, Value>, depth: usize) -> Vec<Input> {
    let mut alike: HashMap<String, usize> = HashMap::new();
    for name in fields.keys() {
        *alike.entry(spoken(name)).or_default() += 1;
    }
    let sorted: BTreeMap<&String, &Value> = fields.iter().collect();
    let named = sorted.into_iter().map(|(name, value)| {
        // Two that read the same (`issue_id`, `issueId`) keep the names they're sent under.
        let words = Some(spoken(name)).filter(|words| alike[words] == 1).unwrap_or_else(|| visible(name));
        Input { name: Some(words), value: shown(value, depth) }
    });
    named.collect()
}

fn shown(value: &Value, depth: usize) -> Shown {
    match value {
        Value::Null => Shown::Nothing("None"),
        Value::String(text) if text.is_empty() => Shown::Nothing("Empty"),
        Value::String(text) => Shown::Text(visible(text)),
        Value::Bool(on) => Shown::Text(if *on { "Yes" } else { "No" }.to_owned()),
        Value::Number(number) => Shown::Text(number.to_string()),
        Value::Array(items) if items.is_empty() => Shown::Nothing("Empty"),
        Value::Object(fields) if fields.is_empty() => Shown::Nothing("Empty"),
        Value::Array(_) | Value::Object(_) if depth >= DEEPEST => Shown::Code(written(value)),
        Value::Object(fields) => Shown::Group(inputs(fields, depth + 1)),
        Value::Array(items) if items.iter().any(|item| item.is_array() || item.is_object()) => {
            let numbered = items.iter().enumerate().map(|(index, item)| Input {
                name: Some(format!("Item {}", index + 1)),
                value: shown(item, depth + 1),
            });
            Shown::Group(numbered.collect())
        }
        Value::Array(items) => Shown::List(items.iter().map(|item| shown(item, depth)).collect()),
    }
}

/// JSON as it's sent, indented, its fields in order of their names, with every character that can't
/// be seen written out.
fn written(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let fields: BTreeMap<&String, &Value> = fields.iter().collect();
                Value::Object(fields.into_iter().map(|(name, value)| (name.clone(), sorted(value))).collect())
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            _ => value.clone(),
        }
    }
    visible_strictly(&serde_json::to_string_pretty(&sorted(value)).unwrap_or_default())
}

/// A tool's, a server's or an input's name as words: `update_issue` and `updateIssue` are "Update
/// issue". One already written for people keeps its own.
#[must_use]
pub fn spoken(name: &str) -> String {
    let shown = visible(name);
    if shown.contains(' ') {
        return shown;
    }
    let letters: Vec<char> = shown.chars().collect();
    let mut split = String::new();
    for (index, letter) in letters.iter().enumerate() {
        let before = index.checked_sub(1).map(|before| letters[before]);
        // "updateIssue", and the last capital of "APIKeys", which begins a word.
        let begins = letter.is_ascii_uppercase()
            && before.is_some_and(|before| {
                before.is_ascii_lowercase()
                    || before.is_ascii_digit()
                    || before.is_ascii_uppercase() && letters.get(index + 1).is_some_and(char::is_ascii_lowercase)
            });
        if begins {
            split.push(' ');
        }
        split.push(if matches!(letter, '_' | '-' | '.' | '/') { ' ' } else { *letter });
    }
    let mut words: Vec<String> = Vec::new();
    for word in split.split_whitespace() {
        let known = matches!(word.to_lowercase().as_str(), "id" | "url");
        // Letters all in capitals are a name (API).
        let capitals = word.chars().count() > 1 && word == word.to_uppercase();
        words.push(if known {
            word.to_uppercase()
        } else if capitals {
            word.to_owned()
        } else if words.is_empty() {
            let mut rest = word.chars();
            let first = rest.next().map(char::to_uppercase).into_iter().flatten();
            first.chain(rest.as_str().to_lowercase().chars()).collect()
        } else {
            word.to_lowercase()
        });
    }
    if words.is_empty() { shown } else { words.join(" ") }
}

/// Text with what can't be seen in it written as its code: a character of no width, or one that turns
/// the letters round, could make it read as something else than it is. What languages and emoji need to
/// be written stays.
#[must_use]
pub fn visible(text: &str) -> String {
    write_out(text, false)
}

/// [`visible`], with those written out too: for what's shown exactly as it's sent.
#[must_use]
pub fn visible_strictly(text: &str) -> String {
    write_out(text, true)
}

fn write_out(text: &str, strict: bool) -> String {
    let mut shown = String::with_capacity(text.len());
    for letter in text.chars() {
        if is_hidden(letter, strict) {
            for unit in letter.encode_utf16(&mut [0; 2]) {
                let _ = write!(shown, "\\u{unit:04x}");
            }
        } else {
            shown.push(letter);
        }
    }
    shown
}

fn is_hidden(letter: char, strict: bool) -> bool {
    let code = u32::from(letter);
    // Joiners and direction marks, the mark that makes a character an emoji, and spaces that aren't
    // the common one: languages need them.
    let needed = matches!(code, 0x200C..=0x200F | 0x061C | 0xFE0F)
        || matches!(code, 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000);
    // Marks of format, breaks of lines and paragraphs, and what turns letters round.
    let format = matches!(code, 0xAD | 0x0600..=0x0605 | 0x06DD | 0x070F | 0x0890 | 0x0891 | 0x08E2 | 0x180E)
        || matches!(code, 0x200B | 0x2028..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF0..=0xFFFB)
        || matches!(code, 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A);
    // Variation selectors, tags, and letters that draw nothing.
    let blank = matches!(code, 0xFE00..=0xFE0E | 0x180B..=0x180D | 0x180F | 0xE0000..=0xE0FFF)
        || matches!(code, 0x034F | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x2800 | 0x3164 | 0xFFA0);
    // Ones only their maker has a picture for, and ones that are no character.
    let nobodys = matches!(code, 0xE000..=0xF8FF | 0xF0000..=0x0010_FFFF | 0xFDD0..=0xFDEF) || code & 0xFFFE == 0xFFFE;
    needed && strict || format || blank || nobodys || letter.is_control() && !matches!(letter, '\t' | '\n')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(name: &str, value: Shown) -> Input {
        Input { name: Some(name.to_owned()), value }
    }

    fn text(words: &str) -> Shown {
        Shown::Text(words.to_owned())
    }

    fn held(arguments: &Value) -> HeldCall {
        HeldCall::new("tracker", "update_issue", arguments)
    }

    #[test]
    fn a_held_call_asks_in_words_and_rounds_no_number() {
        // One a float can't hold: rounded, you'd agree to another issue than it changes.
        let call = held(&json!({"status": "In review", "id": 9_007_199_254_740_993_u64, "tags": [], "done": true}));
        assert_eq!((call.question.as_str(), call.tool.as_str()), ("Update issue on Tracker?", "update_issue"));
        assert_eq!(
            call.inputs,
            [
                input("Done", text("Yes")),
                input("ID", text("9007199254740993")),
                input("Status", text("In review")),
                input("Tags", Shown::Nothing("Empty")),
            ]
        );
        assert!(call.exact.contains("9007199254740993"));
        for none in [json!({}), Value::Null] {
            assert_eq!((held(&none).inputs, held(&none).exact), (Vec::new(), String::new()));
        }
    }

    #[test]
    fn everything_a_call_sends_has_a_row() {
        let call = held(&json!({
            "fields": {"labels": ["a", "b"], "due": null},
            "note": "",
            "people": [{"name": "Sam"}, "x"],
            "deep": {"a": {"b": {"c": 1}}},
        }));
        let people = vec![input("Item 1", Shown::Group(vec![input("Name", text("Sam"))])), input("Item 2", text("x"))];
        let deepest = Shown::Group(vec![input("B", Shown::Code("{\n  \"c\": 1\n}".into()))]);
        assert_eq!(
            call.inputs,
            [
                input("Deep", Shown::Group(vec![input("A", deepest)])),
                input(
                    "Fields",
                    Shown::Group(vec![
                        input("Due", Shown::Nothing("None")),
                        input("Labels", Shown::List(vec![text("a"), text("b")])),
                    ])
                ),
                input("Note", Shown::Nothing("Empty")),
                input("People", Shown::Group(people)),
            ]
        );
        assert_eq!(held(&json!(["a"])).inputs, [Input { name: None, value: Shown::List(vec![text("a")]) }]);
        let alike = held(&json!({"issue_id": 1, "issueId": 2})).inputs;
        let names: Vec<Option<&str>> = alike.iter().map(|input| input.name.as_deref()).collect();
        assert_eq!(names, [Some("issueId"), Some("issue_id")], "two that read the same keep their own names");
    }

    #[test]
    fn a_long_value_is_whole() {
        let long = "word ".repeat(4_000);
        let call = held(&json!({"text": long}));
        assert_eq!(call.inputs, [input("Text", text(&long))]);
        assert!(call.exact.contains(&long));
    }

    #[test]
    fn what_cant_be_seen_is_written_out() {
        let call = held(&json!({"to": "sam\u{200b}@example.com\u{202e}"}));
        assert_eq!(call.inputs, [input("To", text(r"sam\u200b@example.com\u202e"))]);
        assert!(call.exact.contains(r"sam\u200b@example.com\u202e"));
        for kept in ["👩‍💻 ❤️ שלום\nok", "Ünïcode, 日本語 and a tab\t."] {
            assert_eq!(visible(kept), kept);
        }
        assert_eq!(visible_strictly("a\u{200d}b\u{a0}c"), r"a\u200db\u00a0c");
        assert_eq!(visible("\u{e0041}\u{feff}\r"), r"\udb40\udc41\ufeff\u000d");
        assert_eq!(HeldCall::new("tra\u{200b}cker", "x\u{202e}y", &json!({})).tool, r"x\u202ey");
    }

    #[test]
    fn names_read_as_words() {
        for (name, words) in [
            ("search_messages", "Search messages"),
            ("sendMessage", "Send message"),
            ("create-event", "Create event"),
            ("get_url", "Get URL"),
            ("claude.ai Slack", "claude.ai Slack"),
            ("listAPIKeys", "List API keys"),
            ("_", "_"),
        ] {
            assert_eq!(spoken(name), words);
        }
    }
}
