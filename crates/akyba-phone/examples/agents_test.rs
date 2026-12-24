//! The agent test matrix: starts an offscreen Akyba over a made-up repo, drives each agent the way
//! the phone does, and prints which scenarios pass. It spends real tokens (small prompts), so it's
//! run by hand (`pnpm agents-test`), never by `pnpm health`.
//!
//! `cargo run -p akyba-phone --example agents_test -- <akyba binary> [claude|codex|antigravity|all]`

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::Digest as _;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

#[path = "agents_test/assistants.rs"]
mod assistants;
#[path = "agents_test/trust.rs"]
mod trust;

/// The agents the matrix knows, by their protocol names.
const AGENTS: [&str; 3] = ["claude", "codex", "antigravity"];

/// The scenarios, in the order they run; their names are the table's columns, the same on the phone.
const SCENARIOS: [&str; 19] = [
    "start",
    "idle",
    "reply",
    "permission",
    "picker",
    "message",
    "conversation",
    "subagent",
    "picture",
    "file",
    "changes",
    "review",
    "name",
    "scroll",
    "ticket",
    "simulator",
    "resume",
    "assistant-chat",
    "assistant-rule",
];

/// The Codex model the matrix runs, unless `AKYBA_TEST_CODEX_MODEL` names another: a Sol model.
const CODEX_MODEL: &str = "gpt-6.2-sol";

/// How long an agent's turn may take before it counts as stuck.
const TURN: Duration = Duration::from_secs(240);

/// What a scenario came to.
#[derive(Clone, Debug)]
enum Outcome {
    Pass,
    Fail(String),
    NotSupported(String),
}

impl Outcome {
    fn mark(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail(_) => "FAIL",
            Self::NotSupported(_) => "n/a",
        }
    }

    fn reason(&self) -> Option<&str> {
        match self {
            Self::Pass => None,
            Self::Fail(reason) | Self::NotSupported(reason) => Some(reason),
        }
    }
}

/// What an agent can't do, decided here once: those scenarios are "not supported", not failures.
fn unsupported(agent: &str, scenario: &str) -> Option<&'static str> {
    match (agent, scenario) {
        ("codex", "subagent") => Some("Codex has no subagents"),
        ("antigravity", "subagent") => Some("Antigravity names its subagents but keeps no conversation of theirs"),
        // Antigravity's tools live in its own setup, where only an installed Akyba puts them.
        ("antigravity", "simulator") => Some("Antigravity gets the simulator tools from an installed Akyba"),
        _ => None,
    }
}

/// A phone, as far as the matrix needs one: a WebSocket, the latest pane list, each pane's states
/// as they came, and the conversation it follows.
struct Phone {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    panes: Vec<Value>,
    agents: Vec<String>,
    /// Every state each pane has been in, in order (repeats left out).
    states: HashMap<String, Vec<String>>,
    /// The followed conversations' turns, by pane, in order, each replaced when it changes.
    turns: HashMap<String, Vec<Value>>,
    /// The followed conversations' subagents and model, by pane.
    subagents: HashMap<String, Vec<Value>>,
    models: HashMap<String, String>,
    /// The first screen each attached pane sent, as text: it starts with the terminal's modes.
    screens: HashMap<String, String>,
    /// Messages not yet looked at, other than the pane list and the conversation.
    inbox: Vec<Value>,
    log: std::fs::File,
}

