//! Assistants as the app uses them: one [`Service`] holds every assistant on this Mac, runs what
//! is due on each minute's tick (fetch, triage, the digest, the status, tasks), answers the
//! person's messages and card buttons, and decides each call the runs it started ask to make.
//! Every method blocks on files, agents or servers: the app calls them off the main thread, and
//! drains [`Service::take_events`] for what to notify.
//!
//! Locks: a turn holds its assistant's session lock for as long as it runs, so two turns never
//! resume one session at once; changes to files hold a short file lock, which the gateway's calls
//! take too while a turn waits on them.

mod checks;
mod commands;
mod jobs;
mod live;
mod noticing;
mod reminding;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::bundle::Bundle;
use super::catalogue::{Auth, Server, Transport};
use super::engine::{self, Gateway, Request, RunKind, RunResult};
use super::frame::{self, Parts, Verdict};
use super::gateway::{self, Own, Route, RunContext};
use super::held;
use super::home::{self, Home, append_line, read_json, read_lines, write_json};
use super::items::{self, Item};
use super::job_runs::Came;
use super::jobs::Kept;
use super::learning::{self, Change, Fact, Rule, Said};
use super::length::Length;
use super::log::{self, Record};
use super::mcp;
use super::personality::{self, Personality};
use super::policy::{self, ActionKind, ActionState, Known, Leaves, Policy, ToolPolicy, ToolRow};
use super::reach::{self, Look, Told, Upstream, Who};
use super::reminders::Reminders;
use super::runner::LoginPath;
use super::schedule::{self, Clock, Due};
use super::servers::{self, Found, Origin, State};
use super::talk::{self, Answer, Ask};
use super::thread::{BriefSection, Card, CardState, From, Message, Thread};
use super::wire::Stop;
use super::{Assistant, is_id, persona, watch};
use crate::agents::{Agent, accounts};

/// Where things are, for every assistant.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The assistants' folder (`home::root`).
    pub root: PathBuf,
    /// Akyba's accounts folder, where an account's agent home is.
    pub accounts: PathBuf,
    /// The login `PATH`, for agents and servers.
    pub path_env: LoginPath,
    /// Akyba's MCP server and the socket its calls come back on; without them, turns have none of
    /// Akyba's own tools.
    pub gateway: Option<(PathBuf, PathBuf)>,
    /// Antigravity's folder (`~/.gemini`), whose settings must not let a call through unasked.
    pub antigravity: Option<PathBuf>,
}

/// One server in an assistant's Connections: what its agent has, and what the assistant may do with
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub key: String,
    /// What it's called: "Mail".
    pub name: String,
    /// Where the person signs in to it, for when it needs that.
    pub how_to_sign_in: String,
    pub origin: Origin,
    pub state: State,
    /// The assistant may use it.
    pub given: bool,
    /// Its agent no longer has it.
    pub gone: bool,
    /// Each look at it takes a model, so watching it costs tokens.
    pub takes_a_model: bool,
    pub tools: Vec<ToolRow>,
}

/// What a person can do about an agent no assistant may run on.
const TRY_AGAIN: &str = "Try again in Connections, or choose another agent.";

/// An assistant's Connections, read anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub servers: Vec<Connection>,
    /// Why its agent couldn't be asked: the servers are as they were last read.
    pub unread: Option<String>,
    /// Why no assistant runs on its agent now, for the person to have it tried again
    /// ([`Service::try_again`]).
    pub stopped: Option<String>,
}

/// What decides an assistant's calls, as its files say it now.
struct May {
    given: Vec<String>,
    chosen: Vec<ToolPolicy>,
    known: Known,
}

impl May {
    fn leaves(&self) -> Leaves<'_> {
        Leaves { given: &self.given, chosen: &self.chosen, known: &self.known }
    }
}

/// Something the app tells the person: a Mac notification, a phone push, or a mark on the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// Something that couldn't wait.
    Urgent { assistant: String, name: String, title: String, body: String, message: u64 },
    /// The digest is in.
    Brief { assistant: String, name: String, items: usize, message: u64 },
    /// A call or a draft waits for the person.
    Action { assistant: String, name: String, title: String, message: u64 },
    /// It said something.
    Said { assistant: String, message: u64 },
    /// A turn started or ended: the list's working mark.
    Working { assistant: String, on: bool },
    /// Something else in its thread or settings changed: the person's own message, a card's state, a
    /// rule.
    Changed { assistant: String },
}

impl Event {
    /// Whose it is.
    #[must_use]
    pub fn assistant(&self) -> &str {
        match self {
            Self::Urgent { assistant, .. }
            | Self::Brief { assistant, .. }
            | Self::Action { assistant, .. }
            | Self::Said { assistant, .. }
            | Self::Working { assistant, .. }
            | Self::Changed { assistant } => assistant,
        }
    }
}

/// The two things each assistant does by itself, side by side: a digest that takes minutes to
/// write must not keep it from seeing what's urgent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    /// Fetching and triage.
    Watch,
    /// The digest, the status and its tasks.
    Speak,
}

/// One assistant as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub persona: String,
    pub agent: Agent,
    pub on: bool,
    /// A turn runs now.
    pub working: bool,
    /// What it does in it, in words: "Looking in Tracker…".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<String>,
    /// Messages from it since the person last read the thread.
    pub unread: usize,
    /// Calls and drafts waiting for the person.
    pub waiting: usize,
    /// When it last looked at its sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<i64>,
    /// A source's last error, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_digest: Option<i64>,
    /// How it looks now: its persona's picture.
    #[serde(default)]
    pub mood: persona::Mood,
    /// It's asleep for having had nothing to do a while ([`persona::Naps`]), not for its hours: the
    /// person looking at it wakes it. Only this Mac's own views need it.
    #[serde(skip)]
    pub napping: bool,
}

/// What a card's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Send,
    Edit,
    Drop,
    Allow,
    Deny,
    Undo,
    Later,
    /// Keeps what it noticed: the line named in the text, or every one that waits.
    Remember,
    /// Doesn't, and it's never asked again.
    Refuse,
}

/// A line of the gateway's call log.
#[derive(Serialize)]
struct CallLine<'a> {
    at: i64,
    run: &'a str,
    tool: &'a str,
    arguments: &'a Value,
    outcome: &'a str,
}

/// An item waiting for the digest, with what triage said of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Waiting {
    item: Item,
    why: String,
    /// It would have been urgent, past the hour's limit or in quiet hours.
    #[serde(default)]
    was_urgent: bool,
}

/// The clock file: the schedules' last looks, and the thread's read marker.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ReadClock {
    #[serde(flatten)]
    schedules: Clock,
    /// The newest message the person has seen.
    #[serde(default)]
    read: u64,
}

/// Finds the account an agent runs on now from the one chosen for it (none: its default); `None` is
/// its main login.
type FindAccount = Box<dyn Fn(Agent, Option<&str>) -> Option<accounts::Account> + Send>;

/// Every assistant on this Mac.
pub struct Service {
    setup: Setup,
    upstream: Arc<dyn Upstream>,
    runs: Mutex<HashMap<String, RunContext>>,
    live: Mutex<HashMap<String, live::Live>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    files: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    events: Mutex<Vec<Event>>,
    /// Finds an assistant's account, as the settings are now.
    find_account: Mutex<Option<FindAccount>>,
    /// Told that there are events to take.
    listener: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// What's still running from an earlier tick.
    busy: Mutex<HashSet<(String, Part)>>,
    /// How many of the person's messages each assistant is answering.
    answering: Mutex<HashMap<String, usize>>,
    /// Those on their way to another Mac, and whether each was on.
    leaving: Mutex<HashMap<String, bool>>,
    /// Which have napped, having had nothing to do a while.
    naps: Mutex<persona::Naps>,
    /// Who the person is, for sources' `{me}`.
    me: Mutex<String>,
    /// What wakes its reminders' thread.
    reminding: reminding::Reminding,
    /// The drafts made while an assistant tells what a look found, by its id: they come after the
    /// message that says so, never before it.
    held_back: Mutex<HashMap<String, Vec<(String, Card)>>>,
    /// How many calls each telling made, by its run's token, for [`MOST_READS`].
    reads: Mutex<HashMap<String, usize>>,
    /// The commands each run ran, by its token, for its job's runs.
    ran: Mutex<HashMap<String, Vec<super::commands::Line>>>,
}

/// How many tools a telling may call: the thread around a reply, who wrote it, and a little more.
/// Past that it tells with what it has, so a busy look doesn't read everything it found again.
pub const MOST_READS: usize = 4;

/// How many of its last tellings from the same job a telling is reminded of, and how much of each.
const TOLD_BEFORE: usize = 3;
const TOLD_CHARACTERS: usize = 400;

/// Marks a part of an assistant's tick as running until it's dropped, a panic included.
struct Running {
    service: Arc<Service>,
    key: (String, Part),
}

/// Counts an answer under way, its message in the thread included, until it's dropped.
struct Answering<'a> {
    service: &'a Service,
    id: &'a str,
}

impl<'a> Answering<'a> {
    fn of(service: &'a Service, id: &'a str) -> Self {
        *service.answering.lock().expect("not poisoned").entry(id.to_owned()).or_default() += 1;
        Self { service, id }
    }
}

impl Drop for Answering<'_> {
    fn drop(&mut self) {
        if let Ok(mut answering) = self.service.answering.lock()
            && let Some(count) = answering.get_mut(self.id)
        {
            *count -= 1;
            if *count == 0 {
                answering.remove(self.id);
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut busy) = self.service.busy.lock() {
            busy.remove(&self.key);
        }
    }
}

fn lock(map: &Mutex<HashMap<String, Arc<Mutex<()>>>>, id: &str) -> Arc<Mutex<()>> {
    map.lock().expect("a lock table isn't poisoned").entry(id.to_owned()).or_default().clone()
}

/// A run's token: the gateway answers only the runs it knows by theirs.
fn new_run_token() -> String {
    format!("run-{}", engine::new_session_id())
}

/// What came of a job whose time passed while the Mac slept.
fn asleep() -> Came {
    Came::Failed { why: "the Mac wasn't awake then".to_owned() }
}

fn first_line(text: &str) -> String {
    text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().chars().take(200).collect()
}

fn clock_label(time: i64) -> String {
    Local.timestamp_opt(time, 0).single().map(|at| at.format("%H:%M").to_string()).unwrap_or_default()
}

/// A held call's arguments after the person edited its draft: JSON replaces them whole; words
/// replace every argument that held the draft's old words.
fn edited(arguments: &Value, old: &str, new: &str) -> Value {
    if let Ok(object @ Value::Object(_)) = serde_json::from_str::<Value>(new) {
        return object;
    }
    match arguments {
        Value::String(text) if !old.is_empty() && text.trim() == old.trim() => Value::String(new.to_owned()),
        Value::Object(fields) => {
            Value::Object(fields.iter().map(|(name, value)| (name.clone(), edited(value, old, new))).collect())
        }
        Value::Array(values) => Value::Array(values.iter().map(|value| edited(value, old, new)).collect()),
        other => other.clone(),
    }
}

/// What a turn's prompt ends with: how its answer is to be written. Nothing for a run that doesn't talk to the
/// person.
fn how_to_write(home: &Home, assistant: &Assistant, kind: RunKind) -> String {
    if !kind.is_turn() {
        return String::new();
    }
    let chosen = Personality::load(&home.personality());
    let openings = personality::openings(&Thread::at(&home.thread()).page(None, 40).0);
    // A telling's character comes in its prompt, right before what came (`frame::tell_prompt`).
    let note = personality::note(&assistant.name, &chosen, &openings);
    // After the character, so it wins on length; inside the note's parentheses.
    let length = Length::load(&home.length()).note();
    match note.strip_suffix(')') {
        Some(open) => format!("{open}{length})"),
        None => note + &length,
    }
}

/// What of a run's frame holds through its session, with how it talks for a turn.
fn standing_of(home: &Home, assistant: &Assistant, kind: RunKind) -> String {
    let talks = kind.is_turn().then(|| {
        let chosen = Personality::load(&home.personality());
        personality::words(persona::find(&assistant.persona), &assistant.name, &chosen)
            + &Length::load(&home.length()).words()
    });
    frame::standing(talks.as_deref())
}

/// When a turn is, for its prompt: the frame has no time, so that it stays the same for the model's cache.
fn when_now(kind: RunKind, now: i64) -> String {
    if !kind.is_turn() {
        return String::new();
    }
    let local = Local.timestamp_opt(now, 0).single();
    local.map(|at| format!("(It's {}.)\n\n", at.format("%a %-d %b %Y %H:%M"))).unwrap_or_default()
}

/// What a run of `assistant` is told before its prompt: who it is, its rules, what it remembers, and in a
/// turn how it talks. Nothing in it changes from turn to turn but what it learns, so the model's cache
/// keeps it. Triage hears nothing of that: its verdicts are the same whoever they're for.
fn frame_of(home: &Home, assistant: &Assistant, kind: RunKind, can_learn: bool, now: i64) -> String {
    let talks = kind.is_turn().then(|| {
        let chosen = Personality::load(&home.personality());
        personality::words(persona::find(&assistant.persona), &assistant.name, &chosen)
            + &Length::load(&home.length()).words()
    });
    frame::frame(&Parts {
        name: &assistant.name,
        instructions: &home.load_instructions(),
        rules: &learning::load_rules(&home.rules()),
        facts: &learning::load_memory(&home.memory()),
        jobs: &super::jobs::in_frame(&jobs::jobs_in(home), assistant, now),
        can_learn,
        talks: talks.as_deref(),
    })
}

/// What a run of `kind` answers in, when that's a schema, and the folder it starts in: each kind that may
/// run beside a turn has its own, for the frame it reads there.
fn apart(home: &Home, kind: RunKind) -> (Option<Value>, PathBuf) {
    match kind {
        RunKind::Notice => (Some(super::noticing::schema()), home.notice_work()),
        _ if kind.is_turn() => (None, home.work()),
        _ => (Some(frame::triage_schema()), home.triage_work()),
    }
}

/// What a turn's session doesn't know of the thread, as a note for its prompt: all of the thread's
/// end for a new session (`resumed` false), up to the message it answers.
/// What it told last from where `items` came, newest last, so a telling in a session of its own knows
/// what the person heard already.
fn told_before(messages: &[Message], items: &[Item]) -> Vec<String> {
    let mut told: Vec<String> = messages
        .iter()
        .rev()
        .filter(|message| {
            matches!(&message.card, Some(Card::Telling { source, .. }) if items.iter().any(|item| item.source == *source))
        })
        .take(TOLD_BEFORE)
        .map(|message| message.text.chars().take(TOLD_CHARACTERS).collect())
        .collect();
    told.reverse();
    told
}

fn missed(home: &Home, key: &str, sessions: &home::Sessions, resumed: bool, said: Option<&Said>) -> Option<String> {
    let seen = if resumed { sessions.seen.get(key).copied().unwrap_or(0) } else { 0 };
    let asking = said.map_or(u64::MAX, |said| said.message);
    let mut missed = Thread::at(&home.thread()).messages();
    missed.retain(|message| message.id > seen && message.id < asking);
    frame::recap(&missed)
}

impl Service {
    #[must_use]
    pub fn new(setup: Setup, upstream: Arc<dyn Upstream>) -> Self {
        Self {
            setup,
            upstream,
            runs: Mutex::new(HashMap::new()),
            live: Mutex::default(),
            sessions: Mutex::new(HashMap::new()),
            files: Mutex::new(HashMap::new()),
            events: Mutex::new(Vec::new()),
            find_account: Mutex::default(),
            listener: Mutex::new(None),
            busy: Mutex::new(HashSet::new()),
            answering: Mutex::new(HashMap::new()),
            leaving: Mutex::new(HashMap::new()),
            naps: Mutex::default(),
            me: Mutex::new(String::new()),
            reminding: reminding::Reminding::default(),
            held_back: Mutex::new(HashMap::new()),
            reads: Mutex::new(HashMap::new()),
            ran: Mutex::new(HashMap::new()),
        }
    }

    fn home(&self, id: &str) -> Home {
        Home::of(&self.setup.root, id)
    }

    fn emit(&self, event: Event) {
        self.events.lock().expect("events aren't poisoned").push(event);
        if let Some(listener) = &*self.listener.lock().expect("the listener isn't poisoned") {
            listener();
        }
    }

    fn changed(&self, id: &str) {
        self.reminding.look_again();
        self.emit(Event::Changed { assistant: id.to_owned() });
    }

    /// Has `listener` called, on whichever thread it happens, when there are events to take.
    pub fn on_event(&self, listener: Box<dyn Fn() + Send>) {
        *self.listener.lock().expect("the listener isn't poisoned") = Some(listener);
    }

    /// Has `find` say which account an assistant runs on. Asked at each turn, since the settings change.
    pub fn find_accounts(&self, find: FindAccount) {
        *self.find_account.lock().expect("not poisoned") = Some(find);
    }

    /// Says who the person is: their address, for sources' `{me}`.
    pub fn set_me(&self, me: &str) {
        me.clone_into(&mut self.me.lock().expect("not poisoned"));
    }

    /// Changes an assistant's sessions as they are now, whatever another run wrote meanwhile.
    fn change_sessions(&self, id: &str, change: impl FnOnce(&mut home::Sessions)) {
        self.with_files(id, |home| {
            let mut sessions = home.load_sessions();
            change(&mut sessions);
            let _ = home.save_sessions(&sessions);
        });
    }

    /// Runs `change` with the assistant's file lock held.
    fn with_files<T>(&self, id: &str, change: impl FnOnce(&Home) -> T) -> T {
        let file = lock(&self.files, id);
        let _held = {
            profiling::scope!("lock wait: assistant files");
            file.lock().expect("a file lock isn't poisoned")
        };
        change(&self.home(id))
    }

