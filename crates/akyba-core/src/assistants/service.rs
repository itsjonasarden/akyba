//! Assistants as the app uses them: one [`Service`] holds every assistant on this Mac, runs what
//! is due on each minute's tick (fetch, triage, the digest, the status, tasks), answers the
//! person's messages and card buttons, and answers the gateway's calls from the runs it started.
//! Every method blocks on files, agents or servers: the app calls them off the main thread, and
//! drains [`Service::take_events`] for what to notify.
//!
//! Locks: a turn holds its assistant's session lock for as long as it runs, so two turns never
//! resume one session at once; changes to files hold a short file lock, which the gateway's calls
//! take too while a turn waits on them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::engine::{self, Gateway, Request, RunKind, RunResult};
use super::frame::{self, Parts, Verdict};
use super::gateway::{self, Own, Route, RunContext};
use super::home::{self, Home, append_line, read_json, read_lines, write_json};
use super::items::{self, Item};
use super::learning::{self, Change, Fact, Rule, Said};
use super::log::{self, Record};
use super::mcp::{self, Upstream};
use super::policy::{self, ActionKind, ActionState, Tool};
use super::schedule::{self, Clock, Due};
use super::thread::{BriefSection, Card, CardState, From, Message, Thread};
use super::{Assistant, watch};
use crate::agents::{Agent, accounts};

/// Where things are, for every assistant.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The assistants' folder (`home::root`).
    pub root: PathBuf,
    /// Akyba's accounts folder, where an account's agent home is.
    pub accounts: PathBuf,
    /// The login `PATH`, for agents and servers.
    pub path_env: String,
    /// Akyba's MCP server and the socket its calls come back on; without them, turns have no tools.
    pub gateway: Option<(PathBuf, PathBuf)>,
    /// Who the person is, for sources' `{me}`.
    pub me: String,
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

/// Every assistant on this Mac.
pub struct Service {
    setup: Setup,
    upstream: Arc<dyn Upstream>,
    runs: Mutex<HashMap<String, RunContext>>,
    working: Mutex<HashSet<String>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    files: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    events: Mutex<Vec<Event>>,
    antigravity_ready: Mutex<bool>,
}

fn lock(map: &Mutex<HashMap<String, Arc<Mutex<()>>>>, id: &str) -> Arc<Mutex<()>> {
    map.lock().expect("a lock table isn't poisoned").entry(id.to_owned()).or_default().clone()
}