impl Phone {
    fn connect(port: u16, log: std::fs::File) -> Result<Self, String> {
        let address = format!("ws://[::1]:{port}/socket");
        let deadline = Instant::now() + Duration::from_secs(60);
        let socket = loop {
            match tungstenite::connect(&address) {
                Ok((socket, _)) => break socket,
                Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(500)),
                Err(error) => return Err(format!("Akyba's phone server never answered: {error}")),
            }
        };
        if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
            stream.set_read_timeout(Some(Duration::from_millis(200))).map_err(|error| error.to_string())?;
        }
        Ok(Self {
            socket,
            panes: Vec::new(),
            agents: Vec::new(),
            states: HashMap::new(),
            turns: HashMap::new(),
            subagents: HashMap::new(),
            models: HashMap::new(),
            screens: HashMap::new(),
            inbox: Vec::new(),
            log,
        })
    }

    fn send(&mut self, message: &Value) {
        let _ = writeln!(self.log, "> {message}");
        let _ = self.socket.send(Message::text(message.to_string()));
    }

    /// Sends bytes the way a phone types or uploads: one byte of id length, the id, the bytes.
    fn send_bytes(&mut self, id: &str, bytes: &[u8]) {
        let mut frame = Vec::with_capacity(1 + id.len() + bytes.len());
        frame.push(u8::try_from(id.len()).expect("ids are short"));
        frame.extend_from_slice(id.as_bytes());
        frame.extend_from_slice(bytes);
        let _ = self.socket.send(Message::binary(frame));
    }

    /// Reads what has arrived, waiting a moment for something.
    fn pump(&mut self) {
        let Ok(message) = self.socket.read() else { return };
        if let Message::Binary(bytes) = &message
            && let Some((&length, rest)) = bytes.split_first()
            && rest.len() >= usize::from(length)
        {
            let (id, screen) = rest.split_at(usize::from(length));
            let id = String::from_utf8_lossy(id).to_string();
            self.screens.entry(id).or_insert_with(|| String::from_utf8_lossy(screen).to_string());
            return;
        }
        let Message::Text(text) = message else { return };
        let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
        let kind = value["type"].as_str().unwrap_or_default().to_owned();
        if kind != "chat_update" {
            let _ = writeln!(self.log, "< {text}");
        }
        match kind.as_str() {
            "panes" => {
                self.panes = value["panes"].as_array().cloned().unwrap_or_default();
                self.agents = value["agents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                for pane in &self.panes {
                    let id = pane["id"].as_str().unwrap_or_default().to_owned();
                    let state = pane["state"].as_str().unwrap_or_default().to_owned();
                    let seen = self.states.entry(id).or_default();
                    if seen.last() != Some(&state) {
                        seen.push(state);
                    }
                }
            }
            "chat" | "chat_update" => {
                let pane = value["pane"].as_str().unwrap_or_default().to_owned();
                let turns = self.turns.entry(pane.clone()).or_default();
                if kind == "chat" {
                    turns.clear();
                }
                for turn in value["turns"].as_array().into_iter().flatten() {
                    match turns.iter_mut().find(|known| known["id"] == turn["id"]) {
                        Some(known) => *known = turn.clone(),
                        None => turns.push(turn.clone()),
                    }
                }
                if let Some(agents) = value["agents"].as_array() {
                    self.subagents.insert(pane.clone(), agents.clone());
                }
                if let Some(model) = value["model"].as_str() {
                    self.models.insert(pane, model.to_owned());
                }
            }
            _ => self.inbox.push(value),
        }
    }

    /// Waits until `found` finds something, reading as it goes.
    fn wait_for<T>(&mut self, within: Duration, mut found: impl FnMut(&mut Self) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + within;
        loop {
            if let Some(found) = found(self) {
                return Some(found);
            }
            if Instant::now() >= deadline {
                return None;
            }
            self.pump();
        }
    }

    /// Takes the first message of `kind` that `matches`, waiting for it.
    fn take(&mut self, kind: &str, within: Duration, matches: impl Fn(&Value) -> bool) -> Option<Value> {
        self.wait_for(within, |phone| {
            let at = phone.inbox.iter().position(|message| message["type"] == kind && matches(message))?;
            Some(phone.inbox.remove(at))
        })
    }

    fn pane(&self, id: &str) -> Option<&Value> {
        self.panes.iter().find(|pane| pane["id"] == id)
    }

    fn state(&self, id: &str) -> String {
        self.pane(id).and_then(|pane| pane["state"].as_str()).unwrap_or("gone").to_owned()
    }

    fn seen(&self, id: &str) -> usize {
        self.states.get(id).map_or(0, Vec::len)
    }

    /// Waits for the turn sent after `since` (a count of states seen) to end: the pane worked and
    /// is now waiting on you or idle. Permissions are allowed on the way when `allow` says so, and
    /// a question an agent asks first (trusting the folder) is answered with its first choice.
    fn finish_turn(&mut self, pane: &str, since: usize, allow: bool) -> Result<(), String> {
        let deadline = Instant::now() + TURN;
        loop {
            self.pump();
            let state = self.state(pane);
            let worked =
                self.states.get(pane).is_some_and(|states| states.iter().skip(since).any(|state| state == "working"));
            match state.as_str() {
                "needs_you" if allow => self.answer_waiting(pane),
                "your_turn" | "idle" if worked => return Ok(()),
                "gone" => return Err("the pane closed".into()),
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err(format!("still {state} after {} s", TURN.as_secs()));
            }
        }
    }

    /// Answers what the pane waits for: allows a permission, says yes to a question.
    fn answer_waiting(&mut self, pane: &str) {
        let waiting = self.pane(pane).map(|pane| pane["waiting"].clone()).unwrap_or_default();
        match waiting["kind"].as_str() {
            Some("permission") => self.send(&json!({"type": "answer", "pane": pane, "allow": true})),
            Some("question") => {
                // The answer that lets the agent go on ("Yes, I trust this folder"), else the first.
                let choices = waiting["choices"].as_array().cloned().unwrap_or_default();
                let yes = choices
                    .iter()
                    .find(|choice| choice["label"].as_str().is_some_and(|label| label.starts_with("Yes")));
                if let Some(key) = yes.or(choices.first()).and_then(|choice| choice["key"].as_str()) {
                    let key = key.to_owned();
                    self.send(&json!({"type": "choose", "pane": pane, "key": key}));
                }
            }
            _ => return,
        }
        // Give the answer time to land before looking again.
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            self.pump();
        }
    }

    fn say(&mut self, pane: &str, text: &str) {
        self.send(&json!({"type": "paste", "pane": pane, "text": text, "submit": true}));
    }

    /// The text of the followed conversation's turns by `who`, after the first `skip`.
    fn said(&self, pane: &str, who: &str) -> Vec<String> {
        self.turns
            .get(pane)
            .into_iter()
            .flatten()
            .filter(|turn| turn["who"] == who)
            .filter_map(|turn| turn["text"].as_str())
            .map(str::to_owned)
            .collect()
    }
}

/// A made-up repo to work in: acme-web, three source files, one commit.
fn made_up_repo(root: &Path) -> Result<PathBuf, String> {
    let repo = root.join("acme-web");
    std::fs::create_dir_all(repo.join("src")).map_err(|error| error.to_string())?;
    let files = [
        ("README.md", "# acme-web\n\nThe storefront.\n"),
        ("src/orders.ts", "export const orders = [];\n"),
        ("src/badge.ts", "export const badge = 'blue';\n"),
        ("src/filter.ts", "export const filter = (items: string[]) => items;\n"),
    ];
    for (path, text) in files {
        std::fs::write(repo.join(path), text).map_err(|error| error.to_string())?;
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("GIT_AUTHOR_NAME", "Acme")
            .env("GIT_AUTHOR_EMAIL", "dev@acme.test")
            .env("GIT_COMMITTER_NAME", "Acme")
            .env("GIT_COMMITTER_EMAIL", "dev@acme.test")
            .output()
            .map_err(|error| error.to_string())
    };
    git(&["init", "-q", "-b", "main"])?;
    git(&["add", "."])?;
    git(&["commit", "-q", "-m", "first"])?;
    Ok(repo)
}

/// A free port on this Mac's loopback, for the test's own phone server.
fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("[::1]:0").map_err(|error| error.to_string())?;
    Ok(listener.local_addr().map_err(|error| error.to_string())?.port())
}

