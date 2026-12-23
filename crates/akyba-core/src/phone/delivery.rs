//! Whether a message from a phone reached the pane's agent. The Mac types it into the agent's
//! terminal and presses Return, which says nothing of where it went: an agent showing a question
//! takes the keys as an answer, Claude Code showing one of its subagents gives it to that subagent,
//! and a connection that dropped on the way delivers nothing at all. So the phone isn't told it went
//! until the agent's own conversation says so: a "you" turn with the words in it, or, for an agent
//! that's busy, the words in its queue ([`Watch`]).
//!
//! Every agent writes what you said to its conversation file as it takes it. Claude Code also writes
//! a message it queues while it works (a `queue-operation` line), so a queued message is told at
//! once; Codex and Antigravity keep theirs to themselves until they take it, so while they work the
//! phone is told the message waits, and that it went once it shows in the conversation.

use std::io::{Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::agents::Agent;

/// How much of a message is looked for: enough to tell two apart, short of anything an agent
/// rewrites in a long paste.
const KEY_CHARS: usize = 120;

/// How long an idle agent may take to write what it was given before the message counts as lost:
/// each writes it within a second of Return.
pub const LOST_AFTER: Duration = Duration::from_secs(6);

/// How long a working agent that shows no queue has before the phone hears the message waits.
pub const WAITING_AFTER: Duration = Duration::from_secs(2);

/// How long a message is watched for at most: a long turn's queued message is left at waiting.
pub const GIVE_UP_AFTER: Duration = Duration::from_mins(30);

/// What a phone is told about a message, by its protocol name ([`State::name`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The agent took it: it's in the conversation.
    Delivered,
    /// The agent is busy and has it in its queue, for when its turn allows.
    Queued,
    /// The agent is busy, and takes typed messages when it can; it isn't in the conversation yet.
    Waiting,
    /// Nothing took it: it was typed, but the agent never wrote it down.
    Lost,
    /// It went to one of the agent's subagents, which the pane on the Mac shows, not to the agent.
    Elsewhere,
    /// The agent shows a question, which typing would answer, so it wasn't typed.
    Asking,
    /// Typed, where nothing can say more: a plain shell, or an agent whose conversation can't be found.
    Typed,
}

impl State {
    /// The word the protocol uses.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Delivered => "delivered",
            Self::Queued => "queued",
            Self::Waiting => "waiting",
            Self::Lost => "lost",
            Self::Elsewhere => "elsewhere",
            Self::Asking => "asking",
            Self::Typed => "typed",
        }
    }

    /// The state a protocol word names; none for one this Akyba doesn't know.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [Self::Delivered, Self::Queued, Self::Waiting, Self::Lost, Self::Elsewhere, Self::Asking, Self::Typed]
            .into_iter()
            .find(|state| state.name() == name)
    }

    /// Whether nothing more will be said after it.
    #[must_use]
    pub fn is_final(self) -> bool {
        !matches!(self, Self::Queued | Self::Waiting)
    }
}

/// What's shown of a message above the message box it was written in, on the phone and in
/// conversation mode alike: on its way, what the Mac said came of it, or (from a linked Mac) no word
/// in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    Sending,
    Is(State),
    Unreached,
}

/// The colour a [`Showing`]'s mark has, by the job colour does: blue while the agent works on it,
/// orange when it needs you first, red when it didn't go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Blue,
    Orange,
    Red,
}