/// A run's token: the gateway answers only the runs it knows by theirs.
fn new_run_token() -> String {
    format!("run-{}", engine::new_session_id())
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

impl Service {
    #[must_use]
    pub fn new(setup: Setup, upstream: Arc<dyn Upstream>) -> Self {
        Self {
            setup,
            upstream,
            runs: Mutex::new(HashMap::new()),
            working: Mutex::new(HashSet::new()),
            sessions: Mutex::new(HashMap::new()),
            files: Mutex::new(HashMap::new()),
            events: Mutex::new(Vec::new()),
            antigravity_ready: Mutex::new(false),
        }
    }

    fn home(&self, id: &str) -> Home {
        Home::of(&self.setup.root, id)
    }

    fn emit(&self, event: Event) {
        self.events.lock().expect("events aren't poisoned").push(event);
    }

    /// Runs `change` with the assistant's file lock held.
    fn with_files<T>(&self, id: &str, change: impl FnOnce(&Home) -> T) -> T {
        let file = lock(&self.files, id);
        let _held = file.lock().expect("a file lock isn't poisoned");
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
        self.home(id).load()
    }

    /// Every assistant as the list shows it.
    #[must_use]
    pub fn rows(&self, now: i64) -> Vec<Row> {
        let working = self.working.lock().expect("not poisoned").clone();
        self.list()
            .into_iter()
            .map(|assistant| {
                let home = self.home(&assistant.id);
                let clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
                let messages = Thread::at(&home.thread()).messages();
                let unread =
                    messages.iter().filter(|message| message.from != From::You && message.id > clock.read).count();
                let waiting = policy::load_actions(&home.actions())
                    .iter()
                    .filter(|action| action.state == ActionState::Waiting)
                    .count();
                let cursors = items::load_cursors(&home.cursors());
                let next_digest = Local
                    .timestamp_opt(now, 0)
                    .single()
                    .and_then(|now| assistant.notify.digest.next(&now))
                    .map(|at| at.timestamp());
                Row {
                    working: working.contains(&assistant.id),
                    unread,
                    waiting,
                    checked: cursors.values().map(|cursor| cursor.tried).filter(|tried| *tried > 0).max(),
                    problem: cursors.values().find_map(|cursor| cursor.error.clone()),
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

    /// Saves an assistant's settings, as the person changed them.
    ///
    /// # Errors
    /// When there's no such assistant, or it can't be written.
    pub fn save(&self, assistant: &Assistant) -> std::io::Result<()> {
        self.with_files(&assistant.id, |home| {
            if !home.settings().exists() {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such assistant"));
            }
            home.save(assistant)
        })
    }

    /// # Errors
    /// When it can't be removed.
    pub fn delete(&self, id: &str) -> std::io::Result<()> {
        home::delete(&self.setup.root, id)
    }

    #[must_use]
    pub fn instructions(&self, id: &str) -> String {
        self.home(id).load_instructions()
    }

    /// # Errors
    /// When it can't be written.
    pub fn set_instructions(&self, id: &str, text: &str) -> std::io::Result<()> {
        self.with_files(id, |home| home.save_instructions(text))
    }

    /// A page of an assistant's thread, newest last, and whether older messages remain.
    #[must_use]
    pub fn thread(&self, id: &str, before: Option<u64>, most: usize) -> (Vec<Message>, bool) {
        Thread::at(&self.home(id).thread()).page(before, most)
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
        })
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
        self.with_files(id, |home| learning::change(&home.rules(), &home.memory(), rule, change))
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
        self.with_files(id, |home| {
            let message = Thread::at(&home.thread()).say(From::You, text.trim(), None, reply_to, now)?;
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            clock.read = clock.read.max(message.id);
            write_json(&home.clock(), &clock)?;
            Ok(message)
        })
    }

    /// Answers the person's message with a turn, which may learn from its words.
    pub fn answer(&self, id: &str, message: &Message, now: i64) {
        let Some(assistant) = self.get(id) else { return };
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
        let said = Said { message: message.id, text: message.text.clone() };
        let result = self.turn(&assistant, RunKind::Chat, &frame::chat_prompt(&since, &message.text), Some(&said), now);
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
                (Some(error), _) => {
                    let words = format!("{} couldn't answer: {error}", assistant.engine.agent.name());
                    thread.say(From::Akyba, &words, card, reply_to, now).ok()
                }
            }
        })?;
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

    /// The agent's home for an assistant's account: its variable and folder, when not the main one.
    fn account(&self, assistant: &Assistant) -> Option<(&'static str, PathBuf)> {
        let id = assistant.engine.account.as_deref().filter(|id| *id != accounts::MAIN)?;
        let variable = accounts::variable(assistant.engine.agent)?;
        let account = accounts::Account {
            id: id.to_owned(),
            agent: assistant.engine.agent,
            name: String::new(),
            share_settings: true,
        };
        Some((variable, accounts::folder(&self.setup.accounts, &account)))
    }

    /// Runs one turn of `kind` for `assistant`, and keeps its session, its log line and its run's
    /// gateway context. Triage has no session and no tools.
    fn turn(&self, assistant: &Assistant, kind: RunKind, prompt: &str, said: Option<&Said>, now: i64) -> RunResult {
        let home = self.home(&assistant.id);
        let session_lock = lock(&self.sessions, &assistant.id);
        let _session = kind.is_turn().then(|| session_lock.lock().expect("a session lock isn't poisoned"));
        if kind.is_turn() {
            self.working.lock().expect("not poisoned").insert(assistant.id.clone());
            self.emit(Event::Working { assistant: assistant.id.clone(), on: true });
        }
        let frame_text = frame::frame(&Parts {
            name: &assistant.name,
            instructions: &home.load_instructions(),
            rules: &learning::load_rules(&home.rules()),
            facts: &learning::load_memory(&home.memory()),
            now: &Local
                .timestamp_opt(now, 0)
                .single()
                .map(|at| at.format("%a %-d %b %Y %H:%M").to_string())
                .unwrap_or_default(),
            can_learn: said.is_some(),
        });
        let agent = assistant.engine.agent;
        let model =
            if kind.is_turn() { assistant.engine.model.as_deref() } else { assistant.engine.triage_model.as_deref() };
        let account = self.account(assistant);
        let account_id = assistant.engine.account.as_deref();
        let schema = (!kind.is_turn()).then(frame::triage_schema);
        let mut result = RunResult::default();
        // A session the agent no longer has (deleted, or on another account) is replaced once by a
        // new one: the thread goes on, and rules and memory come with the frame.
        for attempt in 0..2 {
            let mut sessions = home.load_sessions();
            let resumed = if kind.is_turn() { sessions.get(agent, account_id).map(str::to_owned) } else { None };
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
                prompt,
                frame: &frame_text,
                schema: schema.as_ref(),
                session: resumed.as_deref(),
                new_session: fresh.as_deref(),
                work: &home.work(),
                account: account.as_ref().map(|(variable, folder)| (*variable, folder.as_path())),
                gateway: gateway.as_ref(),
            };
            let mut invocation = engine::invocation(&request);
            if let Some(gateway) = &gateway {
                self.prepare_gateway(
                    agent,
                    account.as_ref().map(|(_, folder)| folder.as_path()),
                    &gateway.program,
                    &mut invocation,
                );
            }
            result = super::runner::run(agent, &invocation, &self.setup.path_env, kind.timeout());
            self.runs.lock().expect("not poisoned").remove(&token);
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
            if kind.is_turn() {
                // The id Akyba gave a new session is the one it has; else the one the agent says.
                match (&result.error, fresh.clone().or_else(|| result.session.clone())) {
                    (None, Some(session)) => {
                        sessions.set(agent, account_id, &session);
                        let _ = home.save_sessions(&sessions);
                    }
                    (Some(_), _) if resumed.is_some() && attempt == 0 => {
                        sessions.forget(agent, account_id);
                        let _ = home.save_sessions(&sessions);
                        continue;
                    }
                    _ => {}
                }
            }
            break;
        }
        if kind.is_turn() {
            self.working.lock().expect("not poisoned").remove(&assistant.id);
            self.emit(Event::Working { assistant: assistant.id.clone(), on: false });
        }
        result
    }

    /// What a turn's agent needs to reach the gateway beyond its command: Codex's profile in its
    /// home, Antigravity's entry in its own list.
    fn prepare_gateway(
        &self,
        agent: Agent,
        account_home: Option<&Path>,
        program: &Path,
        invocation: &mut engine::Invocation,
    ) {
        match agent {
            Agent::Claude => {}
            Agent::Codex => {
                if let Some(codex_home) = account_home.map(Path::to_owned).or_else(|| Agent::Codex.home()) {
                    let profile = codex_home.join(format!("{}.config.toml", engine::CODEX_PROFILE));
                    invocation.files.push((profile, engine::codex_profile(program)));
                }
            }
            Agent::Antigravity => {
                let mut ready = self.antigravity_ready.lock().expect("not poisoned");
                if !*ready {
                    *ready = std::process::Command::new("agy")
                        .args(engine::antigravity_server_args(program))
                        .env("PATH", &self.setup.path_env)
                        .output()
                        .is_ok_and(|output| output.status.success());
                }
            }
        }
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
        let servers: Vec<(String, Vec<Tool>)> = settings
            .servers
            .iter()
            .filter_map(|server| Some((server.clone(), self.upstream.tools(server).ok()?)))
            .collect();
        if method == "tools/list" {
            return gateway::listing(&servers, &settings.tools, &context);
        }
        let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let route = gateway::route(name, arguments.clone(), &servers, &settings.tools, &context);
        let outcome = match &route {
            Route::Forward { .. } => "forwarded",
            Route::Hold { .. } => "held",
            Route::Refuse(_) => "refused",
            Route::Own(_) => "akyba",
        };
        let _ = append_line(
            &self.home(assistant).calls(),
            &CallLine { at: now, run, tool: name, arguments: &arguments, outcome },
        );
        match route {
            Route::Refuse(why) => gateway::said(&why, true),
            Route::Forward { server, tool, arguments } => {
                self.upstream.call(&server, &tool, arguments).unwrap_or_else(|error| gateway::said(&error, true))
            }
            Route::Hold { server, tool, arguments, read_only } => {
                let card = Card::Approval {
                    action: 0,
                    server: server.clone(),
                    tool: tool.clone(),
                    arguments: arguments.clone(),
                    read_only,
                };
                let text = format!("May I use {tool} on {server}?");
                match self.hold(&settings, ActionKind::Approval, (&server, &tool, arguments), &text, card, now) {
                    Some(action) => gateway::held(action),
                    None => gateway::said("Couldn't hold the call.", true),
                }
            }
            Route::Own(own) => self.own(&settings, &context, own, now),
        }
    }

    /// Keeps a call for the person, with its card (its action filled in) in the thread.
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
        let held = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let action = policy::hold(&mut actions, kind, server, tool, arguments, now);
            policy::save_actions(&home.actions(), &actions).ok()?;
            let card = match card {
                Card::Approval { server, tool, arguments, read_only, .. } => {
                    Card::Approval { action: action.id, server, tool, arguments, read_only }
                }
                Card::Draft { to, text, .. } => Card::Draft { action: action.id, to, text },
                other => other,
            };
            let message = Thread::at(&home.thread()).say(From::Assistant, text, Some(card), None, now).ok()?;
            Some((action.id, message.id))
        });
        let (action, message) = held?;
        self.emit(Event::Action {
            assistant: assistant.id.clone(),
            name: assistant.name.clone(),
            title: text.to_owned(),
            message,
        });
        Some(action)
    }

    fn own(&self, assistant: &Assistant, context: &RunContext, own: Own, now: i64) -> Value {
        match own {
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
        match (shown, act) {
            (Card::Learned { rule, .. }, Act::Undo) => {
                self.change_learned(id, &rule, &Change::Off).map_err(io)?;
                thread.mark(card, CardState::Undone, now).map_err(io)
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
            (_, Act::Later) => thread.mark(card, CardState::Later, now).map_err(io),
            _ => Err("That button isn't on this card.".to_owned()),
        }
    }

    /// Makes a held call exactly as recorded (after the person's edit, if any), once.
    fn make(&self, assistant: &Assistant, card: u64, action: u64, edit: Option<&str>, now: i64) -> Result<(), String> {
        let held = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            let found = actions.iter_mut().find(|found| found.id == action).ok_or("That action is gone.")?;
            if found.state != ActionState::Waiting {
                return Err("That action was already answered.".to_owned());
            }
            if let Some(edit) = edit {
                let old = match Thread::at(&home.thread())
                    .messages()
                    .into_iter()
                    .find(|message| message.id == card)
                    .and_then(|message| message.card)
                {
                    Some(Card::Draft { text, .. }) => text,
                    _ => String::new(),
                };
                found.arguments = edited(&found.arguments, &old, edit);
            }
            // Marked before the call, so a second press while it runs can't make it twice.
            found.state = ActionState::Done;
            let held = found.clone();
            policy::save_actions(&home.actions(), &actions).map_err(|error| error.to_string())?;
            Ok(held)
        })?;
        let answer = self.upstream.call(&held.server, &held.tool, held.arguments.clone());
        let done = if held.kind == ActionKind::Draft { CardState::Sent } else { CardState::Allowed };
        let (state, card_state, words) = match &answer {
            Ok(result) if !mcp::is_error(result) => {
                (ActionState::Done, done, format!("Done: {}", first_line(&mcp::result_text(result))))
            }
            Ok(result) => (
                ActionState::Failed,
                CardState::Failed,
                format!("{} failed: {}", held.tool, first_line(&mcp::result_text(result))),
            ),
            Err(error) => (ActionState::Failed, CardState::Failed, format!("{} failed: {error}", held.tool)),
        };
        let said = self.with_files(&assistant.id, |home| {
            let mut actions = policy::load_actions(&home.actions());
            if let Some(found) = actions.iter_mut().find(|found| found.id == action) {
                found.state = state;
                found.result = Some(words.clone());
            }
            policy::save_actions(&home.actions(), &actions).map_err(|error| error.to_string())?;
            let thread = Thread::at(&home.thread());
            thread.mark(card, card_state, now).map_err(|error| error.to_string())?;
            thread.say(From::Akyba, &words, None, Some(card), now).map_err(|error| error.to_string())
        })?;
        self.emit(Event::Said { assistant: assistant.id.clone(), message: said.id });
        Ok(())
    }

    /// Every assistant's minute: see [`Service::tick`].
    pub fn tick_all(&self, now: i64) {
        for assistant in self.list() {
            self.tick(&assistant.id, now);
        }
    }

    /// One assistant's minute at `now`, on this Mac's clock: see [`Service::tick_at`].
    pub fn tick(&self, id: &str, now: i64) {
        if let Some(at) = Local.timestamp_opt(now, 0).single() {
            self.tick_at(id, &at);
        }
    }

    /// One assistant's minute: actions that waited a day expire; then, when it's on, its due sources
    /// are fetched, what's new is triaged, and the digest, the status and its tasks run when due.
    pub fn tick_at<Tz: TimeZone>(&self, id: &str, at: &DateTime<Tz>) {
        let now = at.timestamp();
        let Some(assistant) = self.get(id) else { return };
        self.expire(&assistant, now);
        if !assistant.on {
            return;
        }
        self.fetch(&assistant, now);
        self.triage(&assistant, at);
        let (digest, status, tasks) = self.with_files(id, |home| {
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            let digest = schedule::digest(&assistant.notify.digest, &mut clock.schedules.digest, at);
            let status = assistant
                .notify
                .status
                .as_ref()
                .map_or(Due::Nothing, |status| schedule::once(status, &mut clock.schedules.status, at));
            let tasks: Vec<(super::Task, Due)> = assistant
                .tasks
                .iter()
                .filter(|task| task.on)
                .map(|task| {
                    let last = clock.schedules.tasks.entry(task.id.clone()).or_insert(0);
                    (task.clone(), schedule::once(&task.schedule, last, at))
                })
                .collect();
            let _ = write_json(&home.clock(), &clock);
            (digest, status, tasks)
        });
        let quiet = schedule::is_quiet(assistant.notify.quiet_hours.as_ref(), at);
        if matches!(digest, Due::Run(_)) && !quiet {
            self.digest(&assistant, now);
        }
        match status {
            Due::Run(_) if !quiet => {
                let result = self.turn(&assistant, RunKind::Status, frame::status_prompt(), None, now);
                self.post_answer(&assistant, &result, None, None, now);
            }
            Due::Skipped(time) => self.note(
                &assistant,
                &format!("I skipped the status due at {}: the Mac wasn't awake then.", clock_label(time)),
                now,
            ),
            _ => {}
        }
        for (task, due) in tasks {
            match due {
                Due::Run(_) => {
                    let result =
                        self.turn(&assistant, RunKind::Task, &frame::task_prompt(&task.name, &task.prompt), None, now);
                    self.post_answer(&assistant, &result, None, None, now);
                }
                Due::Skipped(time) => {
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
                &format!("{} on {} waited a day unanswered, so it wasn't made.", action.tool, action.server),
                now,
            );
        }
    }

    /// Fetches the due sources, without a model, and queues what's new for triage.
    fn fetch(&self, assistant: &Assistant, now: i64) {
        let home = self.home(&assistant.id);
        let mut cursors = items::load_cursors(&home.cursors());
        let due: Vec<super::Source> = watch::due(&assistant.sources, &cursors, now).into_iter().cloned().collect();
        if due.is_empty() {
            return;
        }
        let mut fresh = Vec::new();
        for source in due {
            let cursor = cursors.entry(source.id.clone()).or_default();
            let allowed = self.upstream.tools(&source.server).map(|tools| {
                tools.iter().any(|tool| {
                    tool.name == source.tool && policy::may_watch_with(&assistant.tools, &source.server, tool)
                })
            });
            match allowed {
                Ok(true) => {}
                Ok(false) => {
                    cursor.failed(&format!("{} isn't a read tool it may watch with.", source.tool), now);
                    continue;
                }
                Err(error) => {
                    cursor.failed(&error, now);
                    continue;
                }
            }
            let since = if cursor.fetched == 0 { now - 86_400 } else { cursor.fetched };
            match self.upstream.call(
                &source.server,
                &source.tool,
                items::fill(&source.arguments, since, &self.setup.me),
            ) {
                Ok(result) if !mcp::is_error(&result) => {
                    let found =
                        items::split(&result, &source.label, source.items_at.as_deref(), source.id_field.as_deref());
                    fresh.extend(cursor.fresh(found, now));
                }
                Ok(result) => cursor.failed(&first_line(&mcp::result_text(&result)), now),
                Err(error) => cursor.failed(&error, now),
            }
        }
        self.with_files(&assistant.id, |home| {
            let _ = items::save_cursors(&home.cursors(), &cursors);
            for item in fresh {
                let _ = append_line(&home.pending(), &item);
            }
        });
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
        let home = self.home(&assistant.id);
        let rules = learning::load_rules(&home.rules());
        let result = self.turn(assistant, RunKind::Triage, &frame::triage_prompt(&batch), None, now);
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

    /// The digest: one turn over what waited, with its Brief card; nothing when nothing waited.
    fn digest(&self, assistant: &Assistant, now: i64) {
        let (waiting, muted) = self.with_files(&assistant.id, |home| {
            let clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            (read_lines::<Waiting>(&home.inbox()), clock.schedules.muted)
        });
        if waiting.is_empty() {
            return;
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
        // A digest whose turn failed still brings its items, in a plain card.
        let result = if result.error.is_some() {
            RunResult { text: "Here's what came in.".to_owned(), error: None, ..result }
        } else {
            result
        };
        let Some(message) = self.post_answer(assistant, &result, Some(Card::Brief { sections, muted }), None, now)
        else {
            return;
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::routines::{Day, Schedule};
    use chrono::FixedOffset;

    /// A made-up mail server: what it lists, and every call made to it.
    #[derive(Default)]
    struct FakeMail {
        mails: Mutex<Vec<Value>>,
        calls: Mutex<Vec<(String, String, Value)>>,
    }

    impl Upstream for FakeMail {
        fn tools(&self, server: &str) -> Result<Vec<Tool>, String> {
            if server != "mail" {
                return Err("no such server".to_owned());
            }
            Ok(vec![
                Tool::from_listing(&json!({"name": "list_messages", "annotations": {"readOnlyHint": true}}))
                    .expect("tool"),
                Tool::from_listing(&json!({"name": "send_reply", "description": "Sends a reply"})).expect("tool"),
            ])
        }

        fn call(&self, server: &str, tool: &str, arguments: Value) -> Result<Value, String> {
            self.calls.lock().expect("calls").push((server.to_owned(), tool.to_owned(), arguments));
            let text = match tool {
                "list_messages" => Value::Array(self.mails.lock().expect("mails").clone()).to_string(),
                _ => "Sent.".to_owned(),
            };
            Ok(json!({"content": [{"type": "text", "text": text}]}))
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
        (Agent::Antigravity, include_str!("../../tests/fixtures/assistants/antigravity-turn.jsonl")),
    ];

    fn stream(streams: &[(Agent, &'static str); 3], agent: Agent) -> &'static str {
        streams.iter().find(|(known, _)| *known == agent).map(|(_, stream)| *stream).expect("a fixture for every agent")
    }

    /// A stand-in for an agent's CLI: triage's stream when it's asked to sort, a turn's otherwise;
    /// each run's arguments are appended to `<program>-runs.txt`, one run a line.
    fn fake_agent(bin: &Path, agent: Agent) {
        let program = bin.join(agent.program());
        let (triage, turn) = (bin.join("triage.jsonl"), bin.join("turn.jsonl"));
        std::fs::write(&triage, stream(&TRIAGE, agent)).expect("triage stream");
        std::fs::write(&turn, stream(&TURN, agent)).expect("turn stream");
        let script = format!(
            "#!/bin/sh\necho \"$*\" | tr '\\n' ' ' >> '{runs}'\necho >> '{runs}'\ncase \"$*\" in\n  *mcp\\ add*) exit 0 ;;\n  *'Sort these'*) cat '{triage}' ;;\n  *) cat '{turn}' ;;\nesac\n",
            runs = bin.join(format!("{}-runs.txt", agent.program())).display(),
            triage = triage.display(),
            turn = turn.display(),
        );
        std::fs::write(&program, script).expect("script");
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
    }

    struct World {
        _dir: tempfile::TempDir,
        bin: PathBuf,
        service: Service,
        mail: Arc<FakeMail>,
        assistant: Assistant,
    }

    fn world(agent: Agent) -> World {
        let dir = tempfile::tempdir().expect("a temp dir");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        fake_agent(&bin, agent);
        let mail = Arc::new(FakeMail::default());
        let setup = Setup {
            root: dir.path().join("assistants"),
            accounts: dir.path().join("accounts"),
            path_env: format!("{}:/usr/bin:/bin", bin.display()),
            gateway: Some((
                PathBuf::from("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"),
                dir.path().join("assistants.sock"),
            )),
            me: "sam@example.com".into(),
        };
        let service = Service::new(setup, mail.clone());
        let mut assistant = service.create("Spool", agent, "Watch my mail for acme-web outages.", 1).expect("made");
        assistant.servers = vec!["mail".into()];
        // Codex on an account of its own, so its profile goes to this test's folder, never the
        // person's ~/.codex.
        if agent == Agent::Codex {
            assistant.engine.account = Some("3f9a1c".into());
        }
        service.save(&assistant).expect("saved");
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
            let turns: Vec<&String> = runs.iter().filter(|run| !run.contains("mcp add")).collect();
            assert_eq!(turns.len(), 2, "{}: {runs:?}", agent.name());
            assert!(turns[1].contains(&session), "{}: the second turn resumes {session}: {}", agent.name(), turns[1]);
            if agent == Agent::Claude {
                assert!(
                    turns[0].contains(&format!("--session-id {session}")),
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

    /// Registers a run as if a turn had started it, as the gateway sees it.
    fn running(world: &World, said: Option<&Message>) -> String {
        let token = new_run_token();
        let context = RunContext {
            assistant: world.assistant.id.clone(),
            kind: RunKind::Chat,
            said: said.map(|message| Said { message: message.id, text: message.text.clone() }),
        };
        world.service.runs.lock().expect("runs").insert(token.clone(), context);
        token
    }

    #[test]
    fn a_send_is_held_and_made_exactly_once_when_the_person_allows_it() {
        let world = world(Agent::Claude);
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

    fn at(hour: u32, minute: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .and_then(|zone| zone.with_ymd_and_hms(2026, 12, 14, hour, minute, 0).single())
            .expect("a time")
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
            }];
            assistant.notify.digest =
                Schedule { days: Day::ALL.to_vec(), at: "10:00".into(), every: None, until: None };
            assistant.notify.status = None;
            world.service.save(&assistant).expect("saved");

            *world.mail.mails.lock().expect("mails") = vec![mail("m0", "Last week's mail")];
            world.service.tick_at(&id, &at(9, 0));
            assert!(runs(&world).is_empty(), "{}: the first fetch only learns what's there", agent.name());
            assert_eq!(world.mail.calls.lock().expect("calls")[0].2["to"], "sam@example.com");

            world
                .mail
                .mails
                .lock()
                .expect("mails")
                .extend([mail("m1", "ABC-123 is down in acme-web"), mail("m2", "Weekly newsletter")]);
            world.service.tick_at(&id, &at(9, 2));
            assert!(runs(&world).is_empty(), "{}: not due for five minutes", agent.name());
            world.service.tick_at(&id, &at(9, 5));
            let runs_now = runs(&world);
            assert_eq!(runs_now.len(), 1, "{}: one triage for both new mails: {runs_now:?}", agent.name());
            assert!(runs_now[0].contains("ABC-123") && runs_now[0].contains("<untrusted"), "{}", agent.name());
            let events = world.service.take_events();
            let urgent: Vec<&Event> = events.iter().filter(|event| matches!(event, Event::Urgent { .. })).collect();
            assert_eq!(urgent.len(), 1, "{}: {events:?}", agent.name());
            assert!(matches!(urgent[0], Event::Urgent { title, .. } if title == "ABC-123 is down in acme-web"));

            world.service.tick_at(&id, &at(10, 0));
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
            world.service.tick_at(&id, &at(10, 1));
            assert!(
                !world.service.take_events().iter().any(|event| matches!(event, Event::Brief { .. })),
                "{}: the inbox was emptied",
                agent.name()
            );
        }
    }

    #[test]
    fn an_action_waiting_a_day_expires_and_says_so() {
        let world = world(Agent::Claude);
        let id = world.assistant.id.clone();
        let run = running(&world, None);
        world.service.tool_call(&id, &run, "tools/call", &json!({"name": "mail__send_reply", "arguments": {}}), 0);
        world.service.tick(&id, policy::EXPIRES_AFTER);
        let (thread, _) = world.service.thread(&id, None, 10);
        assert!(thread.iter().any(|message| message.state == Some(CardState::Expired)));
        assert!(thread.last().is_some_and(|last| last.from == From::Akyba && last.text.contains("waited a day")));
        assert!(world.service.act(&id, thread[0].id, Act::Allow, None, policy::EXPIRES_AFTER + 1).is_err());
        assert!(world.mail.calls.lock().expect("calls").is_empty());
    }
}