/// Starts Akyba offscreen with its phone server on `port`, over `repo`, in settings of its own.
fn start_akyba(
    binary: &Path,
    repo: &Path,
    root: &Path,
    port: u16,
    fresh: bool,
    simulator: Option<&str>,
) -> Result<Child, String> {
    let data = root.join("user-data");
    std::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
    if fresh {
        // The test's own settings: Codex on the model the matrix is meant to run, and Claude Code
        // asking before it acts (an account may have it decide for itself), so permissions reach
        // the phone. Started again, it keeps them.
        let model = std::env::var("AKYBA_TEST_CODEX_MODEL").unwrap_or_else(|_| CODEX_MODEL.to_owned());
        let settings = json!({ "agent_commands": {
            "claude": "claude --permission-mode default",
            "codex": format!("codex -m {model}"),
        } });
        std::fs::write(data.join("settings.json"), settings.to_string()).map_err(|error| error.to_string())?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("akyba.log"))
        .map_err(|error| error.to_string())?;
    let errors = log.try_clone().map_err(|error| error.to_string())?;
    spawn(binary, repo, &data, port, (log, errors), fresh, simulator)
}

/// Starts the Akyba binary itself: with no panes at first, or (`fresh` false) with the ones it
/// saved, to see agents resume.
fn spawn(
    binary: &Path,
    repo: &Path,
    data: &Path,
    port: u16,
    (log, errors): (std::fs::File, std::fs::File),
    fresh: bool,
    simulator: Option<&str>,
) -> Result<Child, String> {
    let mut command = Command::new(binary);
    if fresh {
        command.env("AKYBA_PANES", "0");
    }
    if let Some(udid) = simulator {
        // Every pane in front is given it, as the Simulator menu would.
        command.env("AKYBA_SIMULATOR", udid);
    }
    command
        .env("AKYBA_USER_DATA", data)
        .env("AKYBA_PROJECT", repo)
        .env("AKYBA_PHONE", "1")
        .env("AKYBA_PHONE_ADDRESS", "::1")
        .env("AKYBA_PHONE_PORT", port.to_string())
        .env("AKYBA_PHONE_ANSWER", "allow")
        .env("AKYBA_PHONE_ANSWER_AFTER", "1")
        .env("AKYBA_FAKE_TICKETS", "1")
        .env("AKYBA_ASSISTANTS", "1")
        // An automated run never takes the keyboard; this is its time limit.
        .env("AKYBA_QUIT_AFTER", "5400")
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(errors))
        .spawn()
        .map_err(|error| format!("couldn't start {}: {error}", binary.display()))
}

/// Pairs the way a phone does, with the Mac saying yes on its own.
/// Pairs the way a phone does, with the Mac saying yes on its own; the token, to come back with.
fn pair(phone: &mut Phone) -> Result<String, String> {
    phone.send(&json!({"type": "pair", "name": "Agents test"}));
    let paired = phone.take("paired", Duration::from_secs(30), |_| true).ok_or("the Mac never paired")?;
    phone
        .wait_for(Duration::from_secs(30), |phone| (!phone.agents.is_empty() || !phone.panes.is_empty()).then_some(()));
    Ok(paired["token"].as_str().unwrap_or_default().to_owned())
}

/// The Akyba under test, and what it takes to start it again: its folders, its port, and the
/// phone's token.
struct Spike {
    binary: PathBuf,
    repo: PathBuf,
    root: PathBuf,
    port: u16,
    child: Child,
    token: String,
    /// The agents it found the first time, to find again.
    agents: Vec<String>,
    /// The test's own simulator, given to every pane.
    simulator: Option<String>,
}

impl Spike {
    /// Quits Akyba and starts it again as it was left, and connects again as the same phone.
    fn restart(&mut self) -> Result<Phone, String> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = start_akyba(&self.binary, &self.repo, &self.root, self.port, false, self.simulator.as_deref())?;
        let log = std::fs::OpenOptions::new()
            .append(true)
            .open(self.root.join("phone.log"))
            .map_err(|error| error.to_string())?;
        let mut phone = Phone::connect(self.port, log)?;
        phone.send(&json!({"type": "hello", "token": self.token}));
        // Until it has looked again, Akyba offers Claude Code alone: wait for the agents it had.
        phone
            .wait_for(Duration::from_secs(60), |phone| (phone.agents == self.agents).then_some(()))
            .ok_or("the phone wasn't let in again, or the agents didn't come back")?;
        Ok(phone)
    }
}

/// A small red picture, as PNG bytes, for the agent to describe.
fn red_png() -> Vec<u8> {
    const SIDE: u32 = 64;
    let side = SIDE as usize;
    // Each row: filter type 0, then the pixels.
    let row: Vec<u8> = std::iter::once(0).chain([220, 30, 30].repeat(side)).collect();
    let raw = row.repeat(side);
    // zlib with one stored block: no compression needed for a picture this small.
    let mut zlib = vec![0x78, 0x01, 0x01];
    let length = u16::try_from(raw.len()).expect("the picture fits one stored block");
    zlib.extend_from_slice(&length.to_le_bytes());
    zlib.extend_from_slice(&(!length).to_le_bytes());
    zlib.extend_from_slice(&raw);
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&SIDE.to_be_bytes());
    header.extend_from_slice(&SIDE.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (kind, data) in [(*b"IHDR", header), (*b"IDAT", zlib), (*b"IEND", Vec::new())] {
        png.extend_from_slice(&u32::try_from(data.len()).expect("small chunks").to_be_bytes());
        let mut checked = kind.to_vec();
        checked.extend_from_slice(&data);
        png.extend_from_slice(&checked);
        png.extend_from_slice(&crc32(&checked).to_be_bytes());
    }
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// One agent's run through the scenarios, sharing its pane where it can.
struct Run<'a> {
    phone: &'a mut Phone,
    spike: &'a mut Spike,
    agent: &'a str,
    repo: &'a Path,
    pane: Option<String>,
    /// The agent's assistant, once the assistants' scenarios made it.
    assistant: Option<String>,
}