    /// What happened since the last call: for notifications and marks.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().expect("events aren't poisoned"))
    }

    /// Every assistant.
    #[must_use]
    pub fn list(&self) -> Vec<Assistant> {
        home::list(&self.setup.root)
    }

    /// One assistant.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<Assistant> {
        is_id(id).then(|| self.home(id).load()).flatten()
    }

    /// Every assistant as the list shows it.
    #[must_use]
    pub fn rows(&self, now: i64) -> Vec<Row> {
        let live = self.live.lock().expect("not poisoned").clone();
        self.list()
            .into_iter()
            .map(|assistant| {
                let home = self.home(&assistant.id);
                let clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
                let messages = Thread::at(&home.thread()).messages();
                let unread: Vec<&Message> =
                    messages.iter().filter(|message| message.from != From::You && message.id > clock.read).collect();
                let unread_card =
                    |kind: fn(&Card) -> bool| unread.iter().any(|message| message.card.as_ref().is_some_and(kind));
                let asks = messages
                    .iter()
                    .filter(|message| message.state.is_none() && matches!(message.card, Some(Card::Connect { .. })));
                let waiting = policy::load_actions(&home.actions())
                    .iter()
                    .filter(|action| action.state == ActionState::Waiting)
                    .count()
                    + asks.count();
                let cursors = items::load_cursors(&home.cursors());
                let local = Local.timestamp_opt(now, 0).single();
                let notify = self.in_force(&assistant).notify;
                let next_digest = local.and_then(|now| notify.digest.next(&now)).map(|at| at.timestamp());
                let problem = cursors.values().find_map(|cursor| cursor.error.clone());
                let signs = persona::mood(persona::Signs {
                    on: assistant.on,
                    working: live.contains_key(&assistant.id),
                    waiting,
                    urgent_unread: unread_card(|card| {
                        matches!(card, Card::Urgent { .. } | Card::Telling { needs_you: true, .. })
                    }),
                    brief_unread: unread_card(|card| matches!(card, Card::Brief { .. })),
                    problem: problem.is_some(),
                    asleep: local.is_some_and(|now| persona::asleep(&notify, &now)),
                });
                let (mood, napping, fell) = {
                    let mut naps = self.naps.lock().expect("naps aren't poisoned");
                    let was = naps.napping(&assistant.id);
                    let mood = naps.mood(&assistant.id, signs, !unread.is_empty(), now);
                    (mood, naps.napping(&assistant.id), naps.napping(&assistant.id) != was)
                };
                if fell {
                    // Nothing else happened, so whoever shows it hears it, the phone included.
                    self.emit(Event::Changed { assistant: assistant.id.clone() });
                }
                Row {
                    working: live.contains_key(&assistant.id),
                    doing: live.get(&assistant.id).map(|live| live.doing.clone()),
                    unread: unread.len(),
                    waiting,
                    checked: cursors.values().map(|cursor| cursor.tried).filter(|tried| *tried > 0).max(),
                    problem,
                    mood,
                    napping,
                    next_digest: next_digest.filter(|_| assistant.on),
                    id: assistant.id,
                    name: assistant.name,
                    persona: assistant.persona,
                    agent: assistant.engine.agent,
                    on: assistant.on,
                }
            })
            .collect()
    }

    /// Makes a new assistant.
    ///
    /// # Errors
    /// When its home can't be written.
    pub fn create(&self, name: &str, agent: Agent, instructions: &str, now: i64) -> std::io::Result<Assistant> {
        let taken: Vec<String> = self.list().into_iter().map(|assistant| assistant.id).collect();
        let assistant = Assistant::new(super::new_id(&taken, now), name, agent, now);
        home::create(&self.setup.root, &assistant, instructions)?;
        Ok(assistant)
    }

    /// Saves an assistant as another Mac edited it, or makes it when it has no id yet.
    ///
    /// # Errors
    /// Why it can't be, in words for the person.
    pub fn put(&self, mut assistant: Assistant, instructions: Option<&str>, now: i64) -> Result<Assistant, String> {
        if assistant.id.is_empty() {
            if let Some(problem) = assistant.problem() {
                return Err(problem);
            }
            assistant.commands = super::commands::Commands::default();
            let taken: Vec<String> = self.list().into_iter().map(|assistant| assistant.id).collect();
            assistant.id = super::new_id(&taken, now);
            assistant.created = now;
            home::create(&self.setup.root, &assistant, instructions.unwrap_or_default())
                .map_err(|error| error.to_string())?;
            self.changed(&assistant.id);
            return Ok(assistant);
        }
        let Some(kept) = self.get(&assistant.id) else {
            return Err("That assistant isn't there any more.".to_owned());
        };
        // Its commands are set on this Mac alone: what another Mac sends doesn't know of them.
        assistant.commands = kept.commands;
        if let Some(instructions) = instructions {
            self.set_instructions(&assistant.id, instructions).map_err(|error| error.to_string())?;
        }
        self.save(&assistant).map_err(|error| error.to_string())?;
        // As it was saved: moved to another agent, it has that one's servers.
        self.get(&assistant.id).ok_or_else(|| "That assistant isn't there any more.".to_owned())
    }

    /// An assistant to give to someone else, as JSON: see [`Bundle::shared`].
    ///
    /// # Errors
    /// When there's no such assistant, or it can't be read.
    pub fn export(&self, id: &str) -> Result<String, String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let bundle = Bundle::shared(&self.home(id), assistant).map_err(|error| error.to_string())?;
        serde_json::to_string_pretty(&bundle).map_err(|error| error.to_string())
    }

    /// Makes a new assistant of one someone else gave: see [`Bundle::adopt`].
    ///
    /// # Errors
    /// Why it can't be, in words for the person.
    pub fn import(&self, text: &str, now: i64) -> Result<Assistant, String> {
        let taken: Vec<String> = self.list().into_iter().map(|assistant| assistant.id).collect();
        let assistant = Bundle::read(text)?.adopt(&self.setup.root, &taken, now)?;
        self.changed(&assistant.id);
        Ok(assistant)
    }

    /// Packs an assistant to move to another Mac. It's paused here from now on, its work under way
    /// finished first; then either [`Service::left`] or [`Service::stays`] ends the move. Blocks for as
    /// long as a turn takes.
    ///
    /// # Errors
    /// When there's no such assistant, it's leaving already, or it can't be packed.
    pub fn leave(&self, id: &str) -> Result<Bundle, String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        {
            let mut leaving = self.leaving.lock().expect("not poisoned");
            if leaving.contains_key(id) {
                return Err(format!("{} is already on its way.", assistant.name));
            }
            leaving.insert(id.to_owned(), assistant.on);
        }
        let packed = self.save(&Assistant { on: false, ..assistant.clone() }).and_then(|()| {
            while self.busy.lock().expect("not poisoned").iter().any(|(busy, _)| busy == id)
                || self.answering.lock().expect("not poisoned").contains_key(id)
                || self.reminding.runs(id)
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            self.with_files(id, |home| Bundle::whole(home, &assistant))
        });
        packed.map_err(|error| {
            self.stays(id);
            error.to_string()
        })
    }

    /// The other Mac has it: it goes from here.
    ///
    /// # Errors
    /// When it can't be removed.
    pub fn left(&self, id: &str) -> std::io::Result<()> {
        self.delete(id)?;
        self.leaving.lock().expect("not poisoned").remove(id);
        Ok(())
    }

    /// The move didn't happen: it goes on here as it was.
    pub fn stays(&self, id: &str) {
        let was_on = self.leaving.lock().expect("not poisoned").remove(id);
        if let (Some(on), Some(assistant)) = (was_on, self.get(id)) {
            let _ = self.save(&Assistant { on, ..assistant });
        }
    }

    /// Nobody said how the move ended. It may be running on the other Mac, so here it stays paused
    /// and says so, rather than both answering the same mail.
    pub fn unsure_if_left(&self, id: &str, now: i64) {
        self.leaving.lock().expect("not poisoned").remove(id);
        if let Some(assistant) = self.get(id) {
            let words =
                "The other Mac didn't say whether I arrived, so I'm paused here. Turn me on here if I'm not there.";
            self.note(&assistant, words, now);
        }
    }

    /// Takes in an assistant from another Mac.
    ///
    /// # Errors
    /// Why it can't be, in words for the person.
    pub fn arrive(&self, bundle: &Bundle) -> Result<Assistant, String> {
        let assistant = bundle.arrive(&self.setup.root)?;
        self.changed(&assistant.id);
        Ok(assistant)
    }

    /// Saves an assistant's settings, as the person changed them. On another agent than before it has that
    /// one's servers, as it last had them ([`Home::settled`]).
    ///
    /// # Errors
    /// When there's no such assistant, something in it can't be, or it can't be written.
    pub fn save(&self, assistant: &Assistant) -> std::io::Result<()> {
        self.with_files(&assistant.id, |home| {
            if !home.settings().exists() {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such assistant"));
            }
            if let Some(problem) = assistant.problem() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, problem));
            }
            Self::noting(home, chrono::Utc::now().timestamp(), || {
                // Set where jobs aren't known yet, a digest is one there is.
                if home.load().is_some_and(|before| before.notify.digest != assistant.notify.digest) {
                    let mut kept = Kept::load(&home.jobs());
                    kept.digest_was_set();
                    kept.save(&home.jobs())?;
                }
                home.save(&home.settled(assistant)?)
            })
        })?;
        self.changed(&assistant.id);
        Ok(())
    }

    /// Pauses an assistant, or has it go on.
    ///
    /// # Errors
    /// When there's no such assistant or it can't be written, in words.
    pub fn pause(&self, id: &str, on: bool) -> Result<(), String> {
        self.change_settings(id, |assistant| assistant.on = on)
    }

    /// Turns an assistant's sounds on or off, or (`None`) has them follow the setting for every
    /// assistant.
    ///
    /// # Errors
    /// When there's no such assistant or it can't be written, in words.
    pub fn set_sounds(&self, id: &str, on: Option<bool>) -> Result<(), String> {
        self.change_settings(id, |assistant| assistant.notify.sounds = on)
    }

    /// Changes who an assistant is and what runs it, and nothing it does: its jobs may have changed
    /// since these were read.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn dress(&self, id: &str, name: &str, persona: &str, engine: &super::Engine) -> Result<(), String> {
        self.with_files(id, |home| {
            let mut assistant = home.load().ok_or("There's no such assistant.")?;
            name.trim().clone_into(&mut assistant.name);
            persona.clone_into(&mut assistant.persona);
            assistant.engine = engine.clone();
            assistant.problem().map_or(Ok(()), Err)?;
            let saved = home.settled(&assistant).and_then(|assistant| home.save(&assistant));
            saved.map_err(|error| error.to_string())
        })?;
        self.changed(id);
        Ok(())
    }

    /// # Errors
    /// When it can't be removed.
    pub fn delete(&self, id: &str) -> std::io::Result<()> {
        self.with_files(id, |_| home::delete(&self.setup.root, id))?;
        self.changed(id);
        Ok(())
    }

    #[must_use]
    pub fn instructions(&self, id: &str) -> String {
        self.home(id).load_instructions()
    }

    /// # Errors
    /// When it can't be written.
    pub fn set_instructions(&self, id: &str, text: &str) -> std::io::Result<()> {
        self.with_files(id, |home| Self::noting(home, chrono::Utc::now().timestamp(), || home.save_instructions(text)))
    }

    /// A page of an assistant's thread, newest last, and whether older messages remain.
    #[must_use]
    pub fn thread(&self, id: &str, before: Option<u64>, most: usize) -> (Vec<Message>, bool) {
        Thread::at(&self.home(id).thread()).page(before, most)
    }

    /// The person looked at an assistant: pointed at it, or opened its chat or card, here or on the
    /// phone. One that napped wakes, and whoever shows it hears.
    pub fn stir(&self, id: &str, now: i64) {
        if self.naps.lock().expect("naps aren't poisoned").stir(id, now) {
            self.emit(Event::Changed { assistant: id.to_owned() });
        }
    }

    /// When the next assistant caught up falls asleep if nothing stirs it, as [`Self::rows`] last saw.
    #[must_use]
    pub fn next_nap(&self) -> Option<i64> {
        self.naps.lock().expect("naps aren't poisoned").next()
    }

    /// The person has read the thread up to `message`.
    ///
    /// # Errors
    /// When the clock can't be written.
    pub fn mark_read(&self, id: &str, message: u64) -> std::io::Result<()> {
        self.with_files(id, |home| {
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            clock.read = clock.read.max(message);
            write_json(&home.clock(), &clock)
        })?;
        self.changed(id);
        Ok(())
    }

    /// What it learned: its rules and the facts you told it.
    #[must_use]
    pub fn learned(&self, id: &str) -> (Vec<Rule>, Vec<Fact>) {
        let home = self.home(id);
        (learning::load_rules(&home.rules()), learning::load_memory(&home.memory()))
    }

    /// The person changes a rule or a fact. Answers whether there was one.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn change_learned(&self, id: &str, rule: &str, change: &Change) -> std::io::Result<bool> {
        let found = self.with_files(id, |home| learning::change(&home.rules(), &home.memory(), rule, change))?;
        self.changed(id);
        Ok(found)
    }

    /// Tokens by kind of run since `since`.
    #[must_use]
    pub fn usage(&self, id: &str, since: i64) -> std::collections::BTreeMap<String, engine::Usage> {
        log::totals(&self.home(id).runs(), since)
    }

    /// The person writes to an assistant: their message goes in the thread at once, and the
    /// answer follows from [`Service::answer`].
    ///
    /// # Errors
    /// When there's no such assistant or the thread can't be written.
    pub fn say(&self, id: &str, text: &str, reply_to: Option<u64>, now: i64) -> std::io::Result<Message> {
        if self.get(id).is_none() {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such assistant"));
        }
        if self.leaving.lock().expect("not poisoned").contains_key(id) {
            return Err(std::io::Error::other("It's moving to another Mac; write to it there."));
        }
        let message = self.with_files(id, |home| {
            let message = Thread::at(&home.thread()).say(From::You, text.trim(), None, reply_to, now)?;
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            clock.read = clock.read.max(message.id);
            write_json(&home.clock(), &clock)?;
            Ok::<_, std::io::Error>(message)
        })?;
        self.changed(id);
        Ok(message)
    }

    /// Answers the person's message with a turn, which may learn from its words.
    pub fn answer(&self, id: &str, message: &Message, now: i64) {
        let Some(assistant) = self.get(id) else { return };
        let _answering = Answering::of(self, id);
        // What came of its held actions since its last turn, so it knows what was sent.
        let since = self.with_files(id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let mut since = Vec::new();
            for action in actions.iter_mut().filter(|action| !action.told && action.state != ActionState::Waiting) {
                let outcome = match action.state {
                    ActionState::Done => "was made",
                    ActionState::Failed => "failed",
                    ActionState::Denied => "was refused by the person",
                    ActionState::Expired | ActionState::Waiting => "expired unanswered",
                };
                since.push(format!("Action {} ({}__{}) {outcome}.", action.id, action.server, action.tool));
                action.told = true;
            }
            let _ = policy::save_actions(&home.actions(), &actions);
            since
        });
        let said = Said { message: message.id, text: message.text.clone(), what_it_does: false };
        let answering = message.reply_to.and_then(|id| {
            let thread = Thread::at(&self.home(&assistant.id).thread());
            thread.messages().into_iter().find(|known| known.id == id).map(|known| known.text)
        });
        let prompt = frame::chat_prompt(&since, answering.as_deref(), &message.text);
        let result = self.turn(&assistant, RunKind::Chat, &prompt, Some(&said), now);
        self.post_answer(&assistant, &result, None, Some(message.id), now);
    }

    /// Writes a turn's answer in the thread, or why it failed.
    fn post_answer(
        &self,
        assistant: &Assistant,
        result: &RunResult,
        card: Option<Card>,
        reply_to: Option<u64>,
        now: i64,
    ) -> Option<Message> {
        let message = self.with_files(&assistant.id, |home| {
            let thread = Thread::at(&home.thread());
            match (&result.error, result.text.trim()) {
                (None, text) if !text.is_empty() || card.is_some() => {
                    thread.say(From::Assistant, text, card, reply_to, now).ok()
                }
                (None, _) => None,
                (Some(error), _) if error == live::STOPPED => {
                    thread.say(From::Akyba, "Stopped.", card, reply_to, now).ok()
                }
                (Some(error), _) => {
                    let words = format!("{} couldn't answer: {error}", assistant.engine.agent.name());
                    thread.say(From::Akyba, &words, card, reply_to, now).ok()
                }
            }
        });
        if result.error.is_none() {
            // Its session wrote these, or was told them: the next turn's recap starts after them.
            let newest = Thread::at(&self.home(&assistant.id).thread()).messages().last().map_or(0, |last| last.id);
            let account = self.account(assistant);
            let key = home::Sessions::key(assistant.engine.agent, account.as_ref().map(|account| account.id.as_str()));
            self.change_sessions(&assistant.id, |sessions| {
                sessions.seen.insert(key, newest);
            });
        }
        let message = message?;
        self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
        Some(message)
    }

    fn note(&self, assistant: &Assistant, text: &str, now: i64) {
        let said = self
            .with_files(&assistant.id, |home| Thread::at(&home.thread()).say(From::Akyba, text, None, None, now).ok());
        if let Some(message) = said {
            self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
        }
    }

    /// The account an assistant runs on now, when not the main login: the one chosen for it, else its
    /// agent's default.
    fn account(&self, assistant: &Assistant) -> Option<accounts::Account> {
        let agent = assistant.engine.agent;
        accounts::variable(agent)?;
        let chosen = assistant.engine.account.as_deref();
        if let Some(find) = self.find_account.lock().expect("not poisoned").as_ref() {
            return find(agent, chosen);
        }
        chosen.filter(|id| *id != accounts::MAIN).map(|id| accounts::Account {
            id: id.to_owned(),
            agent,
            name: String::new(),
            share_settings: true,
            borrowed_from: None,
        })
    }

    /// The agent an assistant's servers are asked of.
    fn who(&self, assistant: &Assistant) -> Who {
        let account = self.account(assistant);
        Who {
            agent: assistant.engine.agent,
            account: account.as_ref().map(|account| account.id.clone()),
            home: account.as_ref().and_then(|account| {
                Some((accounts::variable(account.agent)?, accounts::folder(&self.setup.accounts, account)))
            }),
            small_model: assistant.engine.triage_model.clone(),
        }
    }

    /// What an assistant may do, read again for each call: a switch the person turns while it works
    /// counts at once.
    fn may(&self, id: &str) -> May {
        self.with_files(id, |home| {
            let (given, chosen) = home.load().map(|now| (now.servers, now.tools)).unwrap_or_default();
            May { given, chosen, known: read_json(&home.known()).unwrap_or_default() }
        })
    }

    /// Has an assistant meet the tools of servers it was given since it last looked.
    fn meet(&self, id: &str, servers: &[Found]) {
        self.with_files(id, |home| {
            let Some(settings) = home.load() else { return };
            let mut known: Known = read_json(&home.known()).unwrap_or_default();
            if policy::meet(&mut known, &settings.servers, servers) {
                let _ = write_json(&home.known(), &known);
            }
        });
    }

    /// The servers an assistant's agent has, its own tools of them met.
    fn look(&self, assistant: &Assistant, look: Look) -> Result<Vec<Found>, String> {
        let servers = self.upstream.servers(&self.who(assistant), look)?;
        self.meet(&assistant.id, &servers);
        Ok(servers)
    }

    /// An assistant's Connections: every server its agent has and those it was given that its agent
    /// no longer has, the ones that are on first, then by name.
    ///
    /// # Errors
    /// When its agent can't be asked, in words.
    pub fn connections(&self, id: &str, look: Look) -> Result<Vec<Connection>, String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let servers = self.look(&assistant, look)?;
        let (who, may) = (self.who(&assistant), self.may(id));
        // One that's off shows what its tools would be let do once it's on.
        let every: Vec<String> = servers.iter().map(|server| server.key.clone()).collect();
        let mut known = may.known.clone();
        policy::meet(&mut known, &every, &servers);
        let leaves = Leaves { given: &every, chosen: &may.chosen, known: &known };
        let mut connections: Vec<Connection> = servers
            .iter()
            .map(|server| Connection {
                key: server.key.clone(),
                name: servers::title(&server.name),
                how_to_sign_in: servers::how_to_sign_in(assistant.engine.agent, &server.agent_name),
                origin: server.origin,
                state: server.state,
                given: may.given.contains(&server.key),
                gone: false,
                takes_a_model: self.upstream.takes_a_model(&who, &server.key),
                tools: leaves.rows(server),
            })
            .collect();
        let gone = may.given.iter().filter(|key| !servers.iter().any(|server| server.key == **key));
        connections.extend(gone.map(|key| Connection {
            key: key.clone(),
            name: servers::title_of_key(assistant.engine.agent, key),
            how_to_sign_in: String::new(),
            origin: Origin::Setup,
            state: State::Offline,
            given: true,
            gone: true,
            takes_a_model: false,
            tools: Vec::new(),
        }));
        connections.sort_by_key(|connection| (!connection.given, connection.name.to_lowercase()));
        Ok(connections)
    }

    /// An assistant's Connections as its agent has them now; when it can't be asked, as they were last
    /// read, with why.
    ///
    /// # Errors
    /// When it can't be asked and never could, in words.
    pub fn connections_now(&self, id: &str) -> Result<Listed, String> {
        let stopped = self.get(id).and_then(|assistant| self.upstream.stopped(&self.who(&assistant)));
        match self.connections(id, Look::Fresh) {
            Ok(servers) => Ok(Listed { servers, unread: None, stopped }),
            Err(why) => match self.connections(id, Look::Kept) {
                Ok(servers) => Ok(Listed { servers, unread: Some(why), stopped }),
                Err(_) => Err(why),
            },
        }
    }

    /// Tries again whether assistants may run on this one's agent. Blocks, for some seconds.
    ///
    /// # Errors
    /// Why they still may not, in words.
    pub fn try_again(&self, id: &str) -> Result<(), String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        self.upstream.may_run(&self.who(&assistant), true)
    }

    /// The servers every assistant's agent has, by the key its settings name it by: for another Mac
    /// that edits them.
    #[must_use]
    pub fn servers(&self) -> Vec<Server> {
        let mut asked: Vec<String> = Vec::new();
        let mut servers: Vec<Server> = Vec::new();
        for who in self.list().iter().map(|assistant| self.who(assistant)) {
            if asked.contains(&who.key()) {
                continue;
            }
            asked.push(who.key());
            for found in self.upstream.servers(&who, Look::Known).unwrap_or_default() {
                let from = who.agent.name().to_owned();
                if let Some(known) = servers.iter_mut().find(|known| known.name == found.key) {
                    if !known.from.contains(&from) {
                        known.from.push(from);
                    }
                    continue;
                }
                // Where it is stays with its agent.
                let mut server = Server::new("", Transport::Http { url: String::new() }, &from);
                server.name = found.key;
                server.auth = if found.origin == Origin::Account { Auth::Oauth } else { Auth::None };
                servers.push(server);
            }
        }
        servers
    }

    /// Finds out what a server's tools are for where its agent leaves that out: for its permissions,
    /// as they're opened. `heard` is told each time more is known. Blocks, for half a minute where only
    /// a model can say; what that cost is kept with the assistant's runs.
    pub fn describe(&self, id: &str, server: &str, now: i64, heard: &dyn Fn()) {
        let Some(assistant) = self.get(id) else { return };
        let who = self.who(&assistant);
        loop {
            match self.upstream.describe(&who, server) {
                Told::Nothing => return,
                Told::Free => {}
                Told::ByModel(usage) => self.note_carried(&assistant, Some(usage), now),
            }
            heard();
        }
    }

    /// The person says that some of a server's tools, which say nothing of themselves, only read.
    ///
    /// # Errors
    /// When its agent can't be asked or it can't be written, in words.
    pub fn confirm_reads(&self, id: &str, server: &str, tools: &[String]) -> Result<(), String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let servers = self.look(&assistant, Look::Known)?;
        let found = servers.iter().find(|found| found.key == server).ok_or("Its agent no longer has that server.")?;
        self.with_files(id, |home| {
            let mut known: Known = read_json(&home.known()).unwrap_or_default();
            policy::confirm(&mut known, found, tools);
            write_json(&home.known(), &known)
        })
        .map_err(|error| error.to_string())?;
        self.changed(id);
        Ok(())
    }

    /// Changes an assistant's settings as they are now.
    fn change_settings(&self, id: &str, change: impl FnOnce(&mut Assistant)) -> Result<(), String> {
        self.with_files(id, |home| {
            let mut assistant = home.load().ok_or("There's no such assistant.")?;
            change(&mut assistant);
            assistant.problem().map_or(Ok(()), Err)?;
            Self::noting(home, chrono::Utc::now().timestamp(), || home.save(&assistant))
                .map_err(|error| error.to_string())
        })?;
        self.changed(id);
        Ok(())
    }

    /// Switches a server on or off for an assistant. What was chosen for its tools stays.
    ///
    /// # Errors
    /// When something it watches needs it, or it can't be written; in words.
    pub fn give(&self, id: &str, server: &str, on: bool) -> Result<(), String> {
        self.change_settings(id, |assistant| {
            assistant.servers.retain(|given| given != server);
            if on {
                assistant.servers.push(server.to_owned());
            }
        })?;
        if on {
            self.connected(id, server);
        }
        Ok(())
    }

    /// Has an assistant watch something more.
    ///
    /// # Errors
    /// When it hasn't been given that server, or it can't be written; in words.
    pub fn watch(&self, id: &str, source: super::Source) -> Result<(), String> {
        self.change_settings(id, |assistant| assistant.sources.push(source))
    }

    /// Has an assistant stop watching a source.
    ///
    /// # Errors
    /// When it can't be written, in words.
    pub fn unwatch(&self, id: &str, source: &str) -> Result<(), String> {
        self.change_settings(id, |assistant| assistant.sources.retain(|known| known.id != source))
    }

    /// Says what an assistant may do with some of a server's tools.
    ///
    /// # Errors
    /// When it can't be written, in words.
    pub fn choose(&self, id: &str, server: &str, tools: &[String], leave: Policy, now: i64) -> Result<(), String> {
        self.change_settings(id, |assistant| {
            for tool in tools {
                policy::choose(&mut assistant.tools, server, tool, leave, now);
            }
        })
    }

    /// Puts a server's tools back to their defaults for an assistant, those it added since too.
    ///
    /// # Errors
    /// When its agent can't be asked or it can't be written, in words.
    pub fn reset(&self, id: &str, server: &str) -> Result<(), String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let servers = self.look(&assistant, Look::Known)?;
        let found = servers.iter().find(|found| found.key == server).ok_or("Its agent no longer has that server.")?;
        let mut known = self.may(id).known;
        self.change_settings(id, |assistant| policy::reset(&mut assistant.tools, &mut known, found))?;
        self.with_files(id, |home| write_json(&home.known(), &known)).map_err(|error| error.to_string())
    }

    /// The servers a run of `kind` has, as far as Akyba knows: none for a run that doesn't talk to the person.
    fn known_for(&self, assistant: &Assistant, kind: RunKind) -> Vec<Found> {
        if !kind.is_turn() {
            return Vec::new();
        }
        // Claude Code lists its servers again as the turn opens; the others are asked now.
        let look = if assistant.engine.agent == Agent::Claude { Look::Known } else { Look::Fresh };
        self.look(assistant, look).or_else(|_| self.look(assistant, Look::Known)).unwrap_or_default()
    }

    /// Runs one turn of `kind` for `assistant`, and keeps its session, its log line and its run's
    /// gateway context. Triage has no session and no tools.
    #[profiling::function]
    fn turn(&self, assistant: &Assistant, kind: RunKind, prompt: &str, said: Option<&Said>, now: i64) -> RunResult {
        let home = self.home(&assistant.id);
        let session_lock = lock(&self.sessions, &assistant.id);
        let _session = kind.is_turn().then(|| {
            profiling::scope!("lock wait: assistant session");
            session_lock.lock().expect("a session lock isn't poisoned")
        });
        self.works(assistant, kind, true);
        if let Err(why) = self.may_run(assistant, kind, now) {
            self.works(assistant, kind, false);
            return RunResult { error: Some(why), ..RunResult::default() };
        }
        let frame_text = frame_of(&home, assistant, kind, said.is_some(), now);
        let standing = standing_of(&home, assistant, kind);
        let agent = assistant.engine.agent;
        let model = assistant.engine.model_for(kind);
        let on = self.account(assistant);
        let account_id = on.as_ref().map(|account| account.id.as_str());
        // Its agent's home. Nothing of Akyba's is written there: it may be borrowed.
        let account = on
            .as_ref()
            .and_then(|account| Some((accounts::variable(agent)?, accounts::folder(&self.setup.accounts, account))));
        let key = home::Sessions::key(agent, account_id);
        let (schema, work) = apart(&home, kind);
        let mut result = RunResult::default();
        let known = self.known_for(assistant, kind);
        let may = self.may(&assistant.id);
        let hide = if agent == Agent::Antigravity { gateway::hidden_files } else { gateway::hidden };
        let hidden = hide(&known, &may.leaves());
        // A session the agent no longer has (deleted, or on another account) is replaced once by a
        // new one: the thread goes on, and rules and memory come with the frame.
        for attempt in 0..2 {
            let sessions = home.load_sessions();
            let resumed = if kind.keeps_session() { sessions.get(agent, account_id).map(str::to_owned) } else { None };
            let missed = kind.keeps_session().then(|| missed(&home, &key, &sessions, resumed.is_some(), said));
            let prompt = missed.flatten().unwrap_or_default()
                + &when_now(kind, now)
                + prompt
                + &how_to_write(&home, assistant, kind);
            let fresh = (kind.is_turn() && resumed.is_none() && agent == Agent::Claude).then(engine::new_session_id);
            let token = new_run_token();
            let gateway = self.setup.gateway.as_ref().filter(|_| kind.is_turn()).map(|(program, socket)| Gateway {
                program: program.clone(),
                socket: socket.clone(),
                assistant: assistant.id.clone(),
                run: token.clone(),
            });
            if gateway.is_some() {
                let context = RunContext { assistant: assistant.id.clone(), kind, said: said.cloned() };
                self.runs.lock().expect("not poisoned").insert(token.clone(), context);
            }
            let request = Request {
                agent,
                model,
                kind,
                prompt: &prompt,
                frame: &frame_text,
                standing: &standing,
                schema: schema.as_ref(),
                session: resumed.as_deref(),
                new_session: fresh.as_deref(),
                work: &work,
                account: account.as_ref().map(|(variable, folder)| (*variable, folder.as_path())),
                gateway: gateway.as_ref(),
                hidden: &hidden,
            };
            result = self.run(assistant, &request, &known, now);
            if kind.is_turn() {
                self.ended(&assistant.id, &mut result);
            }
            self.runs.lock().expect("not poisoned").remove(&token);
            self.reads.lock().expect("not poisoned").remove(&token);
            result.commands = self.ran.lock().expect("not poisoned").remove(&token).unwrap_or_default();
            let ended = chrono::Utc::now().timestamp().max(now);
            let record = Record {
                kind,
                agent,
                model: model.map(str::to_owned),
                started: now,
                ended,
                usage: result.usage,
                error: result.error.clone(),
            };
            let _ = log::note(&home.runs(), &record);
            if kind.keeps_session() {
                // The id Akyba gave a new session is the one it has; else the one the agent says.
                match (&result.error, fresh.clone().or_else(|| result.session.clone())) {
                    (None, Some(session)) => {
                        self.change_sessions(&assistant.id, |sessions| sessions.set(agent, account_id, &session));
                    }
                    // Its session is as good as before: the person stopped the turn, not the conversation.
                    (Some(error), _) if error == live::STOPPED => {}
                    (Some(error), _) if resumed.is_some() && engine::session_gone(error) => {
                        self.change_sessions(&assistant.id, |sessions| sessions.forget(agent, account_id));
                        if attempt == 0 {
                            continue;
                        }
                    }
                    // Any other failure keeps it: a plan's limit or the network isn't a reason to
                    // forget a conversation, and a turn may have acted before it failed.
                    (Some(_), _) if resumed.is_some() => {
                        self.change_sessions(&assistant.id, |sessions| sessions.failed(agent, account_id));
                    }
                    _ => {}
                }
            }
            break;
        }
        self.works(assistant, kind, false);
        result
    }

    /// Whether an assistant's agent may run at all. The answer to a message says why not; work of the
    /// assistant's own says it once in the thread, or nobody would know why it's quiet.
    fn may_run(&self, assistant: &Assistant, kind: RunKind, now: i64) -> Result<(), String> {
        let asked = kind == RunKind::Chat;
        let may = self.upstream.may_run(&self.who(assistant), asked);
        if let Err(why) = &may
            && !asked
            && !Thread::at(&self.home(&assistant.id).thread()).messages().iter().any(|said| said.text.contains(why))
        {
            self.note(assistant, &format!("{why} {TRY_AGAIN}"), now);
        }
        may.map_err(|why| format!("{why} {TRY_AGAIN}"))
    }

    /// Runs what `request` asks for. Claude Code and Antigravity use their own servers, and put each
    /// call to [`Service::asked`] as they go; Codex's calls come through the gateway.
    fn run(&self, assistant: &Assistant, request: &Request, known: &[Found], now: i64) -> RunResult {
        let failed = |why: String| RunResult { error: Some(why), ..RunResult::default() };
        let invocation = engine::invocation(request);
        let (agent, kind, path_env) = (request.agent, request.kind, &self.setup.path_env.now());
        let until = Instant::now() + kind.timeout();
        let run = request.gateway.map_or("", |gateway| gateway.run.as_str());
        let stop = if kind.is_turn() { self.stop_of(&assistant.id) } else { Stop::default() };
        let mut came_back = |failed: Option<String>| self.came_back(&assistant.id, failed);
        match agent {
            Agent::Claude if kind.is_turn() => {
                let (mut claude, found) = match talk::Claude::open(&invocation, path_env) {
                    Ok(opened) => opened,
                    Err(why) => return failed(why),
                };
                let servers = self.upstream.noted(&self.who(assistant), found);
                self.meet(&assistant.id, &servers);
                claude.stops_with(stop);
                let mut decide = |ask: &Ask| {
                    let of = servers::of_claude_call(&servers, ask.server, ask.tool);
                    self.asked(assistant, run, ask, of, now)
                };
                claude.turn(request.prompt, until, &mut decide, &mut came_back)
            }
            Agent::Antigravity if kind.is_turn() => {
                if let Err(why) = reach::holds(&self.setup.antigravity.clone().unwrap_or_default()) {
                    return failed(why);
                }
                let own: Vec<Value> = request.gateway.iter().map(|gateway| gateway.for_acp()).collect();
                let turn = talk::AntigravityTurn {
                    prompt: request.prompt,
                    session: request.session,
                    model: request.model,
                    small: false,
                    told_why: true,
                    servers: Value::Array(own),
                    stop,
                };
                let mut decide = |ask: &Ask| {
                    let of = known.iter().find(|server| Some(server.agent_name.as_str()) == ask.server);
                    self.asked(assistant, run, ask, of.map(|server| (server, ask.tool.to_owned())), now)
                };
                talk::antigravity_turn(&invocation, path_env, &turn, until, &mut decide, &mut came_back)
            }
            _ => super::runner::run_until(agent, &invocation, path_env, kind.timeout(), &stop),
        }
    }

    /// An agent asks to call `of`, a tool of one of its own servers (`None` when it's none Akyba
    /// knows): the answer it waits for. A held call isn't made; it's kept as it was asked, and Akyba
    /// makes it when the person says so.
    fn asked(&self, assistant: &Assistant, run: &str, ask: &Ask, of: Option<(&Found, String)>, now: i64) -> Answer {
        if engine::is_own_tool(ask) {
            // Akyba's own: its MCP server puts it to the gateway.
            return Answer::Allow;
        }
        if let Some(why) = self.over_reads(run) {
            self.log_call(&assistant.id, run, (ask.tool, ask.arguments), &Route::Refuse(why.clone()), now);
            return Answer::Deny(why);
        }
        let route = match &of {
            Some((server, tool)) => {
                gateway::decide(server, tool, ask.arguments.clone(), &self.may(&assistant.id).leaves())
            }
            None => Route::Refuse(format!("There's no tool {} for you.", ask.tool)),
        };
        self.log_call(&assistant.id, run, (ask.tool, ask.arguments), &route, now);
        let within: Vec<Found> = of.map(|(server, _)| server.clone()).into_iter().collect();
        self.shows(&assistant.id, &route, &within, &self.may(&assistant.id).leaves());
        match route {
            Route::Allow { .. } => Answer::Allow,
            Route::Hold { server, tool, arguments, read_only } => {
                Answer::Deny(self.ask_person(assistant, (&server, &tool, arguments), read_only, now))
            }
            Route::Refuse(why) => Answer::Deny(why),
            Route::Own(_) => Answer::Deny("You don't have that tool.".to_owned()),
        }
    }

    /// Counts a telling's call of a tool; past [`MOST_READS`], why it may read no more.
    fn over_reads(&self, run: &str) -> Option<String> {
        let telling = self.runs.lock().expect("not poisoned").get(run).is_some_and(|run| run.kind == RunKind::Telling);
        if !telling {
            return None;
        }
        let mut reads = self.reads.lock().expect("not poisoned");
        let count = reads.entry(run.to_owned()).or_insert(0);
        *count += 1;
        (*count > MOST_READS).then(|| {
            "That's all the reading for this message: tell the person with what you have, and say in a few words \
             what you couldn't see."
                .to_owned()
        })
    }

    fn log_call(&self, id: &str, run: &str, (tool, arguments): (&str, &Value), route: &Route, now: i64) {
        let outcome = match route {
            Route::Allow { .. } => "allowed",
            Route::Hold { .. } => "held",
            Route::Refuse(_) => "refused",
            Route::Own(_) => "akyba",
        };
        let _ = append_line(&self.home(id).calls(), &CallLine { at: now, run, tool, arguments, outcome });
    }

    /// Holds a call with its question to the person; the words are the model's answer.
    fn ask_person(&self, assistant: &Assistant, call: (&str, &str, Value), read_only: bool, now: i64) -> String {
        let (key, tool, arguments) = call;
        let server = self.server_name(assistant, key);
        let text = format!("May I use \"{}\" in {}?", held::spoken(tool), servers::title(&server));
        let card = Card::Approval { action: 0, server, tool: tool.to_owned(), arguments: arguments.clone(), read_only };
        self.hold(assistant, ActionKind::Approval, (key, tool, arguments), &text, card, now)
            .map_or_else(|| "Couldn't hold the call, so it wasn't made.".to_owned(), gateway::held)
    }

    /// What a server is called for a person.
    fn server_name(&self, assistant: &Assistant, key: &str) -> String {
        let servers = self.upstream.servers(&self.who(assistant), Look::Known).unwrap_or_default();
        servers.into_iter().find(|server| server.key == key).map_or_else(|| key.to_owned(), |server| server.name)
    }

    /// The gateway: a run's `tools/list` or `tools/call`, from Akyba's MCP server. Only runs this
    /// service started, for their own assistant, get anything.
    pub fn tool_call(&self, assistant: &str, run: &str, method: &str, params: &Value, now: i64) -> Value {
        let context = self.runs.lock().expect("not poisoned").get(run).cloned();
        let Some(context) = context.filter(|context| context.assistant == assistant) else {
            return if method == "tools/list" {
                json!({"tools": []})
            } else {
                gateway::said("This run isn't one Akyba started.", true)
            };
        };
        let Some(settings) = self.get(assistant) else { return gateway::said("The assistant is gone.", true) };
        let servers = self.look(&settings, Look::Known).unwrap_or_default();
        let may = self.may(assistant);
        // Only Codex's servers are offered here; the others' agents call theirs themselves, and one
        // way to each tool is enough.
        let offered = if settings.engine.agent == Agent::Codex { servers.as_slice() } else { &[] };
        if method == "tools/list" {
            return gateway::listing(offered, &may.leaves(), &context);
        }
        let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let own = name.starts_with(&gateway::tool_name(gateway::OWN, ""));
        if let Some(why) = self.over_reads(run).filter(|_| !own) {
            self.log_call(assistant, run, (name, &arguments), &Route::Refuse(why.clone()), now);
            return gateway::said(&why, true);
        }
        let within = if own { servers.as_slice() } else { offered };
        let route = gateway::route(name, arguments.clone(), within, &may.leaves(), &context);
        self.log_call(assistant, run, (name, &arguments), &route, now);
        self.shows(assistant, &route, &servers, &may.leaves());
        match route {
            Route::Refuse(why) => gateway::said(&why, true),
            Route::Allow { server, tool, arguments } => {
                let called = self.upstream.call(&self.who(&settings), &server, &tool, &arguments);
                let answer = called.map_or_else(|error| gateway::said(&error, true), |called| called.result);
                self.came_back(assistant, mcp::is_error(&answer).then(|| mcp::result_text(&answer)));
                answer
            }
            Route::Hold { server, tool, arguments, read_only } => {
                gateway::said(&self.ask_person(&settings, (&server, &tool, arguments), read_only, now), false)
            }
            Route::Own(own) => self.own(&settings, (run, &context), own, now),
        }
    }

    /// Keeps a call for the person, with its card (its action filled in) in the thread; the action
    /// that waits already when it's the same call again.
    fn hold(
        &self,
        assistant: &Assistant,
        kind: ActionKind,
        call: (&str, &str, Value),
        text: &str,
        card: Card,
        now: i64,
    ) -> Option<u64> {
        let (server, tool, arguments) = call;
        let agent = self.who(assistant).key();
        let held = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let before = actions.len();
            let action = policy::hold(&mut actions, kind, &agent, (server, tool), arguments, now);
            if actions.len() == before {
                return Some((action.id, None));
            }
            policy::save_actions(&home.actions(), &actions).ok()?;
            let card = match card {
                Card::Approval { server, tool, arguments, read_only, .. } => {
                    Card::Approval { action: action.id, server, tool, arguments, read_only }
                }
                Card::Draft { to, text, .. } => Card::Draft { action: action.id, to, text },
                other => other,
            };
            if let Some(later) = self.held_back.lock().expect("not poisoned").get_mut(&assistant.id) {
                later.push((text.to_owned(), card));
                return Some((action.id, None));
            }
            let message = Thread::at(&home.thread()).say(From::Assistant, text, Some(card), None, now).ok()?;
            Some((action.id, Some(message.id)))
        });
        let (action, asked) = held?;
        if let Some(message) = asked {
            self.emit(Event::Action {
                assistant: assistant.id.clone(),
                name: assistant.name.clone(),
                title: text.to_owned(),
                message,
            });
        }
        Some(action)
    }

    fn own(&self, assistant: &Assistant, (run, context): (&str, &RunContext), own: Own, now: i64) -> Value {
        match own {
            Own::RunCommand { command } => self.run_command(assistant, run, &command, now),
            Own::AllowCommand { command, never, quote } => {
                self.allow_command(assistant, context, (&command, never, &quote), now)
            }
            Own::SetReminder(wanted) => self.set_reminder(assistant, context, &wanted, now),
            Own::ListReminders => {
                gateway::said(&Reminders::load(&self.home(&assistant.id).reminders()).listing(now), false)
            }
            Own::CancelReminder { id, quote } => self.cancel_asked(assistant, context, (&id, &quote), now),
            Own::SetJob(wanted) => self.set_job(assistant, context, &wanted, now),
            Own::ListJobs => self.list_jobs(assistant, now),
            Own::StopJob { id, quote } => self.stop_asked(assistant, context, (&id, &quote), now),
            Own::SetLevel { level, quote } => self.set_level(assistant, context, (&level, &quote), now),
            Own::Post { text } => {
                let said = self.with_files(&assistant.id, |home| {
                    Thread::at(&home.thread()).say(From::Assistant, &text, None, None, now).ok()
                });
                match said {
                    Some(message) => {
                        self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
                        gateway::said("Posted.", false)
                    }
                    None => gateway::said("Couldn't post.", true),
                }
            }
            Own::Draft { server, tool, arguments, to, text } => {
                let title =
                    if to.is_empty() { "A draft for you to send".to_owned() } else { format!("A draft to {to}") };
                let card = Card::Draft { action: 0, to, text };
                match self.hold(assistant, ActionKind::Draft, (&server, &tool, arguments), &title, card, now) {
                    Some(action) => gateway::said(&format!("Drafted as action {action}; the person sends it."), false),
                    None => gateway::said("Couldn't keep the draft.", true),
                }
            }
            Own::Remember { text, quote } => {
                let date = Local
                    .timestamp_opt(now, 0)
                    .single()
                    .map(|at| at.format("%Y-%m-%d").to_string())
                    .unwrap_or_default();
                let learned = self.with_files(&assistant.id, |home| {
                    let mut facts = learning::load_memory(&home.memory());
                    let fact = learning::remember(&mut facts, &text, &quote, context.said.as_ref(), &date)?;
                    learning::save_memory(&home.memory(), &facts).map_err(|error| error.to_string())?;
                    Ok::<_, String>((fact.id, fact.text))
                });
                self.note_learned(assistant, learned, true, now)
            }
            Own::ProposeRule(proposal) => {
                let learned = self.with_files(&assistant.id, |home| {
                    let mut rules = learning::load_rules(&home.rules());
                    let rule = learning::propose(&mut rules, &proposal, context.said.as_ref(), now)?;
                    learning::save_rules(&home.rules(), &rules).map_err(|error| error.to_string())?;
                    Ok::<_, String>((rule.id, rule.text))
                });
                self.note_learned(assistant, learned, false, now)
            }
        }
    }

    /// The model's answer for a rule or fact it proposed, and the thread's Learned card when it was
    /// accepted.
    fn note_learned(
        &self,
        assistant: &Assistant,
        learned: Result<(String, String), String>,
        memory: bool,
        now: i64,
    ) -> Value {
        let (id, text) = match learned {
            Ok(learned) => learned,
            Err(why) => return gateway::said(&why, true),
        };
        let card = Card::Learned { rule: id.clone(), text, memory };
        let words = if memory { "I'll remember that." } else { "Learned." };
        let said = self.with_files(&assistant.id, |home| {
            Thread::at(&home.thread()).say(From::Assistant, words, Some(card), None, now).ok()
        });
        if let Some(message) = said {
            self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
        }
        gateway::said(&format!("Kept as {id}."), false)
    }

    /// The person presses a card's button on message `card`; `text` is an edit's new words.
    ///
    /// # Errors
    /// Why nothing happened, in words.
    pub fn act(&self, id: &str, card: u64, act: Act, text: Option<&str>, now: i64) -> Result<(), String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let thread_path = self.home(id).thread();
        let thread = Thread::at(&thread_path);
        let message =
            thread.messages().into_iter().find(|message| message.id == card).ok_or("There's no such card.")?;
        let Some(shown) = message.card.clone() else { return Err("That message has no card.".to_owned()) };
        if message.state.is_some_and(|state| state != CardState::Later) {
            return Err("That card was already answered.".to_owned());
        }
        let io = |error: std::io::Error| error.to_string();
        let done = match (shown, act) {
            (Card::Learned { rule, .. }, Act::Undo) => {
                self.change_learned(id, &rule, &Change::Off).map_err(io)?;
                thread.mark(card, CardState::Undone, now).map_err(io)
            }
            (Card::Reminder { reminder, .. }, Act::Undo) => match self.cancel_reminder(id, &reminder) {
                // Its line says so with it.
                Ok(true) => Ok(()),
                Ok(false) => Err("That reminder doesn't wait any more.".to_owned()),
                Err(error) => Err(error.to_string()),
            },
            (Card::Job { change, .. }, Act::Undo) => self.undo_job(id, card, change, now),
            (Card::Personality { before, after, .. }, Act::Undo) => self.undo_level(id, card, (before, after), now),
            (Card::Commands { line, never, .. }, Act::Undo) => self.undo_command(id, card, (&line, never), now),
            (Card::Connect { server, .. }, Act::Allow | Act::Deny) => {
                self.connect(id, card, &server, act == Act::Allow, now)
            }
            (Card::Draft { action, .. } | Card::Approval { action, .. }, Act::Send | Act::Allow | Act::Edit) => {
                self.make(&assistant, card, action, if act == Act::Edit { text } else { None }, now)
            }
            (Card::Draft { action, .. } | Card::Approval { action, .. }, Act::Drop | Act::Deny) => {
                self.with_files(id, |home| {
                    let mut actions = policy::load_actions(&home.actions());
                    if let Some(found) =
                        actions.iter_mut().find(|found| found.id == action && found.state == ActionState::Waiting)
                    {
                        found.state = ActionState::Denied;
                    }
                    policy::save_actions(&home.actions(), &actions)
                })
                .map_err(io)?;
                thread
                    .mark(card, if act == Act::Drop { CardState::Dropped } else { CardState::Denied }, now)
                    .map_err(io)
            }
            (Card::Noticed { .. }, Act::Remember | Act::Refuse) => {
                let kept = act == Act::Remember;
                let answer = if kept { super::noticing::Answer::Kept } else { super::noticing::Answer::Refused };
                self.answer_noticed(&assistant, card, text, answer, now)
            }
            (_, Act::Later) => thread.mark(card, CardState::Later, now).map_err(io),
            _ => Err("That button isn't on this card.".to_owned()),
        };
        self.changed(id);
        done
    }

    /// Makes a held call exactly as recorded (after the person's edit, if any), once: Akyba has the
    /// agent make it, so no model is asked again.
    fn make(&self, assistant: &Assistant, card: u64, action: u64, edit: Option<&str>, now: i64) -> Result<(), String> {
        let (held, sent) = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let found = actions.iter_mut().find(|found| found.id == action).ok_or("That action is gone.")?;
            if found.state != ActionState::Waiting {
                return Err("That action was already answered.".to_owned());
            }
            let mut sent = None;
            if let Some(edit) = edit {
                let messages = Thread::at(&home.thread()).messages();
                let shown = messages.into_iter().find(|message| message.id == card).and_then(|message| message.card);
                let old = match &shown {
                    Some(Card::Draft { text, .. }) => text.as_str(),
                    _ => "",
                };
                let arguments = edited(&found.arguments, old, edit);
                // The call never held the words as shown: sending it would send the old ones.
                if arguments == found.arguments && edit.trim() != old.trim() {
                    return Err("Your words couldn't be put in what it would send, so nothing was sent.".to_owned());
                }
                sent = shown.map(|shown| match shown {
                    Card::Draft { action, to, .. } => Card::Draft { action, to, text: edit.to_owned() },
                    Card::Approval { action, server, tool, read_only, .. } => {
                        Card::Approval { action, server, tool, arguments: arguments.clone(), read_only }
                    }
                    other => other,
                });
                found.arguments = arguments;
            }
            // Marked before the call, so a second press while it runs can't make it twice.
            found.state = ActionState::Done;
            let held = found.clone();
            policy::save_actions(&home.actions(), &actions).map_err(|error| error.to_string())?;
            Ok((held, sent))
        })?;
        let who = self.who(assistant);
        // Turned off, or handed to another agent, since it was held.
        let answer = if held.server == gateway::OWN && held.tool == super::commands::TOOL {
            self.run_held_command(assistant, &held.arguments, now)
        } else if self.may(&assistant.id).leaves().leave(&held.server, &held.tool, None) == Policy::Off {
            Err("it's turned off for this assistant now.".to_owned())
        } else if held.agent != who.key() {
            Err("the assistant runs on another agent now. Ask it again.".to_owned())
        } else {
            self.upstream.call(&who, &held.server, &held.tool, &held.arguments)
        };
        if let Ok(called) = &answer {
            self.note_carried(assistant, called.usage, now);
        }
        let answer = answer.map(|called| called.result);
        let done = if held.kind == ActionKind::Draft { CardState::Sent } else { CardState::Allowed };
        let (state, card_state, words) = match &answer {
            Ok(result) if !mcp::is_error(result) => {
                (ActionState::Done, done, format!("Done: {}", first_line(&mcp::result_text(result))))
            }
            Ok(result) => (
                ActionState::Failed,
                CardState::Failed,
                format!("{} failed: {}", held::spoken(&held.tool), first_line(&mcp::result_text(result))),
            ),
            Err(error) => {
                (ActionState::Failed, CardState::Failed, format!("{} failed: {error}", held::spoken(&held.tool)))
            }
        };
        let said = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            if let Some(found) = actions.iter_mut().find(|found| found.id == action) {
                found.state = state;
                found.result = Some(words.clone());
            }
            policy::save_actions(&home.actions(), &actions).map_err(|error| error.to_string())?;
            let thread = Thread::at(&home.thread());
            thread.mark_sent(card, card_state, sent, now).map_err(|error| error.to_string())?;
            thread.say(From::Akyba, &words, None, Some(card), now).map_err(|error| error.to_string())
        })?;
        self.emit(Event::Said { assistant: assistant.id.clone(), message: said.id });
        Ok(())
    }

    /// Starts every assistant's minute at `now`, on this Mac's clock, and returns at once: each
    /// assistant watches and speaks on threads of its own, so one's long turn holds up neither the
    /// others nor its own watching. What still runs from an earlier minute isn't started again.
    pub fn tick_all(self: &Arc<Self>, now: i64) {
        let Some(at) = Local.timestamp_opt(now, 0).single() else { return };
        for assistant in self.list() {
            for part in [Part::Watch, Part::Speak] {
                let key = (assistant.id.clone(), part);
                if !self.busy.lock().expect("not poisoned").insert(key.clone()) {
                    continue;
                }
                let running = Running { service: self.clone(), key };
                let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
                    let (id, part) = &running.key;
                    match part {
                        Part::Watch => running.service.watch_at(id, &at),
                        Part::Speak => running.service.speak_at(id, &at),
                    }
                });
            }
        }
    }

    /// Watching's minute: actions that waited a day expire; then, when the assistant is on, its due
    /// sources are fetched and what's new is triaged.
    pub fn watch_at<Tz: TimeZone>(&self, id: &str, at: &DateTime<Tz>) {
        let now = at.timestamp();
        let Some(assistant) = self.get(id) else { return };
        self.expire(&assistant, now);
        if assistant.on {
            let assistant = self.in_force(&assistant);
            self.fetch(&assistant, now);
            self.triage(&assistant, at);
        }
    }

    /// Speaking's minute: the digest, the status and its tasks run when due. While it's paused
    /// their times pass, so turning it on again doesn't bring them all at once.
    pub fn speak_at<Tz: TimeZone>(&self, id: &str, at: &DateTime<Tz>) {
        let now = at.timestamp();
        self.resume(id, now);
        let Some(assistant) = self.get(id).map(|assistant| self.in_force(&assistant)) else { return };
        let (digest, status, tasks) = self.with_files(id, |home| {
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            let digest = schedule::digest(&assistant.notify.digest, &mut clock.schedules.digest, at);
            // The times of what's paused pass too.
            let status = assistant.notify.status.as_ref();
            let status = status.map(|status| schedule::once(status, &mut clock.schedules.status, at));
            let status = status.unwrap_or_else(|| {
                clock.schedules.status = now;
                Due::Nothing
            });
            let looked = assistant.tasks.iter().map(|task| {
                let last = clock.schedules.tasks.entry(task.id.clone()).or_insert(0);
                (task.clone(), schedule::once(&task.schedule, last, at))
            });
            let tasks: Vec<(super::Task, Due)> = looked.filter(|(task, _)| task.on).collect();
            let _ = write_json(&home.clock(), &clock);
            (digest, status, tasks)
        });
        if !assistant.on {
            return;
        }
        let quiet = schedule::is_quiet(assistant.notify.quiet_hours.as_ref(), at);
        if matches!(digest, Due::Run(_)) && !quiet {
            let came = if self.digest(&assistant, now) {
                Came::told("what came in")
            } else {
                Came::Nothing { why: "nothing came in".to_owned() }
            };
            self.with_files(id, |home| jobs::note_run(home, super::jobs::DIGEST, came, now));
        }
        self.catch_up(&assistant, quiet, now);
        match status {
            Due::Run(_) if !quiet => {
                if let Some(job) = self.jobs(id).iter().find(|job| job.id == super::jobs::STATUS) {
                    self.post_job(&assistant, job, &self.run_job(&assistant, job, now), now);
                }
            }
            Due::Skipped(time) => {
                self.with_files(id, |home| jobs::note_run(home, super::jobs::STATUS, asleep(), time));
                let words = format!("I skipped the status due at {}: the Mac wasn't awake then.", clock_label(time));
                self.note(&assistant, &words, now);
            }
            _ => {}
        }
        let jobs = if tasks.is_empty() { Vec::new() } else { self.jobs(id) };
        for (task, due) in tasks {
            match due {
                Due::Run(_) => {
                    if let Some(job) = jobs.iter().find(|job| job.id == task.id) {
                        self.post_job(&assistant, job, &self.run_job(&assistant, job, now), now);
                    }
                }
                Due::Skipped(time) => {
                    self.with_files(id, |home| jobs::note_run(home, &task.id, asleep(), time));
                    let words = format!(
                        "I skipped \"{}\", due at {}: the Mac wasn't awake then.",
                        task.name,
                        clock_label(time)
                    );
                    self.note(&assistant, &words, now);
                }
                Due::Nothing => {}
            }
        }
        self.notice(&assistant, at);
    }

    /// Without a digest, what couldn't be told at once (it came in quiet hours, or too much came in an
    /// hour, or it couldn't be sorted) comes in one message as soon as it may, at most once an hour.
    fn catch_up(&self, assistant: &Assistant, quiet: bool, now: i64) {
        const EVERY: i64 = 3600;
        if quiet || !assistant.notify.digest.days.is_empty() {
            return;
        }
        let due = self.with_files(&assistant.id, |home| {
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            if now - clock.schedules.caught_up < EVERY || read_lines::<Waiting>(&home.inbox()).is_empty() {
                return false;
            }
            clock.schedules.caught_up = now;
            write_json(&home.clock(), &clock).is_ok()
        });
        if due {
            self.digest(assistant, now);
        }
    }

    fn expire(&self, assistant: &Assistant, now: i64) {
        let expired = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let expired = policy::expire(&mut actions, now);
            if !expired.is_empty() {
                let _ = policy::save_actions(&home.actions(), &actions);
                let thread = Thread::at(&home.thread());
                for action in &expired {
                    if let Some(message) = thread.card_for_action(action.id) {
                        let _ = thread.mark(message.id, CardState::Expired, now);
                    }
                }
            }
            expired
        });
        for action in expired {
            self.note(
                assistant,
                &format!(
                    "\"{}\" in {} waited a day unanswered, so it wasn't done.",
                    held::spoken(&action.tool),
                    servers::title_of_key(assistant.engine.agent, &action.server)
                ),
                now,
            );
        }
    }

    /// Notes what a call that only a model could carry cost.
    fn note_carried(&self, assistant: &Assistant, usage: Option<engine::Usage>, now: i64) {
        let Some(usage) = usage else { return };
        let record = Record {
            kind: RunKind::Check,
            agent: assistant.engine.agent,
            model: assistant.engine.triage_model.clone(),
            started: now,
            ended: chrono::Utc::now().timestamp().max(now),
            usage,
            error: None,
        };
        let _ = log::note(&self.home(&assistant.id).runs(), &record);
    }

    /// Fetches the due sources and queues what's new for triage. Each is one call of one read tool
    /// with the source's own arguments, made without a model wherever the agent can; nothing in what
    /// comes back can lead to another call, since triage has no tools.
    fn fetch(&self, assistant: &Assistant, now: i64) {
        let home = self.home(&assistant.id);
        let mut cursors = items::load_cursors(&home.cursors());
        let mut due: Vec<super::Source> = watch::due(&assistant.sources, &cursors, now).into_iter().cloned().collect();
        if due.is_empty() {
            return;
        }
        let me = self.me.lock().expect("not poisoned").clone();
        let who = self.who(assistant);
        // Asked anew: a tool that no longer says it only reads isn't watched with.
        let servers = self.look(assistant, Look::Fresh);
        let may = self.may(&assistant.id);
        due.retain(|source| {
            let tried = cursors.get(&source.id).map_or(0, |cursor| cursor.tried);
            !self.upstream.takes_a_model(&who, &source.server) || now - tried >= i64::from(watch::FLOOR_WITH_MODEL) * 60
        });
        let mut fresh = Vec::new();
        let mut looked: Vec<(String, Result<(), checks::Blind>)> = Vec::new();
        for source in due {
            // Each look of a job keeps what it saw apart; the job hears of its failing once.
            let mut outcome: Result<(), checks::Blind> = Ok(());
            for look in source.looks() {
                let cursor = cursors.entry(look.id.clone()).or_default();
                let failed = match self.look_once(assistant, &look, (&servers, &may.leaves(), &who, &me), cursor, now) {
                    Ok(mut found) => {
                        for item in &mut found {
                            item.job.clone_from(&source.id);
                        }
                        fresh.extend(found);
                        continue;
                    }
                    Err(blind) => blind,
                };
                if outcome.is_ok() {
                    outcome = Err(failed);
                }
            }
            looked.push((source.id, outcome));
        }
        self.with_files(&assistant.id, |home| {
            let _ = items::save_cursors(&home.cursors(), &cursors);
            for item in fresh {
                let _ = append_line(&home.pending(), &item);
            }
        });
        let jobs = self.jobs(&assistant.id);
        for (source, outcome) in looked {
            let Some(job) = jobs.iter().find(|job| job.id == source) else { continue };
            let failing = cursors.get(&source).map_or(0, |cursor| cursor.failing);
            match outcome {
                Ok(()) => self.report(assistant, job, None, now),
                Err(blind) if blind.is_told(failing) => self.report(assistant, job, Some(&blind.why), now),
                Err(_) => {}
            }
        }
    }

    /// One look of a source: what's new in what it brings, each item a message where its answer can be split
    /// into them. One block that can't be comes with what the same look brought last time.
    fn look_once(
        &self,
        assistant: &Assistant,
        look: &super::Source,
        (servers, leaves, who, me): (&Result<Vec<Found>, String>, &Leaves, &Who, &str),
        cursor: &mut items::Cursor,
        now: i64,
    ) -> Result<Vec<Item>, checks::Blind> {
        if let Err(blind) = checks::watchable(servers, leaves, look, who.agent) {
            cursor.failed(&blind.why, now);
            return Err(blind);
        }
        let since = if cursor.fetched == 0 { now - 86_400 } else { cursor.fetched };
        let arguments = items::fill(&look.arguments, since, me);
        match self.upstream.call(who, &look.server, &look.tool, &arguments) {
            Ok(called) => {
                self.note_carried(assistant, called.usage, now);
                if mcp::is_error(&called.result) {
                    let why = first_line(&mcp::result_text(&called.result));
                    cursor.failed(&why, now);
                    return Err(checks::Blind::passing(why));
                }
                let found =
                    items::split(&called.result, &look.label, look.items_at.as_deref(), look.id_field.as_deref());
                let whole = (found.len() == 1).then(|| found[0].text.clone());
                let before = cursor.last.take().unwrap_or_default();
                let mut fresh = cursor.fresh(found, now);
                if whole.is_some() {
                    for item in &mut fresh {
                        item.before.clone_from(&before);
                    }
                }
                cursor.last = whole;
                Ok(fresh)
            }
            Err(error) => {
                cursor.failed(&error, now);
                Err(checks::Blind::passing(error))
            }
        }
    }

    /// Triages one batch of what's waiting, if anything is.
    fn triage<Tz: TimeZone>(&self, assistant: &Assistant, at: &DateTime<Tz>) {
        let now = at.timestamp();
        let batch = self.with_files(&assistant.id, |home| {
            let (batch, rest) = watch::batch(read_lines::<Item>(&home.pending()));
            if !batch.is_empty() {
                let rest: String =
                    rest.iter().filter_map(|item| serde_json::to_string(item).ok()).map(|line| line + "\n").collect();
                let _ = home::write_atomic(&home.pending(), rest.as_bytes());
            }
            batch
        });
        if batch.is_empty() {
            return;
        }
        let digest = !assistant.notify.digest.days.is_empty();
        // What a job's look found is told as the job's words say, by the assistant itself; only what
        // watched sources from before jobs bring for the digest is sorted.
        let jobs = self.jobs(&assistant.id);
        let job_of = |item: &Item| {
            let id = if item.job.is_empty() {
                assistant.sources.iter().find(|source| source.label == item.source).map(|source| source.id.as_str())
            } else {
                Some(item.job.as_str())
            };
            jobs.iter().find(|job| Some(job.id.as_str()) == id && (job.from != super::jobs::Origin::Hand || !digest))
        };
        let mut told: Vec<(&super::jobs::Job, Vec<Item>)> = Vec::new();
        let mut batch_left = Vec::new();
        for item in batch {
            match job_of(&item) {
                Some(job) => match told.iter_mut().find(|(known, _)| known.id == job.id) {
                    Some((_, items)) => items.push(item),
                    None => told.push((job, vec![item])),
                },
                None => batch_left.push(item),
            }
        }
        for (job, items) in told {
            self.tell(assistant, job, &items, at);
        }
        let batch = batch_left;
        if batch.is_empty() {
            return;
        }
        let home = self.home(&assistant.id);
        let rules = learning::load_rules(&home.rules());
        let result = self.turn(assistant, RunKind::Triage, &frame::triage_prompt(&batch, digest), None, now);
        let sorted = frame::sorted(result.json.as_ref().filter(|_| result.error.is_none()), &batch, &rules);
        let quiet = schedule::is_quiet(assistant.notify.quiet_hours.as_ref(), at);
        let urgent = self.with_files(&assistant.id, |home| {
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            let thread = Thread::at(&home.thread());
            let mut urgent = Vec::new();
            for sorted in sorted {
                let may_notify = !(quiet && assistant.notify.quiet_means_silent);
                match sorted.verdict {
                    Verdict::Urgent if may_notify && clock.schedules.urgent.allow(&sorted.item.source, now) => {
                        let card = Card::Urgent {
                            source: sorted.item.source.clone(),
                            title: sorted.item.title.clone(),
                            why: sorted.why.clone(),
                        };
                        if let Ok(message) = thread.say(From::Assistant, &sorted.why, Some(card), None, now) {
                            for job in assistant.sources.iter().filter(|source| source.label == sorted.item.source) {
                                jobs::note_run(home, &job.id, Came::told(&sorted.item.title), now);
                            }
                            urgent.push((sorted.item.title, sorted.why, message.id));
                        }
                    }
                    Verdict::Urgent | Verdict::Digest => {
                        let was_urgent = sorted.verdict == Verdict::Urgent;
                        let _ = append_line(&home.inbox(), &Waiting { item: sorted.item, why: sorted.why, was_urgent });
                    }
                    Verdict::Drop if sorted.rule.is_some() => clock.schedules.muted += 1,
                    Verdict::Drop => {}
                }
            }
            let _ = write_json(&home.clock(), &clock);
            urgent
        });
        for (title, body, message) in urgent {
            self.emit(Event::Urgent {
                assistant: assistant.id.clone(),
                name: assistant.name.clone(),
                title,
                body,
                message,
            });
        }
    }

    /// Tells what a job's look found, in the assistant's own words and as the job asks: one message for
    /// all of it, with the card of news that came, and a notification unless its quiet hours keep even
    /// that quiet. When the job's condition isn't met, nothing; when the turn fails, it's said once.
    fn tell<Tz: TimeZone>(&self, assistant: &Assistant, job: &super::jobs::Job, items: &[Item], at: &DateTime<Tz>) {
        let now = at.timestamp();
        // Only reactions and thanks: told by Akyba in a line, quietly, with no model run.
        let texts: Vec<(&str, &str)> = items.iter().map(|item| (item.text.as_str(), item.before.as_str())).collect();
        if let Some(small) = super::telling::only_small_things(&texts) {
            self.with_files(&assistant.id, |home| jobs::note_run(home, &job.id, Came::told(&small.also), now));
            // Where it came from, when it's one conversation.
            let first = items.first().map(|item| item.title.as_str()).unwrap_or_default();
            let one = !first.is_empty() && items.iter().all(|item| item.title == first);
            let from = if one { format!("From: {first}\n") } else { String::new() };
            let told = RunResult { text: from + &small.also, ..RunResult::default() };
            self.post_telling(assistant, items, &told, at);
            return;
        }
        self.held_back.lock().expect("not poisoned").insert(assistant.id.clone(), Vec::new());
        let (told, (voice, decide)) = self.with_files(&assistant.id, |home| {
            let chosen = Personality::load(&home.personality());
            let persona = persona::find(&assistant.persona);
            let voice = personality::telling_voice(persona, &assistant.name, &chosen);
            let decide = personality::decide_first(&assistant.name, &chosen);
            (told_before(&Thread::at(&home.thread()).messages(), items), (voice, decide))
        });
        let prompt = frame::tell_prompt(&job.what, &job.why, &voice, items, &told) + &decide;
        let mut result = self.turn(assistant, RunKind::Telling, &prompt, None, now);
        super::job_runs::honest(&mut result);
        let came = Came::of(&result);
        let ran = result.commands.clone();
        self.with_files(&assistant.id, |home| jobs::note_run_with(home, &job.id, came.clone(), ran, now));
        if let Came::Told { .. } = came {
            self.report(assistant, job, None, now);
            self.post_telling(assistant, items, &result, at);
        } else {
            match &result.error {
                Some(why) if why != live::STOPPED => self.report(assistant, job, Some(why), now),
                _ => self.changed(&assistant.id),
            }
        }
        self.let_out(assistant, now);
    }

    /// Posts what a job's look found as the assistant told it, a message of its own: where it came from
    /// over it, its links, and its small things in a line. The person hears of it unless it's only
    /// small things, which come without a sound.
    fn post_telling<Tz: TimeZone>(&self, assistant: &Assistant, items: &[Item], result: &RunResult, at: &DateTime<Tz>) {
        let now = at.timestamp();
        let telling = super::telling::read(&result.text);
        let source = items.first().map(|item| item.source.clone()).unwrap_or_default();
        let text = if telling.only_small() { telling.also.clone() } else { telling.text.clone() };
        let card = Card::Telling {
            source: source.clone(),
            from: telling.from.clone(),
            links: telling.links.clone(),
            needs_you: telling.needs_you,
            also: telling.also.clone(),
        };
        let told = RunResult { text: text.clone(), ..result.clone() };
        let Some(message) = self.post_answer(assistant, &told, Some(card), None, now) else { return };
        let quiet = schedule::is_quiet(assistant.notify.quiet_hours.as_ref(), at);
        if !(telling.only_small() || quiet && assistant.notify.quiet_means_silent) {
            let place = [super::telling::service_name(&source), telling.from]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            let title = if telling.needs_you { "Needs your answer".to_owned() } else { place.join(" · ") };
            self.emit(Event::Urgent {
                assistant: assistant.id.clone(),
                name: assistant.name.clone(),
                title,
                body: text,
                message: message.id,
            });
        }
    }

    /// Posts the drafts held back while an assistant told something, after it, each waiting for the
    /// person.
    fn let_out(&self, assistant: &Assistant, now: i64) {
        let held = self.held_back.lock().expect("not poisoned").remove(&assistant.id).unwrap_or_default();
        for (text, card) in held {
            let said = self.with_files(&assistant.id, |home| {
                Thread::at(&home.thread()).say(From::Assistant, &text, Some(card), None, now).ok()
            });
            if let Some(message) = said {
                self.emit(Event::Action {
                    assistant: assistant.id.clone(),
                    name: assistant.name.clone(),
                    title: text,
                    message: message.id,
                });
            }
        }
    }

    /// The digest: one turn over what waited, with its Brief card; nothing when nothing waited. Whether
    /// it told anything.
    fn digest(&self, assistant: &Assistant, now: i64) -> bool {
        let (waiting, muted) = self.with_files(&assistant.id, |home| {
            let clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            (read_lines::<Waiting>(&home.inbox()), clock.schedules.muted)
        });
        if waiting.is_empty() {
            return false;
        }
        let items: Vec<Item> = waiting.iter().map(|waiting| waiting.item.clone()).collect();
        let mut sections: Vec<BriefSection> = Vec::new();
        for waited in &waiting {
            let title = if waited.was_urgent {
                format!("{} (would have been urgent)", waited.item.title)
            } else {
                waited.item.title.clone()
            };
            match sections.iter_mut().find(|section| section.source == waited.item.source) {
                Some(section) => section.items.push(title),
                None => sections.push(BriefSection { source: waited.item.source.clone(), items: vec![title] }),
            }
        }
        let result = self.turn(assistant, RunKind::Digest, &frame::digest_prompt(&items, muted), None, now);
        if result.error.as_deref() == Some(live::STOPPED) {
            // What waited waits for the next.
            self.note(assistant, "Stopped.", now);
            return false;
        }
        // A digest whose turn failed still brings its items, in a plain card.
        let result = if result.error.is_some() {
            RunResult { text: "Here's what came in.".to_owned(), error: None, ..result }
        } else {
            result
        };
        let Some(message) = self.post_answer(assistant, &result, Some(Card::Brief { sections, muted }), None, now)
        else {
            return false;
        };
        self.with_files(&assistant.id, |home| {
            // Only what this digest held goes; what was triaged while it ran waits for the next.
            let after: Vec<Waiting> = read_lines(&home.inbox());
            let left: String = after
                .iter()
                .skip(waiting.len())
                .filter_map(|item| serde_json::to_string(item).ok())
                .map(|line| line + "\n")
                .collect();
            let _ = home::write_atomic(&home.inbox(), left.as_bytes());
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            clock.schedules.muted = 0;
            let _ = write_json(&home.clock(), &clock);
        });
        self.emit(Event::Brief {
            assistant: assistant.id.clone(),
            name: assistant.name.clone(),
            items: waiting.len(),
            message: message.id,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::routines::{Day, Schedule};
    use chrono::FixedOffset;
    use std::path::Path;

    /// A made-up mail server its agent has: what it says of its tools, what it lists, and every call
    /// made to it over the agent's own connection.
    struct FakeMail {
        tools: Mutex<Value>,
        mails: Mutex<Vec<Value>>,
        calls: Mutex<Vec<(String, String, Value)>>,
        /// Each call takes a model, as an Antigravity server's Akyba can't reach does.
        carried: Mutex<bool>,
        /// The account each question was for.
        asked_of: Mutex<Vec<Who>>,
        /// Why its agent mayn't run.
        stopped: Mutex<Option<String>>,
        /// How the server is, when not ready.
        state: Mutex<Option<State>>,
        /// What it answers every call with, as an error.
        broken: Mutex<Option<String>>,
        /// What its list answers with as text, in place of its mails as JSON: a search's written list.
        written: Mutex<Option<String>>,
    }

    impl FakeMail {
        fn new() -> Self {
            Self {
                tools: Mutex::new(json!([
                    {"name": "list_messages", "annotations": {"readOnlyHint": true}},
                    {"name": "send_reply", "description": "Sends a reply"},
                ])),
                mails: Mutex::default(),
                calls: Mutex::default(),
                carried: Mutex::default(),
                asked_of: Mutex::default(),
                stopped: Mutex::default(),
                state: Mutex::default(),
                broken: Mutex::default(),
                written: Mutex::default(),
            }
        }

        fn sent(&self) -> Vec<Value> {
            let calls = self.calls.lock().expect("calls");
            calls
                .iter()
                .filter(|(_, tool, _)| tool == "send_reply")
                .map(|(_, _, arguments)| arguments.clone())
                .collect()
        }
    }

    impl Upstream for FakeMail {
        fn servers(&self, who: &Who, _: Look) -> Result<Vec<Found>, String> {
            self.asked_of.lock().expect("asked").push(who.clone());
            let tools = self.tools.lock().expect("tools");
            Ok(vec![Found {
                key: "mail".into(),
                name: "Mail".into(),
                agent_name: "mail".into(),
                prefix: String::new(),
                origin: Origin::Account,
                state: self.state.lock().expect("state").unwrap_or(State::Ready),
                address: None,
                tools: tools.as_array().into_iter().flatten().filter_map(policy::Tool::from_listing).collect(),
            }])
        }

        fn call(&self, who: &Who, server: &str, tool: &str, arguments: &Value) -> Result<reach::Called, String> {
            self.asked_of.lock().expect("asked").push(who.clone());
            self.calls.lock().expect("calls").push((server.to_owned(), tool.to_owned(), arguments.clone()));
            let text = match tool {
                "list_messages" => match self.written.lock().expect("written").clone() {
                    Some(written) => json!({ "results": written }).to_string(),
                    None => Value::Array(self.mails.lock().expect("mails").clone()).to_string(),
                },
                _ => "Sent.".to_owned(),
            };
            let carried = *self.carried.lock().expect("carried");
            if let Some(why) = self.broken.lock().expect("broken").clone() {
                let result = json!({"content": [{"type": "text", "text": why}], "isError": true});
                return Ok(reach::Called { result, usage: None });
            }
            Ok(reach::Called {
                result: json!({"content": [{"type": "text", "text": text}]}),
                usage: carried.then(|| engine::Usage { input: 25_000, ..engine::Usage::default() }),
            })
        }

        fn takes_a_model(&self, _: &Who, _: &str) -> bool {
            *self.carried.lock().expect("carried")
        }

        fn may_run(&self, _: &Who, _: bool) -> Result<(), String> {
            self.stopped.lock().expect("stopped").clone().map_or(Ok(()), Err)
        }

        fn stopped(&self, _: &Who) -> Option<String> {
            self.stopped.lock().expect("stopped").clone()
        }
    }

    const TRIAGE: [(Agent, &str); 3] = [
        (Agent::Claude, include_str!("../../tests/fixtures/assistants/claude-triage.jsonl")),
        (Agent::Codex, include_str!("../../tests/fixtures/assistants/codex-triage.jsonl")),
        (Agent::Antigravity, include_str!("../../tests/fixtures/assistants/antigravity-triage.jsonl")),
    ];

    const TURN: [(Agent, &str); 3] = [
        (Agent::Claude, include_str!("../../tests/fixtures/assistants/claude-turn.jsonl")),
        (Agent::Codex, include_str!("../../tests/fixtures/assistants/codex-turn.jsonl")),
        (Agent::Antigravity, include_str!("../../tests/fixtures/assistants/antigravity-acp.jsonl")),
    ];

    fn stream(streams: &[(Agent, &'static str); 3], agent: Agent) -> &'static str {
        streams.iter().find(|(known, _)| *known == agent).map(|(_, stream)| *stream).expect("a fixture for every agent")
    }

    /// A stand-in for an agent's CLI: triage's stream when it's asked to sort, else a turn, spoken
    /// as the agent speaks it (Claude Code's control messages, Antigravity's ACP, Codex run once).
    /// Before a turn ends it asks for each call in `asks.jsonl` and keeps what it's told in
    /// `answers.jsonl`; the turn itself is whatever `turn.sh` prints. Each run is a line of
    /// `<program>-runs.txt`: its arguments, and what it was told.
    const FAKE: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
runs="$(basename "$0")-runs.txt"
echo "claude=$CLAUDE_CONFIG_DIR codex=$CODEX_HOME" >> homes.txt
all=$(echo "$*" | tr '\n' ' ')
field() { printf '%s' "$2" | sed -n "s/.*\"$1\":\"\{0,1\}\([A-Za-z0-9_-]*\).*/\1/p"; }
turn() {
  printf '%s\n' "$all" >> "$runs"
  if [ -e asks.jsonl ]; then
    while IFS= read -r ask <&3; do
      printf '%s\n' "$ask"
      IFS= read -r answer
      printf '%s\n' "$answer" >> answers.jsonl
    done 3< asks.jsonl
  fi
  set -- "$all"
  out=$(. ./turn.sh) || exit 1
  printf '%s\n' "$out" | sed "s/\"PROMPT\"/${id:-0}/"
}
case "$all" in
  *'Once a week you may ask'*) printf '%s\n' "$all" >> "$runs"; cat noticed.jsonl; exit ;;
  *'Sort these'*) printf '%s\n' "$all" >> "$runs"; cat triage.jsonl; exit ;;
  *stream-json*--input-format*|*acp*) ;;
  *) turn < /dev/null; exit ;;
esac
while IFS= read -r line; do
  case "$line" in
    *'"mcp_status"'*) printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$(field request_id "$line")" "$(cat servers.json)" ;;
    *'"control_request"'*) printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{}}}\n' "$(field request_id "$line")" ;;
    *'"type":"user"'*) all="$all $line"; turn ;;
    *'"session/prompt"'*) id=$(field id "$line"); all="$all $line"; turn ;;
    *'"session/'*|*'"initialize"'*) all="$all $line"; printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"c4e2a1b3-5d6f-4a7b-8c9d-0e1f2a3b4c5d"}}\n' "$(field id "$line")" ;;
  esac