impl Showing {
    /// Its mark.
    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::Sending | Self::Is(State::Typed) => "send",
            Self::Is(State::Queued | State::Waiting) => "inbox",
            Self::Is(State::Delivered) => "check",
            Self::Is(State::Lost | State::Elsewhere | State::Asking) | Self::Unreached => "circle-alert",
        }
    }

    #[must_use]
    pub fn tone(self) -> Tone {
        match self {
            Self::Sending | Self::Is(State::Delivered | State::Typed) => Tone::Quiet,
            Self::Is(State::Queued | State::Waiting) => Tone::Blue,
            Self::Is(State::Asking) => Tone::Orange,
            Self::Is(State::Lost | State::Elsewhere) | Self::Unreached => Tone::Red,
        }
    }

    /// A word while it goes well, words when it didn't; `mac` names the Mac that didn't answer.
    #[must_use]
    pub fn words(self, mac: &str) -> String {
        match self {
            Self::Sending => "Sending".to_owned(),
            Self::Is(State::Queued | State::Waiting) => "Queued".to_owned(),
            Self::Is(State::Delivered) => "Delivered".to_owned(),
            Self::Is(State::Typed) => "Sent".to_owned(),
            Self::Is(State::Lost) => "It didn't reach the agent. Your message is back in the box.".to_owned(),
            Self::Is(State::Elsewhere) => {
                "A subagent the Mac shows got it, not the agent. Your message is back in the box.".to_owned()
            }
            Self::Is(State::Asking) => "It's asking you something. Answer it, then send again.".to_owned(),
            Self::Unreached => format!("{mac} didn't answer. Your message is back in the box."),
        }
    }

    /// Whether the agent has it (or, typed into a shell, all there is).
    #[must_use]
    pub fn went(self) -> bool {
        matches!(self, Self::Is(State::Delivered | State::Typed))
    }

    /// How long it stays once it's the last word: a good end briefly, one that didn't go long
    /// enough to read. None while it's on its way.
    #[must_use]
    pub fn lasts(self) -> Option<Duration> {
        match self {
            Self::Sending | Self::Is(State::Queued | State::Waiting) => None,
            _ if self.went() => Some(Duration::from_secs(2)),
            _ => Some(Duration::from_secs(8)),
        }
    }
}

/// What the conversation's new lines say about the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    /// In the agent's queue (Claude Code's `queue-operation`).
    Queued,
    /// A "you" turn of the agent's own.
    Taken,
    /// Said to one of its subagents instead.
    Elsewhere,
}

/// What's looked for: the start of the words, their spacing evened out, as every agent keeps the
/// words but not always their line breaks.
#[must_use]
pub fn key(text: &str) -> String {
    even(text).chars().take(KEY_CHARS).collect()
}