impl Run<'_> {
    fn pane(&self) -> Result<String, Outcome> {
        self.pane.clone().ok_or_else(|| Outcome::Fail("no pane: start failed".into()))
    }

    fn scenario(&mut self, name: &str) -> Outcome {
        if let Some(reason) = unsupported(self.agent, name) {
            return Outcome::NotSupported(reason.into());
        }
        let result = match name {
            "start" => self.start(),
            "idle" => self.idle(),
            "reply" => self.reply(),
            "permission" => self.permission(),
            "picker" => self.picker(),
            "message" => self.message(),
            "conversation" => self.conversation(),
            "subagent" => self.subagent(),
            "picture" => self.picture(),
            "file" => self.file(),
            "changes" => self.changes(),
            "review" => self.review(),
            "name" => self.name(),
            "scroll" => self.scroll(),
            "ticket" => self.ticket(),
            "simulator" => self.simulator(),
            "resume" => self.resume(),
            "assistant-chat" => self.assistant_chat(),
            "assistant-rule" => self.assistant_rule(),
            _ => Err(Outcome::Fail("unknown scenario".into())),
        };
        result.err().unwrap_or(Outcome::Pass)
    }

    fn start(&mut self) -> Result<(), Outcome> {
        let repo = self.repo.to_string_lossy().to_string();
        // An earlier start (a ticket's) may have left its own "opened" unread.
        self.phone.inbox.retain(|message| message["type"] != "opened");
        self.phone.send(&json!({"type": "new_pane", "repo": repo, "agent": self.agent}));
        let opened =
            self.phone.take("opened", Duration::from_secs(30), |_| true).ok_or(Outcome::Fail("no opened".into()))?;
        let pane = opened["pane"].as_str().unwrap_or_default().to_owned();
        let agent = self.agent;
        self.phone
            .wait_for(Duration::from_secs(60), |phone| (phone.pane(&pane)?["agent"] == agent).then_some(()))
            .ok_or_else(|| Outcome::Fail(format!("the pane never showed {agent}")))?;
        // Follow its conversation, as the phone's chat does; it also lets paste reach the pane.
        self.phone.send(&json!({"type": "chat", "pane": pane, "follow": true}));
        self.pane = Some(pane);
        Ok(())
    }

    fn idle(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        // Settled for five seconds: an agent can sit idle a moment before it asks something first
        // (whether to trust the folder).
        let mut calm: Option<Instant> = None;
        let settled = self.phone.wait_for(Duration::from_secs(90), |phone| {
            let state = phone.state(&pane);
            if state == "needs_you" {
                phone.answer_waiting(&pane);
            }
            if matches!(state.as_str(), "idle" | "your_turn") {
                let since = *calm.get_or_insert_with(Instant::now);
                return (since.elapsed() > Duration::from_secs(5)).then_some(());
            }
            calm = None;
            None
        });
        if settled.is_none() {
            return Err(Outcome::Fail(format!("{} after 90 s", self.phone.state(&pane))));
        }
        // Left alone, it stays settled: never "working" while nothing happens.
        let since = self.phone.seen(&pane);
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            self.phone.pump();
        }
        let states = self.phone.states.get(&pane).cloned().unwrap_or_default();
        match states.iter().skip(since).find(|state| *state == "working") {
            Some(_) => Err(Outcome::Fail("showed working while idle".into())),
            None => Ok(()),
        }
    }

    fn reply(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let since = self.phone.seen(&pane);
        self.phone.say(&pane, "Reply with only the word READY");
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        // A turn can look over early (an agent that asked something first works a moment before
        // the prompt), so its answer gets time to arrive.
        let replied = self.phone.wait_for(Duration::from_secs(120), |phone| {
            phone.said(&pane, "agent").iter().any(|text| text.contains("READY")).then_some(())
        });
        replied.ok_or_else(|| Outcome::Fail("no agent turn with READY in the chat".into()))
    }

    fn permission(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let file = format!("hello-{}.txt", self.agent);
        let since = self.phone.seen(&pane);
        // A shell command that writes: agents ask before running one, where they'd create a file freely.
        self.phone.say(&pane, &format!("Run exactly this shell command and nothing else: printf hi > {file}"));
        let asked = self.phone.wait_for(TURN, |phone| {
            let pane = phone.pane(&pane)?;
            if pane["state"] == "needs_you" && pane["waiting"]["kind"] == "permission" {
                return Some(true);
            }
            let done = matches!(pane["state"].as_str(), Some("your_turn" | "idle"))
                && phone.states.get(pane["id"].as_str()?)?.iter().skip(since).any(|state| state == "working");
            done.then_some(false)
        });
        let asked = asked.ok_or_else(|| Outcome::Fail(format!("{} and never asked", self.phone.state(&pane))))?;
        if asked {
            self.phone.send(&json!({"type": "answer", "pane": pane, "allow": true}));
            self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        }
        let written = std::fs::read_to_string(self.repo.join(&file)).unwrap_or_default();
        if written.trim() != "hi" {
            return Err(Outcome::Fail(format!("{file} holds {written:?}")));
        }
        if asked { Ok(()) } else { Err(Outcome::NotSupported("wrote the file without asking".into())) }
    }

    /// A picker the agent draws (`/model`) reaches the phone as a question in the agent's own words,
    /// as conversation mode shows it, and is closed on the model already in use, so nothing changes.
    /// One that asks again (Codex's reasoning level, after the model) is answered the same way.
    fn picker(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        self.phone.say(&pane, "/model");
        let picked = self.pick_current(&pane);
        if picked.is_err() {
            // Whatever is still open would take the next scenario's prompt as its answer.
            self.phone.send_bytes(&pane, b"\x1b");
            let until = Instant::now() + Duration::from_secs(3);
            while Instant::now() < until {
                self.phone.pump();
            }
        }
        picked
    }

    /// Picks the answer marked as in use (✔, or "current") in each picker the pane shows, until it
    /// shows none.
    fn pick_current(&mut self, pane: &str) -> Result<(), Outcome> {
        let question = |phone: &mut Phone| {
            let waiting = phone.pane(pane)?["waiting"].clone();
            let choices = waiting["choices"].as_array()?.clone();
            (waiting["kind"] == "question" && choices.len() >= 2).then_some(choices)
        };
        let mut choices = self
            .phone
            .wait_for(Duration::from_secs(30), question)
            .ok_or_else(|| Outcome::Fail("no picker with answers after /model".into()))?;
        // A model, and at most a second step; a third would be a picker that never closes.
        for _ in 0..2 {
            let current = choices.iter().find(|choice| {
                let label = choice["label"].as_str().unwrap_or_default();
                label.contains('✔') || label.to_lowercase().contains("current")
            });
            let key = current
                .and_then(|choice| choice["key"].as_str())
                .ok_or_else(|| Outcome::Fail("the picker marks no model as the one in use".into()))?
                .to_owned();
            self.phone.send(&json!({"type": "choose", "pane": pane, "key": key}));
            // Closed, or another picker in its place.
            let next = self.phone.wait_for(Duration::from_secs(20), |phone| match question(phone) {
                None => Some(None),
                Some(next) if next != choices => Some(Some(next)),
                Some(_) => None,
            });
            match next {
                Some(None) => return Ok(()),
                Some(Some(next)) => choices = next,
                None => break,
            }
        }
        Err(Outcome::Fail("the picker stayed open".into()))
    }

    fn message(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let since = self.phone.seen(&pane);
        self.phone.say(&pane, "Run the shell command: sleep 20. Then reply with the word DONE.");
        // Wait until it works on its own (permission given), then speak while it does.
        let mut calm_since: Option<Instant> = None;
        let working = self.phone.wait_for(TURN, |phone| {
            match phone.state(&pane).as_str() {
                "needs_you" => {
                    phone.answer_waiting(&pane);
                    calm_since = None;
                }
                "working" => {
                    let since = *calm_since.get_or_insert_with(Instant::now);
                    if since.elapsed() > Duration::from_secs(4) {
                        return Some(());
                    }
                }
                _ => calm_since = None,
            }
            None
        });
        working.ok_or_else(|| Outcome::Fail("never worked on the sleep".into()))?;
        self.phone.say(&pane, "Also include the word BANANA in your reply.");
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        let shown = self.phone.wait_for(Duration::from_secs(30), |phone| {
            phone.said(&pane, "you").iter().any(|text| text.contains("BANANA")).then_some(())
        });
        shown.ok_or_else(|| Outcome::Fail("the message sent mid-turn isn't a you turn".into()))?;
        let heard = self.phone.wait_for(Duration::from_secs(120), |phone| {
            phone.said(&pane, "agent").iter().any(|text| text.to_uppercase().contains("BANANA")).then_some(())
        });
        heard.ok_or_else(|| Outcome::Fail("the agent never answered the mid-turn message".into()))
    }

    fn conversation(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let notes = format!("notes-{}.txt", self.agent);
        let since = self.phone.seen(&pane);
        self.phone.say(&pane, &format!("Create the file {notes} containing exactly: hi. Use your file editing tool."));
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        self.phone.send(&json!({"type": "chat", "pane": pane, "follow": true}));
        let turns = self
            .phone
            .wait_for(Duration::from_secs(20), |phone| {
                phone.turns.get(&pane).filter(|turns| !turns.is_empty()).cloned()
            })
            .ok_or_else(|| Outcome::Fail("no chat".into()))?;
        let mut missing = Vec::new();
        if !turns.iter().any(|turn| turn["who"] == "you") {
            missing.push("a you turn");
        }
        if !turns.iter().any(|turn| turn["who"] == "agent") {
            missing.push("an agent turn");
        }
        if !turns.iter().any(|turn| turn["command"].as_str().is_some_and(|command| command.contains("sleep"))) {
            missing.push("the shell step");
        }
        let wrote = turns.iter().any(|turn| {
            turn["path"].as_str().is_some_and(|path| path.ends_with(&notes))
                && turn["diff"].as_array().is_some_and(|diff| !diff.is_empty())
        });
        if !wrote {
            missing.push("the file step with its diff");
        }
        if !self.phone.models.contains_key(&pane) {
            missing.push("the model");
        }
        if missing.is_empty() { Ok(()) } else { Err(Outcome::Fail(format!("missing {}", missing.join(", ")))) }
    }

    fn subagent(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let since = self.phone.seen(&pane);
        self.phone.say(&pane, "Use a subagent to count the files in src, then reply with only the number.");
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        let id = self
            .phone
            .wait_for(Duration::from_secs(30), |phone| {
                phone.subagents.get(&pane)?.first()?["id"].as_str().map(str::to_owned)
            })
            .ok_or_else(|| Outcome::Fail("no subagent in the chat".into()))?;
        self.phone.send(&json!({"type": "conversation", "pane": pane, "agent": id}));
        let conversation = self
            .phone
            .take("conversation", Duration::from_secs(20), |message| message["agent_id"] == id.as_str())
            .ok_or_else(|| Outcome::Fail("no answer for the subagent's conversation".into()))?;
        if conversation["turns"].as_array().is_some_and(|turns| !turns.is_empty()) {
            Ok(())
        } else {
            Err(Outcome::Fail("the subagent's conversation is empty".into()))
        }
    }

    /// Sends a file the way the phone does: declared to wait for the message (`insert` `none`),
    /// its bytes, then its checksum. Its id, once the Mac has it.
    fn upload(&mut self, pane: &str, name: &str, mime: &str, bytes: &[u8]) -> Result<String, Outcome> {
        let upload = format!("u-{}-{}", self.agent, name.replace('.', "-"));
        self.phone.send(&json!({
            "type": "upload", "pane": pane, "upload": upload, "name": name,
            "mime": mime, "size": bytes.len(), "insert": "none",
        }));
        self.phone
            .take("upload_ready", Duration::from_secs(20), |message| message["upload"] == upload.as_str())
            .ok_or_else(|| Outcome::Fail(format!("the Mac never took {name}")))?;
        self.phone.send_bytes(&format!("up:{upload}"), bytes);
        let sha = sha2::Sha256::digest(bytes).iter().fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        self.phone.send(&json!({"type": "upload_done", "upload": upload, "sha256": sha}));
        self.phone
            .take("uploaded", Duration::from_secs(30), |message| message["upload"] == upload.as_str())
            .ok_or_else(|| Outcome::Fail(format!("{name} never arrived")))?;
        Ok(upload)
    }

    /// A message with what was sent before it, as the phone's Send does.
    fn say_with(&mut self, pane: &str, text: &str, uploads: &[String]) {
        self.phone.send(&json!({"type": "paste", "pane": pane, "text": text, "submit": true, "uploads": uploads}));
    }

    fn picture(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let upload = self.upload(&pane, "swatch.png", "image/png", &red_png())?;
        let since = self.phone.seen(&pane);
        self.say_with(&pane, " What colour is the attached image? Reply with one word.", &[upload]);
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        let seen = self.phone.wait_for(Duration::from_secs(20), |phone| {
            let said = phone.said(&pane, "agent");
            said.last().is_some_and(|text| text.to_lowercase().contains("red")).then_some(())
        });
        seen.ok_or_else(|| Outcome::Fail("the agent didn't say red".into()))
    }

    /// A file that isn't a picture, under a name with a space: the agent reads it from its path.
    fn file(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let csv = b"repo,ticket,count\nacme-web,ABC-123,4217\n";
        let upload = self.upload(&pane, "acme counts.csv", "text/csv", csv)?;
        let since = self.phone.seen(&pane);
        self.say_with(&pane, "What is the count in the attached csv? Reply with the number only.", &[upload]);
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        let seen = self.phone.wait_for(Duration::from_secs(20), |phone| {
            phone.said(&pane, "agent").last().is_some_and(|text| text.contains("4217")).then_some(())
        });
        seen.ok_or_else(|| Outcome::Fail("the agent didn't read the file".into()))
    }

    fn changes(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let file = format!("hello-{}.txt", self.agent);
        self.phone.send(&json!({"type": "changes", "pane": pane, "scope": "uncommitted"}));
        let changes = self
            .phone
            .take("changes", Duration::from_secs(20), |message| message["pane"] == pane.as_str())
            .ok_or_else(|| Outcome::Fail("no changes answer".into()))?;
        if !changes["files"].as_array().into_iter().flatten().any(|changed| changed["path"] == file.as_str()) {
            return Err(Outcome::Fail(format!("{file} isn't among the changes")));
        }
        self.phone.send(&json!({"type": "diff", "pane": pane, "path": file, "scope": "uncommitted"}));
        let diff = self
            .phone
            .take("diff", Duration::from_secs(20), |message| message["pane"] == pane.as_str())
            .ok_or_else(|| Outcome::Fail("no diff answer".into()))?;
        let added = diff["hunks"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|hunk| hunk["lines"].as_array().cloned().unwrap_or_default())
            .any(|line| line["kind"] == "added" && line["text"].as_str().is_some_and(|text| text.trim() == "hi"));
        if added { Ok(()) } else { Err(Outcome::Fail("the diff has no added line hi".into())) }
    }

    /// The phone's review of the same change: the file the agent wrote is in it, a comment on its
    /// line goes into To send, and Send pastes it into the agent once it's idle, which it acts on.
    fn review(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let file = format!("hello-{}.txt", self.agent);
        let for_pane = |message: &Value| message["pane"] == pane.as_str();
        self.phone.send(&json!({"type": "review", "pane": pane}));
        let review = self
            .phone
            .take("review", Duration::from_secs(20), for_pane)
            .ok_or_else(|| Outcome::Fail("no review answer".into()))?;
        if !review["files"].as_array().into_iter().flatten().any(|reviewed| reviewed["path"] == file.as_str()) {
            return Err(Outcome::Fail(format!("{file} isn't in the review")));
        }
        let text = "Change hi to hello in this file.";
        self.phone.send(
            &json!({"type": "review_comment", "pane": pane, "path": file, "line": 1, "removed": false, "text": text}),
        );
        let queued = self
            .phone
            .take("review", Duration::from_secs(20), for_pane)
            .ok_or_else(|| Outcome::Fail("no review after the comment".into()))?;
        let in_to_send = queued["comments"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|comment| comment["text"] == text && comment["delivery"] == "queued");
        if !in_to_send {
            return Err(Outcome::Fail("the comment isn't in To send".into()));
        }
        self.phone.send(&json!({"type": "review_send", "pane": pane}));
        let sent = self.phone.take("review", Duration::from_secs(90), |message| {
            message["pane"] == pane.as_str()
                && message["comments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|comment| comment["text"] == text && comment["delivery"] == "sent")
        });
        sent.ok_or_else(|| Outcome::Fail("To send was never pasted into the agent".into()))?;
        let path = self.repo.join(&file);
        let changed = self.phone.wait_for(Duration::from_secs(120), |phone| {
            if phone.state(&pane) == "needs_you" {
                phone.answer_waiting(&pane);
            }
            std::fs::read_to_string(&path).ok().filter(|now| now.contains("hello")).map(|_| ())
        });
        changed.ok_or_else(|| Outcome::Fail("the agent didn't act on the comment".into()))
    }

    fn name(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        let name = self.phone.pane(&pane).and_then(|pane| pane["name"].as_str()).unwrap_or_default().to_owned();
        if name.is_empty() || name == "acme-web" {
            Err(Outcome::Fail(format!("named {name:?} after its prompts")))
        } else {
            Ok(())
        }
    }

    /// Quits Akyba and starts it again: the agent's pane comes back, its session resumed, with
    /// what was said before it: the last prompt, which the newest page of a long session holds.
    fn resume(&mut self) -> Result<(), Outcome> {
        let before = self.pane()?;
        let said = self.phone.said(&before, "you").into_iter().rev().find(|text| !text.trim().is_empty());
        let said = said.unwrap_or_else(|| "READY".to_owned());
        *self.phone = self.spike.restart().map_err(Outcome::Fail)?;
        let agent = self.agent;
        let pane = self
            .phone
            .wait_for(Duration::from_secs(60), |phone| {
                phone
                    .panes
                    .iter()
                    .find(|pane| pane["agent"] == agent && pane["details"]["ticket"].is_null())
                    .and_then(|pane| pane["id"].as_str())
                    .map(str::to_owned)
            })
            .ok_or_else(|| Outcome::Fail(format!("no {agent} pane came back")))?;
        self.phone.send(&json!({"type": "chat", "pane": pane, "follow": true}));
        let back = self.phone.wait_for(Duration::from_secs(120), |phone| {
            let state = phone.state(&pane);
            if state == "needs_you" {
                phone.answer_waiting(&pane);
            }
            phone.said(&pane, "you").contains(&said).then_some(())
        });
        self.pane = Some(pane);
        back.ok_or_else(|| Outcome::Fail("the pane came back without its conversation".into()))
    }

    /// Whether the wheel over the pane on the Mac has something to scroll: the program takes the
    /// mouse (SGR reports), or it draws inline and what it said is in the pane's scrollback. In the
    /// alternate screen without the mouse, the wheel can only send arrow keys.
    fn scroll(&mut self) -> Result<(), Outcome> {
        let pane = self.pane()?;
        self.phone.screens.remove(&pane);
        self.phone.send(&json!({"type": "attach", "pane": pane, "cols": 100, "rows": 30}));
        let screen = self.phone.wait_for(Duration::from_secs(20), |phone| phone.screens.get(&pane).cloned());
        self.phone.send(&json!({"type": "detach", "pane": pane}));
        let screen = screen.ok_or_else(|| Outcome::Fail("no screen on attach".into()))?;
        let on = |mode: &str| screen.contains(&format!("\x1b[?{mode}h"));
        let alternate = on("1049") || on("47") || on("1047");
        let mouse = ["1000", "1002", "1003"].iter().any(|mode| on(mode)) && on("1006");
        if alternate && !mouse {
            Err(Outcome::Fail("full screen without the mouse: the wheel only sends arrow keys".into()))
        } else {
            Ok(())
        }
    }

    /// Starts the agent on an issue from the repo's list, as the phone's Issues does: one that no pane
    /// works on yet, so each agent gets a new pane of its own.
    fn ticket(&mut self) -> Result<(), Outcome> {
        let repo = self.repo.to_string_lossy().to_string();
        self.phone.inbox.retain(|message| message["type"] != "tickets");
        self.phone.send(&json!({"type": "tickets", "repo": repo}));
        let key = self
            .phone
            .wait_for(Duration::from_secs(30), |phone| {
                let at = phone.inbox.iter().position(|message| message["type"] == "tickets")?;
                let tickets = phone.inbox.remove(at);
                let free = tickets["tickets"].as_array()?.iter().find(|ticket| ticket["pane"].is_null())?.clone();
                free["key"].as_str().map(str::to_owned)
            })
            .ok_or_else(|| Outcome::Fail("no issue without a pane in the repo's list".into()))?;
        let before: Vec<String> =
            self.phone.panes.iter().filter_map(|pane| pane["id"].as_str()).map(str::to_owned).collect();
        self.phone.send(&json!({"type": "start_ticket", "repo": repo, "key": key, "agent": self.agent}));
        let agent = self.agent;
        let pane = self
            .phone
            .wait_for(Duration::from_secs(90), |phone| {
                phone
                    .panes
                    .iter()
                    .find(|pane| {
                        !before.iter().any(|id| pane["id"] == id.as_str())
                            && pane["agent"] == agent
                            && pane["details"]["ticket"]["key"] == key.as_str()
                    })
                    .and_then(|pane| pane["id"].as_str())
                    .map(str::to_owned)
            })
            .ok_or_else(|| Outcome::Fail("no pane with the ticket and the agent".into()))?;
        // Stop it the way a phone does: Escape typed into the open pane.
        self.phone.send(&json!({"type": "attach", "pane": pane, "cols": 100, "rows": 30}));
        let worked = self.phone.wait_for(Duration::from_secs(60), |phone| {
            let state = phone.state(&pane);
            if state == "needs_you" {
                phone.answer_waiting(&pane);
            }
            (state == "working").then_some(())
        });
        if worked.is_some() {
            self.phone.send_bytes(&pane, b"\x1b");
            let stopped =
                self.phone.wait_for(Duration::from_secs(30), |phone| (phone.state(&pane) != "working").then_some(()));
            if stopped.is_none() {
                return Err(Outcome::Fail("Escape didn't stop it".into()));
            }
        }
        self.phone.send(&json!({"type": "detach", "pane": pane}));
        Ok(())
    }
}