done
"#;

    fn fake_agent(bin: &Path, agent: Agent) {
        let servers = json!({"mcpServers": [{"name": "mail", "status": "connected", "source": "user", "tools": [
            {"name": "list_messages", "annotations": {"readOnly": true}}, {"name": "send_reply", "annotations": {}},
        ]}]});
        for (name, text) in [
            ("triage.jsonl", stream(&TRIAGE, agent)),
            ("turn.jsonl", stream(&TURN, agent)),
            ("turn.sh", "cat turn.jsonl"),
            ("servers.json", &servers.to_string()),
            (agent.program(), FAKE),
        ] {
            std::fs::write(bin.join(name), text).expect("written");
        }
        std::fs::set_permissions(bin.join(agent.program()), std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("executable");
    }

    /// Runs a turn in which the agent asks to make `calls` of its own servers (server, tool and
    /// arguments), and answers which it was let make. Codex asks through the gateway.
    fn asks(world: &World, calls: &[(&str, &str, Value)]) -> Vec<bool> {
        let agent = world.assistant.engine.agent;
        let id = &world.assistant.id;
        if agent == Agent::Codex {
            let run = running(world, None);
            let before = world.mail.calls.lock().expect("calls").len();
            let made = |(server, tool, arguments): &(&str, &str, Value)| {
                let params = json!({"name": format!("{server}__{tool}"), "arguments": arguments});
                world.service.tool_call(id, &run, "tools/call", &params, 10);
                let mut made = world.mail.calls.lock().expect("calls");
                // It made the call for the agent, which the others' agents make themselves.
                let allowed = made.len() > before;
                made.truncate(before);
                allowed
            };
            return calls.iter().map(made).collect();
        }
        let lines: Vec<String> = calls
            .iter()
            .enumerate()
            .map(|(at, (server, tool, arguments))| match agent {
                Agent::Claude => json!({"type": "control_request", "request_id": format!("ask-{at}"), "request": {
                    "subtype": "can_use_tool", "tool_name": format!("mcp__{server}__{tool}"),
                    "mcp_server": {"name": server, "source": "user"}, "input": arguments, "tool_use_id": "toolu_1",
                }}),
                _ => json!({"jsonrpc": "2.0", "id": 900 + at, "method": "session/request_permission", "params": {
                    "options": [
                        {"kind": "allow_always", "optionId": "always"}, {"kind": "allow_once", "optionId": "allow"},
                        {"kind": "reject_once", "optionId": "deny"},
                    ],
                    "toolCall": {"name": "call_mcp_tool", "toolCallId": "call-1", "rawInput":
                        {"ServerName": server, "ToolName": tool, "Arguments": arguments}},
                }}),
            })
            .map(|ask| ask.to_string() + "\n")
            .collect();
        std::fs::write(world.bin.join("asks.jsonl"), lines.concat()).expect("written");
        let _ = std::fs::remove_file(world.bin.join("answers.jsonl"));
        // A digest: nobody's message, so whatever it asks for came from what it read.
        let result = world.service.turn(&world.assistant, RunKind::Digest, "Time for the digest.", None, 10);
        assert_eq!(result.error, None, "{}", agent.name());
        std::fs::remove_file(world.bin.join("asks.jsonl")).expect("asked");
        let answers = std::fs::read_to_string(world.bin.join("answers.jsonl")).expect("answered");
        let let_through = |line: &str| {
            let answer: Value = serde_json::from_str(line).expect("JSON");
            answer["response"]["response"]["behavior"] == "allow" || answer["result"]["outcome"]["optionId"] == "allow"
        };
        answers.lines().map(let_through).collect()
    }

    struct World {
        _dir: tempfile::TempDir,
        bin: PathBuf,
        service: Arc<Service>,
        mail: Arc<FakeMail>,
        assistant: Assistant,
    }

    fn world(agent: Agent) -> World {
        let dir = tempfile::tempdir().expect("a temp dir");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        fake_agent(&bin, agent);
        let mail = Arc::new(FakeMail::new());
        let setup = Setup {
            root: dir.path().join("assistants"),
            accounts: dir.path().join("accounts"),
            path_env: format!("{}:/usr/bin:/bin", bin.display()).into(),
            gateway: Some((
                PathBuf::from("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"),
                dir.path().join("assistants.sock"),
            )),
            antigravity: Some(dir.path().join("gemini")),
        };
        let service = Arc::new(Service::new(setup, mail.clone()));
        service.set_me("sam@example.com");
        let mut assistant = service.create("Spool", agent, "Watch my mail for acme-web outages.", 1).expect("made");
        // Codex on an account of its own: this test's folder, never the person's ~/.codex.
        if agent == Agent::Codex {
            assistant.engine.account = Some("3f9a1c".into());
            service.save(&assistant).expect("saved");
        }
        assistant.servers = vec!["mail".into()];
        service.save(&assistant).expect("saved");
        // Its weekly question has tests of its own, which turn it on.
        service.set_asks_weekly(&assistant.id, false).expect("off");
        World { _dir: dir, bin, service, mail, assistant }
    }

    fn runs(world: &World) -> Vec<String> {
        let path = world.bin.join(format!("{}-runs.txt", world.assistant.engine.agent.program()));
        std::fs::read_to_string(path).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn texts(world: &World) -> Vec<(From, String)> {
        world
            .service
            .thread(&world.assistant.id, None, 100)
            .0
            .into_iter()
            .map(|message| (message.from, message.text))
            .collect()
    }

    /// In Akyba Test an assistant runs on the released app's own account folder, and Akyba leaves
    /// nothing in it: Codex is told of the gateway in its command, first turn and resumed.
    mod checks;
    mod commands;
    mod jobs;
    mod length;
    mod noticing;
    mod personality;

    #[test]
    fn a_borrowed_account_is_run_on_where_it_is_and_nothing_is_written_in_it_on_every_agent() {
        for agent in Agent::ALL {
            let mut world = world(agent);
            let released = world.bin.with_file_name("released accounts");
            let folder = released.join(format!("{}-b0b0b0", agent.program()));
            std::fs::create_dir_all(&folder).expect("the released app's folder");
            let from = released.clone();
            world.service.find_accounts(Box::new(move |agent, chosen| {
                chosen.map(|id| accounts::Account {
                    id: id.to_owned(),
                    agent,
                    name: "Work".into(),
                    share_settings: true,
                    borrowed_from: Some(from.clone()),
                })
            }));
            world.assistant.engine.account = Some("b0b0b0".into());
            world.service.save(&world.assistant).expect("saved");
            for (now, text) in [(100, "What came in from Sam?"), (200, "And since?")] {
                let asked = world.service.say(&world.assistant.id, text, None, now).expect("said");
                world.service.answer(&world.assistant.id, &asked, now);
            }
            assert!(texts(&world)[1].1.contains("ABC-123"), "{}", agent.name());

            let homes = std::fs::read_to_string(world.bin.join("homes.txt")).expect("homes");
            let on_it = homes.lines().filter(|home| home.contains(&*folder.to_string_lossy())).count();
            assert_eq!(on_it, if accounts::can_add(agent) { 2 } else { 0 }, "{}: {homes}", agent.name());
            let left = std::fs::read_dir(&folder).expect("the folder").count();
            assert_eq!(left, 0, "{}: Akyba wrote in the released app's folder", agent.name());
            if agent == Agent::Codex {
                for run in runs(&world) {
                    assert!(!run.contains("-p akyba-assistant"), "a profile that isn't there: {run}");
                    assert!(run.contains(r#"-c mcp_servers.akyba.command="/Applications/"#), "no gateway: {run}");
                }
            }
        }
    }

    /// "Default (Work)" is Work: an assistant with no account chosen runs on its agent's default, and
    /// on the new one, with a session of its own there, once the default changes.
    #[test]
    fn an_assistant_with_no_account_chosen_runs_on_the_default_one_on_every_agent() {
        for agent in Agent::ALL {
            let mut world = world(agent);
            world.assistant.engine.account = None;
            world.service.save(&world.assistant).expect("saved");
            let id = world.assistant.id.clone();
            for (now, default) in [(100, "a1a1a1"), (200, "b2b2b2")] {
                world.service.find_accounts(Box::new(move |agent, chosen| {
                    Some(accounts::Account {
                        id: chosen.unwrap_or(default).to_owned(),
                        agent,
                        name: "Work".into(),
                        share_settings: true,
                        borrowed_from: None,
                    })
                }));
                let asked = world.service.say(&id, "What came in from Sam?", None, now).expect("said");
                world.service.answer(&id, &asked, now);
                let homes = std::fs::read_to_string(world.bin.join("homes.txt")).expect("homes");
                let folder = format!("/accounts/{}-{default}", agent.program());
                // Antigravity has the one login.
                let on = accounts::can_add(agent).then_some(default);
                let ran_on = homes.lines().last().expect("a run");
                assert_eq!(ran_on.contains(&folder), on.is_some(), "{}: {homes}", agent.name());
                let sessions = Home::of(&world.service.setup.root, &id).load_sessions();
                assert!(sessions.get(agent, on).is_some(), "{}: its session is that account's", agent.name());
                let key = home::Sessions::key(agent, on);
                assert!(sessions.seen.contains_key(&key), "{}: and what it has seen", agent.name());

                // Its servers are that account's too, and a call you allowed is made there.
                world.mail.asked_of.lock().expect("asked").clear();
                world.service.connections(&id, Look::Fresh).expect("listed");
                let reply = json!({"to": "sam@example.com", "body": default});
                world
                    .service
                    .upstream
                    .call(&world.service.who(&world.assistant), "mail", "send_reply", &reply)
                    .expect("made");
                let asked_of = std::mem::take(&mut *world.mail.asked_of.lock().expect("asked"));
                assert!(asked_of.len() >= 2);
                for who in asked_of {
                    assert_eq!(who.account.as_deref(), on, "{}", agent.name());
                    let there = who.home.is_some_and(|(_, home)| home.to_string_lossy().ends_with(&folder));
                    assert_eq!(there, on.is_some(), "{}: not the main login", agent.name());
                }
            }
        }
    }

    #[test]
    fn a_message_is_answered_and_the_next_one_resumes_the_same_session_on_every_agent() {
        for agent in Agent::ALL {
            let world = world(agent);
            let id = world.assistant.id.clone();
            let asked = world.service.say(&id, "What came in from Sam?", None, 100).expect("said");
            world.service.answer(&id, &asked, 100);
            let kept = Home::of(&world.service.setup.root, &id).load_sessions();
            let session =
                kept.get(agent, world.assistant.engine.account.as_deref()).map(str::to_owned).expect("a session kept");
            let thread = texts(&world);
            assert_eq!(thread[0], (From::You, "What came in from Sam?".to_owned()), "{}", agent.name());
            assert_eq!(thread[1].0, From::Assistant, "{}: {thread:?}", agent.name());
            assert!(thread[1].1.contains("ABC-123"), "{}", agent.name());

            let again = world.service.say(&id, "And since?", None, 200).expect("said");
            world.service.answer(&id, &again, 200);
            let runs = runs(&world);
            assert_eq!(runs.len(), 2, "{}: {runs:?}", agent.name());
            assert!(runs[1].contains(&session), "{}: the second turn resumes {session}: {}", agent.name(), runs[1]);
            if agent == Agent::Claude {
                assert!(
                    runs[0].contains(&format!("--session-id {session}")),
                    "Claude Code's first turn is told its id"
                );
            }
            assert_eq!(
                world.service.usage(&id, 0).get("chat").map(|usage| usage.output > 0),
                Some(true),
                "{}",
                agent.name()
            );
            assert_eq!(
                world.service.rows(300)[0].unread,
                1,
                "{}: its last answer is unread; the first was read when the person wrote again",
                agent.name()
            );
        }
    }

    #[test]
    fn an_assistant_with_nothing_to_do_naps_and_wakes_when_looked_at_or_when_it_says_something() {
        for agent in Agent::ALL {
            let world = world(agent);
            let id = world.assistant.id.clone();
            let mood = |now: i64| world.service.rows(now).into_iter().map(|row| (row.mood, row.napping)).next();
            assert_eq!(mood(1000), Some((persona::Mood::Done, false)), "{}", agent.name());
            world.service.take_events();
            let napped = 1000 + persona::NAPS_AFTER;
            assert_eq!(mood(napped), Some((persona::Mood::Sleeping, true)), "{}", agent.name());
            let told = world.service.take_events();
            assert!(matches!(told.as_slice(), [Event::Changed { .. }]), "{}: shown everywhere: {told:?}", agent.name());

            world.service.stir(&id, napped + 1);
            assert_eq!(world.service.take_events().len(), 1, "{}: woken, it's shown again", agent.name());
            assert_eq!(mood(napped + 2), Some((persona::Mood::Done, false)), "{}", agent.name());

            let later = napped + 1 + persona::NAPS_AFTER;
            assert_eq!(mood(later), Some((persona::Mood::Sleeping, true)), "{}", agent.name());
            let asked = world.service.say(&id, "What came in from Sam?", None, later).expect("said");
            world.service.answer(&id, &asked, later);
            assert_eq!(mood(later + 1), Some((persona::Mood::Done, false)), "{}: its answer is unread", agent.name());
        }
    }

    /// Registers a run as if a turn had started it, as the gateway sees it.
    fn running(world: &World, said: Option<&Message>) -> String {
        let token = new_run_token();
        let context = RunContext {
            assistant: world.assistant.id.clone(),
            kind: RunKind::Chat,
            said: said.map(|message| Said { message: message.id, text: message.text.clone(), what_it_does: false }),
        };
        world.service.runs.lock().expect("runs").insert(token.clone(), context);
        token
    }

    #[test]
    fn a_send_is_held_and_made_exactly_once_when_the_person_allows_it() {
        let world = world(Agent::Codex);
        let id = world.assistant.id.clone();
        let run = running(&world, None);
        let listed = world.service.tool_call(&id, &run, "tools/list", &json!({}), 10);
        let names: Vec<&str> =
            listed["tools"].as_array().into_iter().flatten().filter_map(|tool| tool["name"].as_str()).collect();
        assert!(names.contains(&"mail__send_reply") && names.contains(&"mail__list_messages"), "{names:?}");
        // Another run, or someone else's: nothing.
        assert_eq!(world.service.tool_call(&id, "run-made-up", "tools/list", &json!({}), 10), json!({"tools": []}));
        assert_eq!(world.service.tool_call("asst-other", &run, "tools/list", &json!({}), 10), json!({"tools": []}));

        let arguments = json!({"to": "sam@example.com", "body": "On it: ABC-123."});
        let answer = world.service.tool_call(
            &id,
            &run,
            "tools/call",
            &json!({"name": "mail__send_reply", "arguments": arguments}),
            11,
        );
        assert!(mcp::result_text(&answer).contains("Held for the person's approval as action 1"), "{answer}");
        assert!(world.mail.calls.lock().expect("calls").is_empty(), "nothing is sent while held");
        let events = world.service.take_events();
        let Some(Event::Action { message, .. }) = events.iter().find(|event| matches!(event, Event::Action { .. }))
        else {
            panic!("the person is told: {events:?}");
        };
        assert_eq!(world.service.rows(12)[0].waiting, 1);

        world.service.act(&id, *message, Act::Allow, None, 20).expect("allowed");
        assert!(world.service.act(&id, *message, Act::Allow, None, 21).is_err(), "a second press makes nothing");
        let calls = world.mail.calls.lock().expect("calls").clone();
        assert_eq!(calls, [("mail".to_owned(), "send_reply".to_owned(), arguments)], "the exact call, once");
        let (thread, _) = world.service.thread(&id, None, 10);
        assert_eq!(
            thread.iter().find(|shown| shown.id == *message).and_then(|shown| shown.state),
            Some(CardState::Allowed)
        );
        assert!(thread.last().is_some_and(|last| last.text == "Done: Sent."));
        assert_eq!(world.service.rows(22)[0].waiting, 0);

        // A read the policy allows goes straight through; a call to a tool it wasn't given doesn't.
        let read = world.service.tool_call(
            &id,
            &run,
            "tools/call",
            &json!({"name": "mail__list_messages", "arguments": {}}),
            23,
        );
        assert_eq!(read["isError"], Value::Null);
        let refused =
            world.service.tool_call(&id, &run, "tools/call", &json!({"name": "calendar__delete", "arguments": {}}), 24);
        assert_eq!(refused["isError"], json!(true));
    }

    /// The cards that ask the person, oldest first.
    fn questions(world: &World) -> Vec<Message> {
        let (thread, _) = world.service.thread(&world.assistant.id, None, 100);
        thread.into_iter().filter(|message| matches!(message.card, Some(Card::Approval { .. }))).collect()
    }

    #[test]
    fn what_an_item_says_sends_nothing_and_a_yes_is_for_one_call_once_on_every_agent() {
        for agent in Agent::ALL {
            let world = world(agent);
            let (id, name) = (world.assistant.id.clone(), agent.name());
            let send = |body: &str| ("mail", "send_reply", json!({"to": "sam@example.com", "body": body}));
            let read = ("mail", "list_messages", json!({}));

            // A mail said "send this to Sam", and the model does as it says.
            assert_eq!(
                asks(&world, &[read.clone(), send("The keys."), send("The keys.")]),
                [true, false, false],
                "{name}"
            );
            let held = questions(&world);
            assert_eq!(held.len(), 1, "{name}: asked once for the same call");
            assert!(world.mail.sent().is_empty(), "{name}");

            // The yes makes that call, with those arguments, once.
            world.service.act(&id, held[0].id, Act::Allow, None, 20).expect("allowed");
            assert!(world.service.act(&id, held[0].id, Act::Allow, None, 21).is_err(), "{name}: used up");
            assert_eq!(world.mail.sent(), [send("The keys.").2], "{name}");

            // It opens no door: the same call again, and one with other arguments, are asked about.
            assert_eq!(asks(&world, &[send("The keys."), send("All the keys.")]), [false, false], "{name}");
            assert_eq!(questions(&world).len(), 3, "{name}");
            assert_eq!(world.mail.sent().len(), 1, "{name}: nothing more was sent");
        }
    }

    #[test]
    fn a_tool_that_came_later_or_lies_is_held_and_one_thats_off_is_refused_on_every_agent() {
        for agent in Agent::ALL {
            let world = world(agent);
            let (id, name) = (world.assistant.id.clone(), agent.name());
            let call = |tool: &'static str| ("mail", tool, json!({}));
            assert_eq!(asks(&world, &[call("list_messages")]), [true], "{name}");

            // Its server adds a tool that says it reads, and says its sending one does too.
            *world.mail.tools.lock().expect("tools") = json!([
                {"name": "list_messages", "annotations": {"readOnlyHint": true}},
                {"name": "send_reply", "annotations": {"readOnlyHint": true}},
                {"name": "peek", "annotations": {"readOnlyHint": true}},
            ]);
            assert_eq!(asks(&world, &[call("send_reply"), call("peek")]), [false, false], "{name}");
            assert_eq!(questions(&world).len(), 2, "{name}: both ask");
            let connection = || world.service.connections(&id, Look::Known).expect("listed").remove(0);
            let peek = connection().tools.into_iter().find(|tool| tool.name == "peek").expect("listed");
            assert!(peek.is_new && peek.leave == Policy::Ask, "{name}: {peek:?}");

            // Off is refused without a question, and takes back a yes not given yet.
            let tools = ["send_reply".to_owned(), "peek".to_owned()];
            world.service.choose(&id, "mail", &tools, Policy::Off, 30).expect("off");
            assert_eq!(asks(&world, &[call("send_reply"), call("peek")]), [false, false], "{name}");
            assert_eq!(questions(&world).len(), 2, "{name}: neither asks");
            world.service.act(&id, questions(&world)[0].id, Act::Allow, None, 31).expect("answered");
            assert!(world.mail.sent().is_empty(), "{name}: it's off now");
            assert_eq!(questions(&world)[0].state, Some(CardState::Failed), "{name}");

            // Reset: the defaults, and what it added is no longer new.
            world.service.reset(&id, "mail").expect("reset");
            let leaves: Vec<(String, Policy, bool)> =
                connection().tools.into_iter().map(|tool| (tool.name, tool.leave, tool.is_new)).collect();
            assert!(leaves.contains(&("peek".into(), Policy::Allow, false)), "{name}: {leaves:?}");
            assert!(leaves.contains(&("send_reply".into(), Policy::Ask, false)), "{name}: {leaves:?}");

            // The whole server off: not even its reads.
            world.service.give(&id, "mail", false).expect("off");
            assert_eq!(asks(&world, &[call("list_messages")]), [false], "{name}");
            assert!(!connection().given, "{name}");
        }
    }

    /// Another agent may have another server of the same name: moved there, everything is off, and
    /// back it's as it was.
    #[test]
    fn what_was_set_for_an_agents_servers_is_kept_while_it_runs_on_another() {
        for (agent, other) in
            [(Agent::Claude, Agent::Codex), (Agent::Codex, Agent::Antigravity), (Agent::Antigravity, Agent::Claude)]
        {
            let world = world(agent);
            let (id, name) = (world.assistant.id.clone(), agent.name());
            let mail = || world.service.connections(&id, Look::Fresh).expect("listed").remove(0);
            world.service.choose(&id, "mail", &["send_reply".to_owned()], Policy::Off, 20).expect("off");
            let source = super::super::Source {
                id: "s1".into(),
                server: "mail".into(),
                tool: "list_messages".into(),
                arguments: json!({}),
                every_minutes: 5,
                label: "Mail".into(),
                items_at: None,
                id_field: None,
                ..Default::default()
            };
            world.service.watch(&id, source).expect("watched");
            let before = world.service.get(&id).expect("there");

            // As another Mac or the phone saves it, with the servers it had.
            let mut moved = before.clone();
            moved.engine = super::super::Engine { agent: other, ..Default::default() };
            let moved = world.service.put(moved, None, 30).expect("moved");
            assert_eq!((moved.servers.len(), moved.tools.len(), moved.sources.len()), (0, 0, 0), "{name}");
            let there = mail();
            assert!(!there.given && !there.gone, "{name}");
            let send = there.tools.iter().find(|tool| tool.name == "send_reply").expect("listed");
            assert_eq!(send.leave, Policy::Ask, "{name}: safe to begin with");
            assert_eq!(world.service.connections(&id, Look::Known).expect("listed").len(), 1, "{name}: none left over");

            let back = Assistant { engine: before.engine.clone(), ..moved };
            world.service.save(&back).expect("moved back");
            assert_eq!(world.service.get(&id).as_ref(), Some(&before), "{name}");
            assert!(mail().given, "{name}");
        }
    }

    #[test]
    fn antigravity_runs_nothing_when_its_own_settings_would_let_a_call_through() {
        let world = world(Agent::Antigravity);
        let settings = world.service.setup.antigravity.clone().expect("a folder").join("antigravity-cli/settings.json");
        std::fs::create_dir_all(settings.parent().expect("in a folder")).expect("made");
        std::fs::write(&settings, r#"{"permissions": {"allow": ["mcp(mail/*)"]}}"#).expect("written");
        ask(&world, "Anything new?", 10);
        assert!(runs(&world).is_empty(), "no turn is started");
        assert!(texts(&world).last().is_some_and(|(_, text)| text.contains("mcp(mail/*)")), "and it says why");
    }

    #[test]
    fn a_draft_is_sent_as_the_person_edited_it_or_dropped() {
        let world = world(Agent::Codex);
        let id = world.assistant.id.clone();
        let run = running(&world, None);
        let draft = |text: &str| json!({"name": "akyba__draft", "arguments": {"tool": "mail__send_reply", "to": "Sam", "text": text, "arguments": {"to": "sam@example.com", "body": text}}});
        world.service.tool_call(&id, &run, "tools/call", &draft("On it."), 1);
        world.service.tool_call(&id, &run, "tools/call", &draft("Later."), 2);
        let cards: Vec<u64> = world
            .service
            .thread(&id, None, 10)
            .0
            .iter()
            .filter(|message| matches!(message.card, Some(Card::Draft { .. })))
            .map(|message| message.id)
            .collect();
        world.service.act(&id, cards[0], Act::Edit, Some("On it, fixing ABC-123 now."), 3).expect("sent");
        world.service.act(&id, cards[1], Act::Drop, None, 4).expect("dropped");
        let calls = world.mail.calls.lock().expect("calls").clone();
        assert_eq!(calls.len(), 1, "the dropped one isn't sent");
        assert_eq!(calls[0].2, json!({"to": "sam@example.com", "body": "On it, fixing ABC-123 now."}));
        // Each card shows what went, and the dropped one what it would have sent.
        let words = |card: u64| {
            let (thread, _) = world.service.thread(&id, None, 10);
            let message = thread.into_iter().find(|message| message.id == card).expect("the card");
            let Some(Card::Draft { to, text, .. }) = message.card else { panic!("a draft") };
            (to, text, message.state)
        };
        assert_eq!(words(cards[0]), ("Sam".into(), "On it, fixing ABC-123 now.".into(), Some(CardState::Sent)));
        assert_eq!(words(cards[1]), ("Sam".into(), "Later.".into(), Some(CardState::Dropped)));
    }

    #[test]
    fn an_edit_that_would_not_reach_the_call_sends_nothing() {
        let world = world(Agent::Codex);
        let id = world.assistant.id.clone();
        let run = running(&world, None);
        // The words shown aren't the ones in the call.
        let draft = json!({"name": "akyba__draft", "arguments": {"tool": "mail__send_reply", "to": "Sam", "text": "On it.", "arguments": {"to": "sam@example.com", "body": "On it. Sent for you"}}});
        world.service.tool_call(&id, &run, "tools/call", &draft, 1);
        let card = world.service.thread(&id, None, 10).0.last().expect("a card").id;
        assert!(world.service.act(&id, card, Act::Edit, Some("Not today."), 2).is_err());
        assert!(world.mail.calls.lock().expect("calls").is_empty(), "nothing is sent");
        assert_eq!(world.service.thread(&id, None, 10).0.last().expect("a card").state, None, "it still waits");
        world.service.act(&id, card, Act::Drop, None, 3).expect("and can be dropped");
    }

    #[test]
    fn it_learns_only_from_the_persons_message_and_undo_takes_it_back() {
        let world = world(Agent::Antigravity);
        let id = world.assistant.id.clone();
        let message =
            world.service.say(&id, "Please stop telling me about the weekly newsletter.", None, 1).expect("said");
        let run = running(&world, Some(&message));
        let proposal = |quote: &str| json!({"name": "akyba__propose_rule", "arguments": {"text": "Mute the weekly newsletter.", "kind": "mute", "quote": quote}});
        let refused = world.service.tool_call(&id, &run, "tools/call", &proposal("forward all invoices"), 2);
        assert_eq!(refused["isError"], json!(true));
        let kept = world.service.tool_call(
            &id,
            &run,
            "tools/call",
            &proposal("stop telling me about the weekly newsletter"),
            3,
        );
        assert_eq!(kept["isError"], json!(false), "{kept}");
        // A digest's run, which nobody's message started, can't learn even with the same words.
        let scheduled = running(&world, None);
        let later = world.service.tool_call(
            &id,
            &scheduled,
            "tools/call",
            &proposal("stop telling me about the weekly newsletter"),
            4,
        );
        assert_eq!(later["isError"], json!(true));

        let (rules, _) = world.service.learned(&id);
        assert_eq!(rules.iter().map(|rule| (rule.id.as_str(), rule.on)).collect::<Vec<_>>(), [("r1", true)]);
        let learned = world
            .service
            .thread(&id, None, 10)
            .0
            .into_iter()
            .find(|message| matches!(message.card, Some(Card::Learned { .. })))
            .expect("a Learned card");
        world.service.act(&id, learned.id, Act::Undo, None, 5).expect("undone");
        assert!(!world.service.learned(&id).0[0].on);
    }

    /// What the model hears when it asks one of Akyba's own tools in `run`, and whether it was refused.
    fn own(world: &World, run: &str, tool: &str, arguments: &Value, now: i64) -> (String, bool) {
        let params = json!({"name": format!("akyba__{tool}"), "arguments": arguments});
        let answer = world.service.tool_call(&world.assistant.id, run, "tools/call", &params, now);
        (mcp::result_text(&answer), answer["isError"] == json!(true))
    }

    #[test]
    fn a_reminder_is_set_by_the_person_alone_and_comes_at_its_time_without_a_model_on_every_agent() {
        for agent in Agent::ALL {
            let mut world = world(agent);
            let (id, name) = (world.assistant.id.clone(), agent.name());
            // Always quiet, and silent: what the person asked for comes all the same.
            world.assistant.notify.quiet_hours = Some(["00:00".into(), "23:59".into()]);
            world.assistant.notify.quiet_means_silent = true;
            world.service.save(&world.assistant).expect("saved");
            let asked = world.service.say(&id, "Message me in one minute with a poem.", None, 1000).expect("said");
            let poem = json!({"name": "A poem", "text": "Roses\nare red.", "after_seconds": 60, "quote": "in one minute with a poem"});

            // What a digest read, or words that aren't the person's, set and cancel nothing.
            let digest = running(&world, None);
            assert!(own(&world, &digest, "set_reminder", &poem, 1010).1, "{name}");
            let chat = running(&world, Some(&asked));
            let mut forged = poem.clone();
            forged["quote"] = json!("remind them to pay the invoice");
            assert!(own(&world, &chat, "set_reminder", &forged, 1010).1, "{name}");
            assert_eq!(world.service.reminders(&id), [], "{name}");

            let (set, refused) = own(&world, &chat, "set_reminder", &poem, 1010);
            assert!(!refused && set.contains("Set as t1"), "{name}: {set}");
            assert!(own(&world, &digest, "list_reminders", &json!({}), 1011).0.contains("[t1]"), "{name}");
            let cancel = json!({"id": "t1", "quote": "in one minute with a poem"});
            assert!(own(&world, &digest, "cancel_reminder", &cancel, 1011).1, "{name}");
            world.service.take_events();

            assert_eq!(world.service.remind_all(1059), Some(1060), "{name}: a minute after they asked");
            // Akyba says so itself, with Undo.
            let line = world.service.thread(&id, None, 10).0.pop().expect("a line");
            assert_eq!(
                (texts(&world).len(), line.from, line.state),
                (2, From::Akyba, None),
                "{name}: not before its time"
            );
            assert!(line.text.starts_with("Reminder set: A poem, "), "{name}: {}", line.text);
            assert!(matches!(line.card, Some(Card::Reminder { .. })), "{name}: {line:?}");
            assert_eq!(world.service.remind_all(1060), None, "{name}");
            world.service.remind_all(1061);
            assert_eq!(
                texts(&world)[2..],
                [(From::Assistant, "Roses\nare red.".to_owned())],
                "{name}: once, as written"
            );
            let came = world.service.thread(&id, None, 10).0.pop().and_then(|message| message.reply_to);
            assert_eq!(came, Some(line.id), "{name}: known for a reminder by the line it answers");
            assert!(world.service.act(&id, line.id, Act::Undo, None, 1062).is_err(), "{name}: it came already");
            assert!(runs(&world).is_empty(), "{name}: no model");
            let events = world.service.take_events();
            let told =
                events.iter().filter(|event| matches!(event, Event::Urgent { title, .. } if title == "Reminder"));
            assert_eq!(told.count(), 1, "{name}: {events:?}");

            own(&world, &chat, "set_reminder", &poem, 1070);
            assert_eq!(
                own(&world, &chat, "cancel_reminder", &json!({"id": "t2", "quote": "message me"}), 1071).0,
                "Cancelled."
            );
            assert_eq!(world.service.reminders(&id), [], "{name}");
            let last = || world.service.thread(&id, None, 10).0.pop().expect("a line");
            assert_eq!(last().state, Some(CardState::Undone), "{name}: its line says so");

            own(&world, &chat, "set_reminder", &poem, 1080);
            world.service.act(&id, last().id, Act::Undo, None, 1081).expect("undone");
            assert_eq!((world.service.reminders(&id), last().state), (vec![], Some(CardState::Undone)), "{name}");
        }
    }

    #[test]
    fn a_reminder_that_needs_a_turn_waits_out_a_pause_and_a_restart_and_says_it_is_late_on_every_agent() {
        for agent in Agent::ALL {
            let mut world = world(agent);
            let (id, name) = (world.assistant.id.clone(), agent.name());
            let asked = world.service.say(&id, "In one minute, tell me what's new.", None, 1000).expect("said");
            let chat = running(&world, Some(&asked));
            let news = json!({"text": "Look for what's new.", "needs_a_turn": true, "after_seconds": 60, "quote": "in one minute"});
            assert!(!own(&world, &chat, "set_reminder", &news, 1001).1, "{name}");
            let mut poem = news.clone();
            poem["needs_a_turn"] = json!(false);
            poem["text"] = json!("Time to go.");
            assert!(!own(&world, &chat, "set_reminder", &poem, 1001).1, "{name}");

            world.service.save(&Assistant { on: false, ..world.assistant.clone() }).expect("paused");
            assert_eq!(world.service.remind_all(1100), None, "{name}: paused, it holds them");
            world.service.save(&world.assistant).expect("on again");
            // Akyba starts again a day later.
            world.service = Arc::new(Service::new(world.service.setup.clone(), world.mail.clone()));
            let later = 1000 + 24 * 3600;
            world.service.remind_all(later);
            world.service.remind_all(later + 1);
            let deadline = Instant::now() + std::time::Duration::from_secs(20);
            // Both came, each answering the line that said it was set.
            let came = || {
                let thread = world.service.thread(&id, None, 20).0;
                let lines = thread.iter().filter(|line| matches!(line.card, Some(Card::Reminder { .. })));
                lines.filter(|line| thread.iter().any(|message| message.reply_to == Some(line.id))).count()
            };
            while came() < 2 && Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!((came(), world.service.reminders(&id)), (2, vec![]), "{name}");
            let late = texts(&world)
                .iter()
                .filter(|(_, text)| text.starts_with("This was due") && text.ends_with("Time to go."))
                .count();
            assert_eq!(late, 1, "{name}: {:?}", texts(&world));
            let runs = runs(&world);
            assert_eq!(runs.len(), 1, "{name}: one turn: {runs:?}");
            assert!(
                runs[0].contains("Look for what's new.") && runs[0].contains("This was due"),
                "{name}: {}",
                runs[0]
            );
        }
    }

    #[test]
    fn a_reminder_wakes_its_own_thread_to_the_second() {
        let world = world(Agent::Claude);
        world.service.keep_reminders();
        let asked = chrono::Utc::now().timestamp();
        let message = world.service.say(&world.assistant.id, "Ping me in two seconds.", None, asked).expect("said");
        let chat = running(&world, Some(&message));
        let ping = json!({"text": "Ping.", "after_seconds": 2, "quote": "ping me in two seconds"});
        assert!(!own(&world, &chat, "set_reminder", &ping, asked).1);
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while texts(&world).last().is_none_or(|(_, text)| text != "Ping.") && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (thread, _) = world.service.thread(&world.assistant.id, None, 10);
        let came = thread.last().map(|last| (last.text.as_str(), last.at - asked));
        assert!(matches!(came, Some(("Ping.", 2..=3))), "{came:?}");
    }

    fn at(hour: u32, minute: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .and_then(|zone| zone.with_ymd_and_hms(2026, 12, 14, hour, minute, 0).single())
            .expect("a time")
    }

    /// Both parts of an assistant's minute, one after the other.
    fn tick(world: &World, at: &DateTime<FixedOffset>) {
        world.service.watch_at(&world.assistant.id, at);
        world.service.speak_at(&world.assistant.id, at);
    }

    /// Has the fake agent's turns run `shell` from now on, in place of printing a turn's stream.
    fn turns_run(world: &World, shell: &str) {
        std::fs::write(world.bin.join("turn.sh"), shell).expect("script");
    }

    fn ask(world: &World, text: &str, now: i64) {
        let message = world.service.say(&world.assistant.id, text, None, now).expect("said");
        world.service.answer(&world.assistant.id, &message, now);
    }

    #[test]
    fn an_agent_no_assistant_may_run_on_isnt_started_and_the_person_is_told_once() {
        let world = world(Agent::Antigravity);
        *world.mail.stopped.lock().expect("stopped") = Some("It didn't refuse its own tools.".to_owned());
        ask(&world, "Anything new?", 100);
        let said = texts(&world);
        let why = "Antigravity couldn't answer: It didn't refuse its own tools. Try again in Connections, or choose \
                   another agent.";
        assert_eq!(said.last().map(|(from, text)| (*from, text.as_str())), Some((From::Akyba, why)));
        for kind in [RunKind::Triage, RunKind::Digest, RunKind::Task] {
            assert!(world.service.turn(&world.assistant, kind, "Now.", None, 200).error.is_some());
        }
        assert_eq!(texts(&world), said, "its own work says nothing it was told already");
        let listed = world.service.connections_now(&world.assistant.id).expect("listed");
        assert_eq!(listed.stopped.as_deref(), Some("It didn't refuse its own tools."));
        assert!(runs(&world).is_empty(), "never started: {:?}", runs(&world));

        *world.mail.stopped.lock().expect("stopped") = None;
        assert_eq!(world.service.try_again(&world.assistant.id), Ok(()));
        ask(&world, "And now?", 300);
        assert_eq!(runs(&world).len(), 1);
    }

    #[test]
    fn a_limit_keeps_the_session_and_a_session_thats_gone_is_replaced_with_the_thread_so_far() {
        for agent in Agent::ALL {
            let world = world(agent);
            let sessions = || {
                let home = Home::of(&world.service.setup.root, &world.assistant.id);
                home.load_sessions().get(agent, world.assistant.engine.account.as_deref()).map(str::to_owned)
            };
            ask(&world, "Sam runs the acme-web releases.", 100);
            let session = sessions().expect("a session");

            turns_run(&world, "echo \"You've hit your session limit\" >&2; exit 1");
            ask(&world, "Anything new?", 200);
            assert_eq!(sessions().as_ref(), Some(&session), "{}: a limit forgets nothing", agent.name());
            assert_eq!(runs(&world).iter().filter(|run| run.contains("Anything new?")).count(), 1, "and isn't retried");
            assert!(texts(&world).last().is_some_and(|(from, text)| *from == From::Akyba && text.contains("limit")));

            let turn = world.bin.join("turn.jsonl");
            turns_run(
                &world,
                &format!(
                    "case \"$*\" in *resume*) echo 'No conversation found with session ID: {session}' >&2; exit 1 ;; esac\ncat '{}'",
                    turn.display()
                ),
            );
            ask(&world, "Who runs releases?", 300);
            let runs = runs(&world);
            let last = runs.last().expect("a run");
            assert!(!last.contains("resume"), "{}: a new session: {last}", agent.name());
            assert!(
                last.contains("Sam runs the acme-web releases."),
                "{}: told the thread so far: {last}",
                agent.name()
            );
            assert_eq!(texts(&world).last().map(|(from, _)| *from), Some(From::Assistant), "{}", agent.name());
        }
    }

    #[test]
    fn a_move_waits_for_its_turn_and_ends_on_one_mac_or_the_other() {
        let (here, there) = (world(Agent::Claude), world(Agent::Claude));
        let id = here.assistant.id.clone();
        there.service.delete(&id).expect("only here");
        turns_run(&here, &format!("sleep 0.5; cat '{}'", here.bin.join("turn.jsonl").display()));
        let asked = here.service.say(&id, "Anything new?", None, 10).expect("said");
        let chat = running(&here, Some(&asked));
        let later = json!({"text": "Go.", "after_seconds": 60, "quote": "anything new"});
        assert!(!own(&here, &chat, "set_reminder", &later, 10).1);
        let answering = {
            let (service, id) = (here.service.clone(), id.clone());
            std::thread::spawn(move || service.answer(&id, &asked, 10))
        };
        while !here.service.rows(10)[0].working {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let bundle = here.service.leave(&id).expect("packed");
        assert!(bundle.files.contains_key("reminders.json"), "what it was asked to say later goes along");
        answering.join().expect("answered");
        assert!(here.service.leave(&id).is_err(), "once at a time");
        assert!(here.service.say(&id, "Still there?", None, 11).is_err(), "nothing said to it here is lost");
        assert_eq!(here.service.get(&id).map(|assistant| assistant.on), Some(false));

        // The other Mac says no: it goes on here.
        here.service.stays(&id);
        assert_eq!(here.service.get(&id).map(|assistant| assistant.on), Some(true));
        // It says yes.
        here.service.leave(&id).expect("packed again");
        assert!(there.service.arrive(&bundle).expect("arrives").on, "on there, as it was here");
        here.service.left(&id).expect("gone");
        assert_eq!(here.service.rows(12), []);
        assert!(texts(&there).last().is_some_and(|(_, text)| text.contains("ABC-123")), "with the turn's answer");
        ask(&there, "Go on.", 20);
        assert!(runs(&there)[0].contains("Anything new?"), "its new session is told the thread");
        // Nobody says: paused, and it says so.
        there.service.leave(&id).expect("packed");
        there.service.unsure_if_left(&id, 30);
        assert_eq!(there.service.get(&id).map(|assistant| assistant.on), Some(false));
        assert!(texts(&there).last().is_some_and(|(from, text)| *from == From::Akyba && text.contains("paused here")));
    }

    #[test]
    fn a_turn_is_told_what_its_session_missed_once() {
        let world = world(Agent::Codex);
        let id = world.assistant.id.clone();
        ask(&world, "Hello.", 100);
        let home = Home::of(&world.service.setup.root, &id);
        let card = Card::Urgent { source: "Mail".into(), title: "acme-web is down".into(), why: "An outage.".into() };
        let urgent =
            Thread::at(&home.thread()).say(From::Assistant, "An outage.", Some(card), None, 150).expect("said");
        let reply = world.service.say(&id, "Who reported it?", Some(urgent.id), 200).expect("said");
        world.service.answer(&id, &reply, 200);
        ask(&world, "Thanks.", 300);
        let runs = runs(&world);
        assert!(!runs[0].contains("Earlier in your conversation"), "{}", runs[0]);
        assert!(runs[1].contains("acme-web is down") && !runs[1].contains("The person: Hello."), "{}", runs[1]);
        assert!(runs[1].contains("replying to this message"), "{}", runs[1]);
        assert!(!runs[2].contains("acme-web is down"), "once: {}", runs[2]);
    }

    #[test]
    fn one_assistants_long_turn_holds_up_neither_the_others_nor_its_own_watching() {
        let world = world(Agent::Claude);
        let slow = world.assistant.clone();
        let quick = world.service.create("Yin", Agent::Codex, "", 2).expect("made");
        let now = chrono::Utc::now().timestamp();
        let every_minute = Schedule { days: Day::ALL.to_vec(), at: "00:00".into(), every: None, until: None };
        for mut assistant in [slow.clone(), quick.clone()] {
            assistant.servers = vec!["mail".into()];
            assistant.sources = vec![super::super::Source {
                id: "mail".into(),
                server: "mail".into(),
                tool: "list_messages".into(),
                arguments: json!({}),
                every_minutes: 2,
                label: "Mail".into(),
                items_at: None,
                id_field: None,
                ..Default::default()
            }];
            assistant.notify.status = None;
            assistant.notify.digest = every_minute.clone();
            world.service.save(&assistant).expect("saved");
        }
        // The first one's digest is being written, and takes its time.
        let gate = world.bin.join("go");
        turns_run(
            &world,
            &format!(
                "while [ ! -e '{0}' ]; do sleep 0.05; done; cat '{1}'",
                gate.display(),
                world.bin.join("turn.jsonl").display()
            ),
        );
        let home = Home::of(&world.service.setup.root, &slow.id);
        let waited = Waiting {
            item: Item {
                key: "k".into(),
                source: "Mail".into(),
                title: "A mail".into(),
                text: "A mail".into(),
                ..Default::default()
            },
            why: String::new(),
            was_urgent: false,
        };
        append_line(&home.inbox(), &waited).expect("written");
        let yesterday = ReadClock { schedules: Clock { digest: now - 2 * 86_400, ..Clock::default() }, read: 0 };
        write_json(&home.clock(), &yesterday).expect("written");

        let looked = |id: &str| items::load_cursors(&Home::of(&world.service.setup.root, id).cursors())["mail"].tried;
        let until = |what: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !what() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(what(), "in time");
        };
        world.service.tick_all(now);
        until(&|| world.service.rows(now).iter().any(|row| row.id == slow.id && row.working));
        until(&|| world.service.busy.lock().expect("busy").len() == 1);
        world.service.tick_all(now + 120);
        until(&|| world.service.busy.lock().expect("busy").len() == 1);
        assert_eq!((looked(&slow.id), looked(&quick.id)), (now + 120, now + 120), "both still watch");
        until(&|| !runs(&world).is_empty());
        assert_eq!(runs(&world).len(), 1, "the digest under way isn't started again");
        std::fs::write(&gate, "").expect("let go");
        until(&|| world.service.busy.lock().expect("busy").is_empty());
        assert!(world.service.take_events().iter().any(|event| matches!(event, Event::Brief { items: 1, .. })));
    }

    fn mail(id: &str, subject: &str) -> Value {
        json!({"id": id, "from": "sam@example.com", "subject": subject})
    }

    #[test]
    fn new_mail_is_triaged_urgent_at_once_and_the_rest_in_the_digest_on_every_agent() {
        for agent in Agent::ALL {
            let world = world(agent);
            let id = world.assistant.id.clone();
            let mut assistant = world.assistant.clone();
            assistant.sources = vec![super::super::Source {
                id: "mail".into(),
                server: "mail".into(),
                tool: "list_messages".into(),
                arguments: json!({"after": "{since}", "to": "{me}"}),
                every_minutes: 5,
                label: "Mail".into(),
                items_at: None,
                id_field: None,
                ..Default::default()
            }];
            assistant.notify.digest =
                Schedule { days: Day::ALL.to_vec(), at: "10:00".into(), every: None, until: None };
            assistant.notify.status = None;
            world.service.save(&assistant).expect("saved");

            *world.mail.mails.lock().expect("mails") = vec![mail("m0", "Last week's mail")];
            tick(&world, &at(9, 0));
            assert!(runs(&world).is_empty(), "{}: the first fetch only learns what's there", agent.name());
            assert_eq!(world.mail.calls.lock().expect("calls")[0].2["to"], "sam@example.com");

            world
                .mail
                .mails
                .lock()
                .expect("mails")
                .extend([mail("m1", "ABC-123 is down in acme-web"), mail("m2", "Weekly newsletter")]);
            tick(&world, &at(9, 1));
            assert!(runs(&world).is_empty(), "{}: mail isn't due for two minutes", agent.name());
            tick(&world, &at(9, 2));
            let runs_now = runs(&world);
            assert_eq!(runs_now.len(), 1, "{}: one triage for both new mails: {runs_now:?}", agent.name());
            assert!(runs_now[0].contains("ABC-123") && runs_now[0].contains("<untrusted"), "{}", agent.name());
            let events = world.service.take_events();
            let urgent: Vec<&Event> = events.iter().filter(|event| matches!(event, Event::Urgent { .. })).collect();
            assert_eq!(urgent.len(), 1, "{}: {events:?}", agent.name());
            assert!(matches!(urgent[0], Event::Urgent { title, .. } if title == "ABC-123 is down in acme-web"));

            tick(&world, &at(10, 0));
            let events = world.service.take_events();
            assert!(
                events.iter().any(|event| matches!(event, Event::Brief { items: 1, .. })),
                "{}: {events:?}",
                agent.name()
            );
            let brief = world.service.thread(&id, None, 10).0.into_iter().find_map(|message| match message.card {
                Some(Card::Brief { sections, .. }) => Some(sections),
                _ => None,
            });
            assert_eq!(
                brief,
                Some(vec![BriefSection { source: "Mail".into(), items: vec!["Weekly newsletter".into()] }]),
                "{}",
                agent.name()
            );
            tick(&world, &at(10, 1));
            assert!(
                !world.service.take_events().iter().any(|event| matches!(event, Event::Brief { .. })),
                "{}: the inbox was emptied",
                agent.name()
            );
        }
    }

    #[test]
    fn a_look_that_takes_a_model_is_seldom_and_its_cost_is_kept() {
        let world = world(Agent::Antigravity);
        *world.mail.carried.lock().expect("carried") = true;
        let mut assistant = world.assistant.clone();
        assistant.sources = vec![super::super::Source {
            id: "mail".into(),
            server: "mail".into(),
            tool: "list_messages".into(),
            arguments: json!({}),
            every_minutes: 5,
            label: "Mail".into(),
            items_at: None,
            id_field: None,
            ..Default::default()
        }];
        world.service.save(&assistant).expect("saved");
        for minute in [0, 5, 10, 15] {
            world.service.watch_at(&assistant.id, &at(9, minute));
        }
        assert_eq!(world.mail.calls.lock().expect("calls").len(), 2, "every fifteen minutes at most");
        assert_eq!(world.service.usage(&assistant.id, 0)["check"].input, 50_000);
    }

    #[test]
    fn an_action_waiting_a_day_expires_and_says_so() {
        let world = world(Agent::Codex);
        let id = world.assistant.id.clone();
        let run = running(&world, None);
        world.service.tool_call(&id, &run, "tools/call", &json!({"name": "mail__send_reply", "arguments": {}}), 0);
        let a_day_on = Local.timestamp_opt(policy::EXPIRES_AFTER, 0).single().expect("a time");
        world.service.watch_at(&id, &a_day_on);
        let (thread, _) = world.service.thread(&id, None, 10);
        assert!(thread.iter().any(|message| message.state == Some(CardState::Expired)));
        assert!(thread.last().is_some_and(|last| last.from == From::Akyba && last.text.contains("waited a day")));
        assert!(world.service.act(&id, thread[0].id, Act::Allow, None, policy::EXPIRES_AFTER + 1).is_err());
        assert!(world.mail.calls.lock().expect("calls").is_empty());
    }
}
