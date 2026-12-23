//! An assistant's one continuous thread, Akyba's own (`thread.jsonl`), not an agent's transcript:
//! the sessions underneath can be replaced without the thread changing. Messages only append; a
//! card's later state (sent, dropped, allowed, expired) is a later line, so every device that reads
//! the thread sees the same.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::home::{append_line, read_lines};
use super::noticing::Noticed;
use super::personality::Level;
use super::telling::Link;

/// Who said a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    /// The person.
    You,
    /// The assistant.
    Assistant,
    /// Akyba itself: a run that failed, a status skipped, an action that expired.
    Akyba,
}

/// One message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Counts up from 1 in its thread.
    pub id: u64,
    /// Unix seconds.
    pub at: i64,
    pub from: From,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    /// What a card's buttons last did; folded in from later lines when the thread is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<CardState>,
    /// The message this one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<u64>,
}

impl Message {
    /// A message another Mac sent. One with a card or a state this Akyba doesn't know keeps its
    /// words without it, rather than being lost.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok().or_else(|| {
            let mut plain = value.as_object()?.clone();
            plain.remove("card");
            plain.remove("state");
            serde_json::from_value(Value::Object(plain)).ok()
        })
    }
}

/// What changed between two looks at the newest of a thread: the messages that are new, and those
/// whose card has another state.
#[must_use]
pub fn news(before: &[Message], after: &[Message]) -> Vec<Message> {
    after.iter().filter(|message| !before.contains(message)).cloned().collect()
}

/// Something in a message a person can act on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Card {
    /// The digest: what came in, by source, and how much your rules kept out.
    Brief { sections: Vec<BriefSection>, muted: usize },
    /// One item that couldn't wait.
    Urgent { source: String, title: String, why: String },
    /// What a job's look found, told in the assistant's words (the message's text): the service it
    /// came from and the conversation, a link to each, whether something waits for the person, and
    /// the small things in a line.
    Telling {
        source: String,
        #[serde(default)]
        from: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        links: Vec<Link>,
        #[serde(default)]
        needs_you: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        also: String,
    },
    /// A reply it wrote for you; Send makes the held call, after any edit.
    Draft { action: u64, to: String, text: String },
    /// A tool call held for your yes.
    Approval { action: u64, server: String, tool: String, arguments: Value, read_only: bool },
    /// A rule or a fact it learned from your words; Undo turns it off.
    Learned { rule: String, text: String, memory: bool },
    /// A reminder that was set, in Akyba's words; Undo cancels it.
    Reminder { reminder: String, text: String },
    /// A job that was set, changed or stopped, in Akyba's words; Undo puts it back as it was.
    Job { change: u64, text: String },
    /// Its personality was set to another level, as the person asked; Undo sets it back.
    Personality { before: Level, after: Level, text: String },
    /// A command it may now run without asking, or never, as the person asked; Undo takes it out again.
    Commands { line: String, never: bool, text: String },
    /// What it noticed and asks once a week to remember; the person answers each line, or none.
    Noticed { noticed: Vec<Noticed> },
    /// A job needs a server that's off: only the person switches it on, here or in Connections.
    Connect { server: String, name: String },
}

/// One source's part of a digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefSection {
    pub source: String,
    pub items: Vec<String>,
}

/// Where a card's buttons left it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    Sent,
    Dropped,
    Allowed,
    Denied,
    Expired,
    Undone,
    /// Put off: it shows again with the next digest.
    Later,
    /// The call was made and failed.
    Failed,
}

/// A line of `thread.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Message(Message),
    State {
        card: u64,
        state: CardState,
        at: i64,
        /// The card as it was sent, when the person changed it first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent: Option<Card>,
    },
}

/// The thread in `path`.
pub struct Thread {
    path: PathBuf,
}

impl Thread {
    #[must_use]
    pub fn at(path: &Path) -> Self {
        Self { path: path.to_owned() }
    }

    /// Every message, oldest first, with each card's latest state.
    #[must_use]
    pub fn messages(&self) -> Vec<Message> {
        let mut messages: Vec<Message> = Vec::new();
        for line in read_lines::<Line>(&self.path) {
            match line {
                Line::Message(message) => messages.push(message),
                Line::State { card, state, sent, .. } => {
                    if let Some(message) = messages.iter_mut().rev().find(|message| message.id == card) {
                        message.state = Some(state);
                        if sent.is_some() {
                            message.card = sent;
                        }
                    }
                }
            }
        }
        messages
    }

    /// How long each draft was that the person changed before it went, in letters: before, and after.
    #[must_use]
    pub fn edits(&self) -> Vec<(usize, usize)> {
        let mut drafts = std::collections::HashMap::new();
        let mut edits = Vec::new();
        for line in read_lines::<Line>(&self.path) {
            match line {
                Line::Message(Message { id, card: Some(Card::Draft { text, .. }), .. }) => {
                    drafts.insert(id, text.chars().count());
                }
                Line::State { card, sent: Some(Card::Draft { text, .. }), .. } => {
                    edits.extend(drafts.get(&card).map(|before| (*before, text.chars().count())));
                }
                _ => {}
            }
        }
        edits
    }