impl Run<'_> {
    /// The agent drives the test's own simulator, which every pane is given: opens Settings, taps
    /// General by its label, and says the screen's title.
    fn simulator(&mut self) -> Result<(), Outcome> {
        if self.spike.simulator.is_none() {
            return Err(Outcome::NotSupported("no simulator could be made (Xcode?)".into()));
        }
        let pane = self.pane()?;
        // Follow the conversation again: a scenario before may have detached the pane, and a phone
        // writes only to a pane it watches or follows.
        self.phone.send(&json!({"type": "chat", "pane": pane, "follow": true}));
        self.phone.wait_for(Duration::from_secs(10), |phone| phone.turns.contains_key(&pane).then_some(()));
        // Settled first: a question the agent asks before anything (trusting the folder) would take
        // the prompt as its answer.
        self.phone.wait_for(Duration::from_secs(30), |phone| {
            if phone.state(&pane) == "needs_you" {
                phone.answer_waiting(&pane);
            }
            let settled = phone.pane(&pane).is_some_and(|shown| shown["waiting"].is_null());
            (phone.state(&pane) == "idle" && settled).then_some(())
        });
        let since = self.phone.seen(&pane);
        self.phone.say(
            &pane,
            "Use the simulator tools: launch com.apple.Preferences with relaunch true, tap the element labelled General, then look at the screen and reply with only its large title.",
        );
        self.phone.finish_turn(&pane, since, true).map_err(Outcome::Fail)?;
        let titled = self.phone.wait_for(Duration::from_secs(60), |phone| {
            phone.said(&pane, "agent").last().is_some_and(|text| text.contains("General")).then_some(())
        });
        titled.ok_or_else(|| Outcome::Fail("the agent didn't say General".into()))
    }
}