fn even(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the lines an agent appended to its conversation since the message was typed say of it.
/// `key` is [`key`]'s; an empty one (a message of files alone) is found in any "you" turn.
#[must_use]
pub fn heard(agent: Agent, lines: &[String], key: &str) -> Heard {
    let has = |text: &str| even(text).contains(key);
    let turns = match agent {
        Agent::Claude => super::conversation::claude(lines.iter().cloned()),
        Agent::Codex => super::conversation::codex(lines.iter().cloned()),
        Agent::Antigravity => super::conversation::antigravity(lines.iter().cloned()).0,
    };
    if turns.iter().any(|turn| turn.who == "you" && has(&turn.text)) {
        return Heard::Taken;
    }
    if agent == Agent::Claude && lines.iter().any(|line| queued(line).is_some_and(|text| has(&text))) {
        return Heard::Queued;
    }
    Heard::Nothing
}

/// The words of a message Claude Code put in its queue: a `queue-operation` line's `enqueue`.
fn queued(line: &str) -> Option<String> {
    if !line.contains("\"queue-operation\"") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry.get("operation").and_then(Value::as_str) != Some("enqueue") {
        return None;
    }
    entry.get("content").and_then(Value::as_str).map(str::to_owned)
}

/// Whether lines a Claude Code subagent appended hold the message as said to it: a prompt typed
/// while the pane shows that subagent, or one it was handed from the queue.
#[must_use]
pub fn said_to_subagent(lines: &[String], key: &str) -> bool {
    lines.iter().any(|line| {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { return false };
        let said = match entry.get("type").and_then(Value::as_str) {
            Some("user") => match entry.pointer("/message/content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            },
            Some("attachment") => {
                entry.pointer("/attachment/prompt").and_then(Value::as_str).unwrap_or_default().to_owned()
            }
            _ => String::new(),
        };
        !said.is_empty() && even(&said).contains(key)
    })
}

/// A message being watched, from Return on: told at each look what the agent's conversation shows
/// and whether the agent works, it says what the phone should hear, each thing once.
#[derive(Debug, Clone)]
pub struct Watch {
    agent: Agent,
    told: Option<State>,
    /// When the agent was last seen to stop working, as time since the message was typed.
    quiet_since: Option<Duration>,
}

impl Watch {
    #[must_use]
    pub fn new(agent: Agent) -> Self {
        Self { agent, told: None, quiet_since: None }
    }

    /// One look, `since` the message was typed: what the conversation's new lines say (none when
    /// there's no conversation to read yet), and whether the agent works now. What the phone should
    /// be told now, if anything new.
    pub fn look(&mut self, heard: Option<Heard>, working: bool, since: Duration) -> Option<State> {
        let state = self.judge(heard, working, since)?;
        if self.told == Some(state) {
            return None;
        }
        self.told = Some(state);
        Some(state)
    }

    /// Whether the phone has heard the last of it.
    #[must_use]
    pub fn done(&self, since: Duration) -> bool {
        self.told.is_some_and(State::is_final) || since >= GIVE_UP_AFTER
    }

    fn judge(&mut self, heard: Option<Heard>, working: bool, since: Duration) -> Option<State> {
        match heard {
            Some(Heard::Taken) => return Some(State::Delivered),
            Some(Heard::Elsewhere) => return Some(State::Elsewhere),
            Some(Heard::Queued) => return Some(State::Queued),
            Some(Heard::Nothing) | None => {}
        }
        if working {
            self.quiet_since = None;
        } else if self.quiet_since.is_none() {
            self.quiet_since = Some(since);
        }
        if heard.is_none() {
            // No conversation to read: that it was typed is all that can be said, once the agent
            // had its moment to start one.
            return (since >= LOST_AFTER).then_some(State::Typed);
        }
        match self.quiet_since {
            // Claude Code writes a message it queues at once, so a working Claude that didn't
            // gave it to something else.
            None if self.agent == Agent::Claude => (since >= LOST_AFTER).then_some(State::Lost),
            None => (since >= WAITING_AFTER).then_some(State::Waiting),
            // Idle, it had its moment: it's in the conversation by now, or nowhere.
            Some(quiet) => (since.saturating_sub(quiet) >= LOST_AFTER).then_some(State::Lost),
        }
    }
}

/// A conversation file read from where it ended when the message was typed: the whole lines
/// appended since, at each look.
#[derive(Debug, Clone)]
pub struct Tail {
    offset: u64,
}

impl Tail {
    /// From the file's end now; from its start when there's no file yet, as the message may be
    /// what makes the agent write one. Blocks.
    #[must_use]
    pub fn at_end(path: &Path) -> Self {
        Self { offset: std::fs::metadata(path).map_or(0, |meta| meta.len()) }
    }

    /// The whole lines appended since the last look; a line still being written waits for the
    /// next. A file that got shorter was replaced, and is read from its start. Blocks.
    pub fn more(&mut self, path: &Path) -> Vec<String> {
        let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
        let length = file.metadata().map_or(0, |meta| meta.len());
        if length < self.offset {
            self.offset = 0;
        }
        let mut added = Vec::new();
        if file.seek(std::io::SeekFrom::Start(self.offset)).is_err() || file.read_to_end(&mut added).is_err() {
            return Vec::new();
        }
        let whole = added.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1);
        self.offset += whole as u64;
        added[..whole]
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect()
    }
}

/// A pane's conversation, read for a message from where it ended when the message was typed: the
/// agent's own lines, and for Claude Code its subagents'. It remembers a message it saw queued until
/// the agent takes it.
#[derive(Debug, Clone)]
pub struct Conversation {
    path: PathBuf,
    agent: Agent,
    tail: Tail,
    subagents: Subagents,
    queued: bool,
}

impl Conversation {
    /// From where the conversation in `path` ends now, before the message is typed. Blocks.
    #[must_use]
    pub fn before(path: PathBuf, agent: Agent) -> Self {
        let tail = Tail::at_end(&path);
        let mut subagents = Subagents::default();
        if agent == Agent::Claude {
            subagents.more(&path);
        }
        Self { path, agent, tail, subagents, queued: false }
    }

    /// For a conversation found only after the message was typed (at `typed`): whole when its file
    /// was made since, as the message may be what started it; else from its end, as what it holds
    /// may be an older message with the same words. Blocks.
    #[must_use]
    pub fn after(path: PathBuf, agent: Agent, typed: std::time::SystemTime) -> Self {
        let made = std::fs::metadata(&path).and_then(|meta| meta.created()).ok();
        let new = made.is_none_or(|made| made + Duration::from_secs(1) >= typed);
        let mut conversation = Self::before(path, agent);
        if new {
            conversation.tail = Tail { offset: 0 };
        }
        conversation
    }

    /// What it says of the message whose [`key`] is `key`, as of now. Blocks.
    pub fn look(&mut self, key: &str) -> Heard {
        let lines = self.tail.more(&self.path);
        match heard(self.agent, &lines, key) {
            Heard::Taken => return Heard::Taken,
            Heard::Queued => self.queued = true,
            Heard::Nothing | Heard::Elsewhere => {}
        }
        if self.agent == Agent::Claude && said_to_subagent(&self.subagents.more(&self.path), key) {
            return Heard::Elsewhere;
        }
        if self.queued { Heard::Queued } else { Heard::Nothing }
    }
}

/// A Claude Code session's subagents' transcripts (`<session>/subagents/agent-<id>.jsonl`), each
/// read from where it ended when the message was typed, and one that starts after from its start.
#[derive(Debug, Clone, Default)]
pub struct Subagents {
    tails: std::collections::HashMap<PathBuf, Tail>,
    started: bool,
}

impl Subagents {
    /// The lines every subagent of the session in `transcript` appended since the last look. The
    /// first look only notes where each ends. Blocks.
    pub fn more(&mut self, transcript: &Path) -> Vec<String> {
        let folder = transcript.with_extension("").join("subagents");
        let files: Vec<PathBuf> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "jsonl"))
            .collect();
        let first = !self.started;
        self.started = true;
        let mut lines = Vec::new();
        for file in files {
            let tail = self
                .tails
                .entry(file.clone())
                .or_insert_with(|| if first { Tail::at_end(&file) } else { Tail { offset: 0 } });
            lines.extend(tail.more(&file));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    /// Looks every half second for `seconds`, with what `at` says the agent shows then; what the
    /// phone was told, in order.
    fn told(agent: Agent, seconds: u64, at: impl Fn(Duration) -> (Option<Heard>, bool)) -> Vec<State> {
        let mut watch = Watch::new(agent);
        let mut said = Vec::new();
        for half in 0..=seconds * 2 {
            let since = Duration::from_millis(half * 500);
            let (heard, working) = at(since);
            said.extend(watch.look(heard, working, since));
            if watch.done(since) {
                break;
            }
        }
        said
    }

    #[test]
    fn a_key_is_the_start_of_the_words_with_even_spacing() {
        assert_eq!(key("  Yes\n letsgo!  "), "Yes letsgo!");
        assert_eq!(key(&"word ".repeat(100)).chars().count(), KEY_CHARS);
    }

    #[test]
    fn an_idle_claude_takes_it_as_a_you_turn() {
        let added = lines(
            r#"{"type":"user","uuid":"u9","timestamp":"2026-12-23T00:36:44Z","message":{"role":"user","content":"Yes letsgo!"}}"#,
        );
        assert_eq!(heard(Agent::Claude, &added, &key("Yes letsgo!")), Heard::Taken);
        assert_eq!(heard(Agent::Claude, &added, &key("Something else")), Heard::Nothing);
    }

    #[test]
    fn a_working_claude_queues_it_and_takes_it_later() {
        let queued = lines(
            r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-12-17T10:18:01Z","content":"Also run\nthe tests"}"#,
        );
        assert_eq!(heard(Agent::Claude, &queued, &key("Also run\rthe tests")), Heard::Queued);
        // Handed to the turn as it works: an attachment the conversation reads as a you turn.
        let handed = lines(
            r#"{"type":"attachment","uuid":"a1","timestamp":"2026-12-17T10:18:09Z","attachment":{"type":"queued_command","prompt":"Also run\nthe tests","commandMode":"prompt","origin":{"kind":"human"}}}"#,
        );
        assert_eq!(heard(Agent::Claude, &handed, &key("Also run\rthe tests")), Heard::Taken);
        let said = told(Agent::Claude, 20, |since| {
            let heard = match since {
                since if since < SECOND => Heard::Nothing,
                since if since < 3 * SECOND => Heard::Queued,
                _ => Heard::Taken,
            };
            (Some(heard), true)
        });
        assert_eq!(said, [State::Queued, State::Delivered]);
    }

    #[test]
    fn a_message_a_subagent_got_is_said_to_have_gone_there() {
        // What Claude Code wrote when a message was typed while the pane showed a subagent: its
        // transcript has it, the session's own has nothing of it.
        let subagent = lines(
            r#"{"isSidechain":true,"agentId":"ab20","type":"user","message":{"role":"user","content":"The user sent a new message while you were working:\nYes letsgo!\n\nAddress this."},"uuid":"s1"}"#,
        );
        assert!(said_to_subagent(&subagent, &key("Yes letsgo!")));
        assert!(!said_to_subagent(&subagent, &key("Something else")));
        let handed = lines(
            r#"{"isSidechain":true,"type":"attachment","attachment":{"type":"queued_command","prompt":"Yes letsgo!"}}"#,
        );
        assert!(said_to_subagent(&handed, &key("Yes letsgo!")));
        let said = told(Agent::Claude, 20, |since| {
            (Some(if since >= SECOND { Heard::Elsewhere } else { Heard::Nothing }), false)
        });
        assert_eq!(said, [State::Elsewhere]);
    }

    #[test]
    fn an_idle_agent_that_never_writes_it_lost_it() {
        for agent in [Agent::Claude, Agent::Codex, Agent::Antigravity] {
            assert_eq!(told(agent, 30, |_| (Some(Heard::Nothing), false)), [State::Lost], "{agent:?}");
        }
    }

    #[test]
    fn a_working_claude_that_queues_nothing_lost_it() {
        assert_eq!(told(Agent::Claude, 30, |_| (Some(Heard::Nothing), true)), [State::Lost]);
    }

    #[test]
    fn codex_and_antigravity_keep_it_waiting_while_they_work_and_take_it_after() {
        let turn_ends = Duration::from_secs(60);
        for agent in [Agent::Codex, Agent::Antigravity] {
            let said = told(agent, 120, |since| {
                (Some(if since > turn_ends { Heard::Taken } else { Heard::Nothing }), since < turn_ends)
            });
            assert_eq!(said, [State::Waiting, State::Delivered], "{agent:?}");
            // A turn that ends without taking it: lost, once it had its moment.
            let said = told(agent, 120, |since| (Some(Heard::Nothing), since < turn_ends));
            assert_eq!(said, [State::Waiting, State::Lost], "{agent:?}");
        }
    }

    #[test]
    fn codex_and_antigravity_write_what_they_take() {
        let codex = lines(
            r#"{"timestamp":"2026-12-12T10:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix the login redirect"}]}}"#,
        );
        assert_eq!(heard(Agent::Codex, &codex, &key("Fix the login redirect")), Heard::Taken);
        let antigravity = lines(
            r#"{"type":"USER_INPUT","step_index":3,"created_at":"2026-12-12T10:00:02Z","content":"<USER_REQUEST>\nFix the login redirect\n</USER_REQUEST>"}"#,
        );
        assert_eq!(heard(Agent::Antigravity, &antigravity, &key("Fix the login redirect")), Heard::Taken);
    }

    #[test]
    fn without_a_conversation_it_was_only_typed() {
        assert_eq!(told(Agent::Claude, 30, |_| (None, false)), [State::Typed]);
    }

    #[test]
    fn a_long_turn_leaves_it_waiting() {
        let mut watch = Watch::new(Agent::Codex);
        assert_eq!(watch.look(Some(Heard::Nothing), true, WAITING_AFTER), Some(State::Waiting));
        assert!(!watch.done(GIVE_UP_AFTER.saturating_sub(SECOND)));
        assert!(watch.done(GIVE_UP_AFTER));
    }

    #[test]
    fn a_conversation_remembers_a_queued_message_and_finds_one_said_to_a_subagent() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("abc.jsonl");
        let subagent = dir.path().join("abc").join("subagents").join("agent-ab20.jsonl");
        std::fs::create_dir_all(subagent.parent().expect("a folder")).expect("makes it");
        std::fs::write(
            &path,
            "{\"type\":\"user\",\"uuid\":\"u0\",\"message\":{\"role\":\"user\",\"content\":\"Yes letsgo!\"}}\n",
        )
        .expect("writes");
        std::fs::write(&subagent, "").expect("writes");
        let mut conversation = Conversation::before(path.clone(), Agent::Claude);
        let key = key("Yes letsgo!");
        assert_eq!(conversation.look(&key), Heard::Nothing, "the same words said before don't count");
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).expect("opens");
        std::io::Write::write_all(
            &mut file,
            b"{\"type\":\"queue-operation\",\"operation\":\"enqueue\",\"content\":\"Yes letsgo!\"}\n",
        )
        .expect("writes");
        assert_eq!(conversation.look(&key), Heard::Queued);
        assert_eq!(conversation.look(&key), Heard::Queued, "still in the queue");
        std::fs::write(
            &subagent,
            "{\"isSidechain\":true,\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Yes letsgo!\"}}\n",
        )
        .expect("writes");
        assert_eq!(conversation.look(&key), Heard::Elsewhere);
    }

    #[test]
    fn a_conversation_found_late_is_read_whole_only_when_it_is_new() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("new.jsonl");
        let typed = std::time::SystemTime::now();
        std::fs::write(
            &path,
            "{\"type\":\"user\",\"uuid\":\"u1\",\"message\":{\"role\":\"user\",\"content\":\"Start here\"}}\n",
        )
        .expect("writes");
        assert_eq!(Conversation::after(path.clone(), Agent::Claude, typed).look(&key("Start here")), Heard::Taken);
        let long_after = typed + Duration::from_secs(60);
        assert_eq!(Conversation::after(path, Agent::Claude, long_after).look(&key("Start here")), Heard::Nothing);
    }

    #[test]
    fn each_showing_has_its_mark_colour_and_words() {
        assert_eq!((Showing::Is(State::Queued).icon(), Showing::Is(State::Queued).tone()), ("inbox", Tone::Blue));
        assert_eq!(Showing::Is(State::Waiting).words("Studio"), Showing::Is(State::Queued).words("Studio"));
        assert_eq!(
            (Showing::Is(State::Delivered).icon(), Showing::Is(State::Delivered).tone()),
            ("check", Tone::Quiet)
        );
        assert_eq!(Showing::Is(State::Asking).tone(), Tone::Orange);
        for showing in [Showing::Is(State::Lost), Showing::Is(State::Elsewhere), Showing::Unreached] {
            assert_eq!(showing.tone(), Tone::Red);
            assert!(showing.words("Studio").contains("back in the box"), "{showing:?}");
        }
        assert!(Showing::Unreached.words("Studio").starts_with("Studio"));
        assert_eq!(State::named("elsewhere"), Some(State::Elsewhere));
        assert_eq!(State::named("teleported"), None);
        assert_eq!(Showing::Sending.lasts(), None);
        assert_eq!(Showing::Is(State::Queued).lasts(), None, "a queued message stays until it's taken");
        assert_eq!(Showing::Is(State::Delivered).lasts(), Some(Duration::from_secs(2)));
        assert_eq!(Showing::Is(State::Lost).lasts(), Some(Duration::from_secs(8)));
    }

    #[test]
    fn a_tail_reads_only_whole_lines_appended_since() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("session.jsonl");
        let mut tail = Tail::at_end(&path);
        std::fs::write(&path, "one\ntwo\nthr").expect("writes");
        assert_eq!(tail.more(&path), ["one", "two"]);
        std::fs::write(&path, "one\ntwo\nthree\n").expect("writes");
        assert_eq!(tail.more(&path), ["three"]);
        let mut late = Tail::at_end(&path);
        assert_eq!(late.more(&path), Vec::<String>::new());
        std::fs::write(&path, "new\n").expect("writes");
        assert_eq!(late.more(&path), ["new"], "a shorter file was replaced");
    }

    #[test]
    fn subagents_are_read_from_where_they_ended_and_new_ones_whole() {
        let dir = tempfile::tempdir().expect("a folder");
        let transcript = dir.path().join("abc.jsonl");
        let folder = dir.path().join("abc").join("subagents");
        std::fs::create_dir_all(&folder).expect("makes it");
        std::fs::write(folder.join("agent-a1.jsonl"), "old\n").expect("writes");
        let mut subagents = Subagents::default();
        assert_eq!(subagents.more(&transcript), Vec::<String>::new());
        std::fs::write(folder.join("agent-a1.jsonl"), "old\nnew\n").expect("writes");
        std::fs::write(folder.join("agent-a2.jsonl"), "first\n").expect("writes");
        let mut read = subagents.more(&transcript);
        read.sort();
        assert_eq!(read, ["first", "new"]);
    }
}