    /// Appends a message and answers it with its id.
    ///
    /// # Errors
    /// When the thread can't be written.
    pub fn say(
        &self,
        from: From,
        text: &str,
        card: Option<Card>,
        reply_to: Option<u64>,
        at: i64,
    ) -> std::io::Result<Message> {
        let id = self.messages().last().map_or(1, |last| last.id + 1);
        let message = Message { id, at, from, text: text.to_owned(), card, state: None, reply_to };
        append_line(&self.path, &Line::Message(message.clone()))?;
        Ok(message)
    }

    /// Notes a card's new state.
    ///
    /// # Errors
    /// When the thread can't be written.
    pub fn mark(&self, card: u64, state: CardState, at: i64) -> std::io::Result<()> {
        self.mark_sent(card, state, None, at)
    }

    /// Notes a card's new state, and the card as it was `sent` when the person changed it first, so
    /// every device shows the words that went.
    ///
    /// # Errors
    /// When the thread can't be written.
    pub fn mark_sent(&self, card: u64, state: CardState, sent: Option<Card>, at: i64) -> std::io::Result<()> {
        append_line(&self.path, &Line::State { card, state, at, sent })
    }

    /// A page of the thread, newest last: up to `most` messages before `before` (or the newest),
    /// and whether there are older ones.
    #[must_use]
    pub fn page(&self, before: Option<u64>, most: usize) -> (Vec<Message>, bool) {
        let mut messages = self.messages();
        if let Some(before) = before {
            messages.retain(|message| message.id < before);
        }
        let more = messages.len() > most;
        let start = messages.len().saturating_sub(most);
        (messages.split_off(start), more)
    }

    /// The message with a card for held action `action`.
    #[must_use]
    pub fn card_for_action(&self, action: u64) -> Option<Message> {
        self.messages().into_iter().rev().find(|message| {
            matches!(&message.card, Some(Card::Draft { action: id, .. } | Card::Approval { action: id, .. }) if *id == action)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_follows_a_thread_hears_what_is_new_and_what_changed() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let thread = Thread::at(&dir.path().join("thread.jsonl"));
        thread.say(From::You, "hello", None, None, 1).expect("said");
        let card = Card::Draft { action: 1, to: "Sam".into(), text: "On it.".into() };
        thread.say(From::Assistant, "A draft", Some(card), None, 2).expect("said");
        let before = thread.messages();
        thread.mark(2, CardState::Sent, 3).expect("marked");
        thread.say(From::Akyba, "Done: Sent.", None, None, 3).expect("said");
        let news = news(&before, &thread.messages());
        assert_eq!(
            news.iter().map(|message| (message.id, message.state)).collect::<Vec<_>>(),
            [(2, Some(CardState::Sent)), (3, None)]
        );
        // Sent with other words: whoever follows hears the card again, as it went.
        let edited = Card::Draft { action: 1, to: "Sam".into(), text: "On it today.".into() };
        thread.mark_sent(2, CardState::Sent, Some(edited.clone()), 4).expect("marked");
        assert_eq!(super::news(&before, &thread.messages())[0].card, Some(edited));
        // A newer Mac's card this one doesn't know.
        let newer =
            serde_json::json!({"id": 4, "at": 5, "from": "assistant", "text": "Look", "card": {"kind": "chart"}});
        assert_eq!(Message::from_json(&newer).map(|message| (message.text, message.card)), Some(("Look".into(), None)));
    }

    #[test]
    fn pages_from_the_newest_back_with_card_states_folded_in() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("thread.jsonl");
        let thread = Thread::at(&path);
        for number in 1..=5 {
            thread.say(From::You, &format!("message {number}"), None, None, number).expect("said");
        }
        let card = Card::Approval {
            action: 1,
            server: "mail".into(),
            tool: "send_reply".into(),
            arguments: serde_json::json!({"to": "sam@example.com"}),
            read_only: false,
        };
        let held = thread.say(From::Assistant, "May I send this?", Some(card), Some(5), 6).expect("said");
        assert_eq!(held.id, 6);
        thread.mark(6, CardState::Allowed, 7).expect("marked");
        // A line cut short by a crash doesn't lose the thread.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| std::io::Write::write_all(&mut file, b"{\"id\": 7, \"at\""))
            .expect("a torn line");

        let (newest, more) = thread.page(None, 2);
        assert_eq!(newest.iter().map(|message| message.id).collect::<Vec<_>>(), [5, 6]);
        assert!(more);
        assert_eq!(newest[1].state, Some(CardState::Allowed));
        let (older, more) = thread.page(Some(5), 10);
        assert_eq!(older.len(), 4);
        assert!(!more);
        assert_eq!(thread.card_for_action(1).map(|message| message.id), Some(6));
        assert_eq!(thread.say(From::Akyba, "after the tear", None, None, 8).expect("said").id, 7);
    }
}