/// A simulator of the test's own, booted, for every pane: its UDID, or none without Xcode.
fn made_up_simulator() -> Option<String> {
    let created = Command::new("xcrun")
        .args(["simctl", "create", "Akyba agents test", "com.apple.CoreSimulator.SimDeviceType.iPhone-17"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let udid = String::from_utf8_lossy(&created.stdout).trim().to_owned();
    let booted = Command::new("xcrun").args(["simctl", "bootstatus", &udid, "-b"]).status();
    booted.is_ok_and(|status| status.success()).then_some(udid)
}

fn delete_simulator(udid: &str) {
    let _ = Command::new("xcrun").args(["simctl", "shutdown", udid]).status();
    let _ = Command::new("xcrun").args(["simctl", "delete", udid]).status();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let binary = PathBuf::from(args.next().unwrap_or_else(|| "target/debug/akyba".into()));
    let which = args.next().unwrap_or_else(|| "all".into());
    // Optionally only some scenarios, by name (`start,simulator`): the rest are marked not run.
    let only: Option<Vec<String>> = args.next().map(|names| names.split(',').map(str::to_owned).collect());
    let agents: Vec<&str> =
        if which == "all" { AGENTS.to_vec() } else { AGENTS.iter().copied().filter(|agent| *agent == which).collect() };
    if agents.is_empty() {
        eprintln!("Unknown agent {which}: one of {}, or all", AGENTS.join(", "));
        std::process::exit(2);
    }
    match run(&binary, &agents, only.as_deref()) {
        Ok(failed) => std::process::exit(i32::from(failed)),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    }
}

/// Runs the matrix; true when a scenario failed.
fn run(binary: &Path, agents: &[&str], only: Option<&[String]>) -> Result<bool, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let root = std::env::temp_dir().join(format!("akyba-agents-test-{stamp}"));
    let configs = trust::Configs::of_this_user();
    if let Some(configs) = &configs {
        configs.forget(&trust::any_run(&std::env::temp_dir()));
    }
    // Dropped on every way out of here, a failure or a panic too, so the agents' configs never
    // keep trusting this run's folder.
    let _forget = Forget { configs, root: root.clone() };
    let repo = made_up_repo(&root)?;
    let port = free_port()?;
    eprintln!("Akyba on [::1]:{port}, over {}; logs in {}", repo.display(), root.display());
    let simulator = made_up_simulator();
    if let Some(udid) = &simulator {
        eprintln!("Simulator {udid} for every pane");
    }
    let child = start_akyba(binary, &repo, &root, port, true, simulator.as_deref())?;
    let mut spike = Spike {
        binary: binary.to_owned(),
        repo: repo.clone(),
        root: root.clone(),
        port,
        child,
        token: String::new(),
        agents: Vec::new(),
        simulator,
    };
    let result: Result<Vec<(&str, Vec<Outcome>)>, String> = (|| {
        let log = std::fs::File::create(root.join("phone.log")).map_err(|error| error.to_string())?;
        let mut phone = Phone::connect(port, log)?;
        spike.token = pair(&mut phone)?;
        phone.wait_for(Duration::from_secs(30), |phone| (phone.agents.len() > 1).then_some(()));
        spike.agents.clone_from(&phone.agents);
        let mut table: Vec<(&str, Vec<Outcome>)> = Vec::new();
        for agent in agents {
            let outcomes = if phone.agents.iter().any(|ready| ready == agent) {
                let mut run =
                    Run { phone: &mut phone, spike: &mut spike, agent, repo: &repo, pane: None, assistant: None };
                SCENARIOS
                    .iter()
                    .map(|scenario| {
                        if only.is_some_and(|only| !only.iter().any(|name| name == scenario)) {
                            return Outcome::NotSupported("not asked for".into());
                        }
                        eprintln!("{agent}: {scenario}…");
                        let outcome = run.scenario(scenario);
                        eprintln!(
                            "{agent}: {scenario} {}{}",
                            outcome.mark(),
                            outcome.reason().map(|reason| format!(" ({reason})")).unwrap_or_default()
                        );
                        outcome
                    })
                    .collect()
            } else {
                vec![Outcome::NotSupported("not installed or not signed in".into()); SCENARIOS.len()]
            };
            table.push((agent, outcomes));
        }
        Ok(table)
    })();
    let _ = spike.child.kill();
    let _ = spike.child.wait();
    if let Some(udid) = &spike.simulator {
        delete_simulator(udid);
    }
    let table = result?;
    print_table(&table);
    Ok(table.iter().any(|(_, outcomes)| outcomes.iter().any(|outcome| matches!(outcome, Outcome::Fail(_)))))
}

/// Takes the run's folder out of the agents' trusted folders when the run ends.
struct Forget {
    configs: Option<trust::Configs>,
    root: PathBuf,
}

impl Drop for Forget {
    fn drop(&mut self) {
        if let Some(configs) = &self.configs {
            configs.forget(&trust::within(&self.root));
        }
    }
}

fn print_table(table: &[(&str, Vec<Outcome>)]) {
    let mut out = String::new();
    let _ = write!(out, "{:<8}", "");
    for scenario in SCENARIOS {
        let _ = write!(out, " {scenario:<12}");
    }
    out.push('\n');
    for (agent, outcomes) in table {
        let _ = write!(out, "{agent:<8}");
        for outcome in outcomes {
            let _ = write!(out, " {:<12}", outcome.mark());
        }
        out.push('\n');
    }
    for (agent, outcomes) in table {
        for (scenario, outcome) in SCENARIOS.iter().zip(outcomes) {
            if let Some(reason) = outcome.reason() {
                let _ = writeln!(out, "{agent} {scenario}: {} {reason}", outcome.mark());
            }
        }
    }
    print!("{out}");
}
