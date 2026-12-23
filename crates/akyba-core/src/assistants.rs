//! Assistants: helpers you make in Akyba that watch your sources (mail, chat, a tracker, a
//! calendar) through the MCP servers their agent already has, tell you at once only what is urgent, gather
//! the rest into a digest, and talk with you in one continuous thread. Each runs headless on the
//! agent you pick for it (Claude Code, Codex or Antigravity) and any model that agent offers, and
//! every call it makes is put to Akyba first, where its tool is allowed, held for you, or off.
//!
//! An assistant lives in its own folder under Akyba's data folder, outside every repository
//! ([`home`]). What it is told on every run is built in [`frame`]; how each agent is run and read
//! is [`engine`]; what it watches is fetched and split without a model ([`items`], [`watch`]);
//! which servers its agent has is [`servers`], asked of the agent through [`reach`]; what it may do
//! is [`policy`] and [`gateway`]; what it learns from you is [`learning`]; what it says later is
//! [`reminders`]; everything it does on its own, as
//! one list, is [`jobs`], and what you said it does, as it was before, [`versions`]; when it stands on screen, and where, is [`on_screen`] and [`places`]; and [`service`]
//! ties them together for the app, which only adds a timer, a socket and the network.

pub mod bundle;
pub mod canary;
pub mod catalogue;
pub mod commands;
pub mod desk;
pub mod engine;
pub mod examples;
pub mod frame;
pub mod gateway;
pub mod held;
pub mod home;
pub mod items;
pub mod job_runs;
pub mod jobs;
pub mod learning;
pub mod length;
pub mod log;
pub mod mcp;
pub mod noticing;
pub mod on_screen;
pub mod persona;
pub mod personality;
pub mod places;
pub mod policy;
pub mod reach;
pub mod reminders;
pub mod runner;
pub mod schedule;
pub mod servers;
pub mod service;
pub mod shape;
pub mod sounds;
pub mod talk;
pub mod telling;
pub mod thread;
pub mod versions;
pub mod watch;
pub mod wire;

use serde::{Deserialize, Serialize};

use crate::agents::Agent;
use crate::agents::routines::{Day, Schedule};

/// One assistant's settings, as `assistant.json` holds them. Its rules, memory, thread and the
/// rest are files of their own beside it, so a long thread never rides along with the settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assistant {
    /// `asst-1797000000`, never reused.
    pub id: String,
    /// What it's called: "Spool". Editable.
    pub name: String,
    /// Which persona it wears; its art and default words come later, with the interface.
    #[serde(default)]
    pub persona: String,
    /// What runs it.
    #[serde(default)]
    pub engine: Engine,
    /// The linked Mac it runs on; `None` for this Mac, as an automation's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    /// Off pauses everything it does on its own: watching, digests, status and tasks.
    #[serde(default = "yes")]
    pub on: bool,
    /// What it watches.
    #[serde(default)]
    pub sources: Vec<Source>,
    /// The MCP servers it may use, by their key ([`servers::Found::key`]); any other is off.
    #[serde(default)]
    pub servers: Vec<String>,
    /// What you chose per tool: allowed, held for you, or off. A tool not listed has its default
    /// ([`policy::Leaves`]). A server that's off or away keeps its choices.
    #[serde(default)]
    pub tools: Vec<policy::ToolPolicy>,
    #[serde(default)]
    pub notify: NotifyPolicy,
    /// What it does on a schedule of its own.
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// The commands it may run on this Mac without asking, those it never runs, and where.
    #[serde(default, skip_serializing_if = "commands::Commands::is_empty")]
    pub commands: commands::Commands,
    /// When it was made, Unix seconds.
    #[serde(default)]
    pub created: i64,
}

fn yes() -> bool {
    true
}

/// What runs an assistant: the agent, its account and the models it talks and sorts with. The
/// same choices an automation has, with a second model for triage.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Engine {
    pub agent: Agent,
    /// The agent's account (`accounts.rs`), by its id; `None` for its default when it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The model it talks and works with; `None` for the agent's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The model that sorts what its sources bring; `None` for the agent's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage_model: Option<String>,
    /// The model that tells what its jobs' looks found; `None` for the one that sorts, a light one,
    /// since a telling is a few lines about a few messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub news_model: Option<String>,
}

impl Engine {
    /// The model a run of `kind` uses: chat answers, digests and jobs the main one, sorting and its
    /// looks the sorting one, tellings the one for news.
    #[must_use]
    pub fn model_for(&self, kind: engine::RunKind) -> Option<&str> {
        use engine::RunKind;
        match kind {
            RunKind::Triage | RunKind::Check | RunKind::Notice => self.triage_model.as_deref(),
            RunKind::Telling => self.news_model.as_deref().or(self.triage_model.as_deref()),
            RunKind::Chat | RunKind::Task | RunKind::Digest | RunKind::Status => self.model.as_deref(),
        }
    }
}

/// Something an assistant watches: one read tool of one server, called every few minutes (without a
/// model wherever its agent can), whose answer is split into items and kept only when new.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    /// The server's key.
    pub server: String,
    /// A read tool that lists what's new: `search_messages`.
    pub tool: String,
    /// Its arguments, with placeholders filled on each call: `{since}` (Unix seconds),
    /// `{since_iso}` and `{me}`.
    #[serde(default)]
    pub arguments: serde_json::Value,
    /// How often, in minutes; never under [`watch::FLOOR_MINUTES`].
    #[serde(default = "five")]
    pub every_minutes: u32,
    /// What it's called where items are shown: "Mail", "Chat".
    pub label: String,
    /// Where the items are in the answer, when splitting it as [`items::split`] does isn't enough:
    /// a JSON pointer to the array (`/data/messages`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items_at: Option<String>,
    /// The field that names an item, when it isn't one of [`items::ID_FIELDS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_field: Option<String>,
    /// More looks at the same server, for what one look doesn't cover of what the person asked: each its
    /// own tool and arguments, what it finds seen apart from the others'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Look>,
    /// What its looks cover together, in plain words: "Slack: direct messages to you and mentions of you".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub watching: String,
}

/// One more look of a source: a read tool of its server, and its arguments.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Look {
    pub tool: String,
    #[serde(default)]
    pub arguments: serde_json::Value,
}

impl Source {
    /// Each look as a source of its own, the first with this one's id and each other with `<id>.<n>`, so
    /// each keeps what it has seen apart.
    #[must_use]
    pub fn looks(&self) -> Vec<Source> {
        let first = Source { more: Vec::new(), ..self.clone() };
        let others = self.more.iter().enumerate().map(|(index, look)| Source {
            id: format!("{}.{}", self.id, index + 2),
            tool: look.tool.clone(),
            arguments: look.arguments.clone(),
            items_at: None,
            id_field: None,
            ..first.clone()
        });
        std::iter::once(first.clone()).chain(others).collect()
    }
}

fn five() -> u32 {
    5
}

/// When an assistant may tell you things.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyPolicy {
    /// When the digest of what wasn't urgent is sent.
    pub digest: Schedule,
    /// The daily status, if it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Schedule>,
    /// Hours (`["22:00", "07:00"]`) with nothing but urgent news, or nothing at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_hours: Option<[String; 2]>,
    /// In quiet hours, urgent news waits too.
    #[serde(default)]
    pub quiet_means_silent: bool,
    /// Its sounds, on or off; none follows the setting for every assistant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sounds: Option<bool>,
}

impl Default for NotifyPolicy {
    /// Every hour from 08:00 to 18:00 on weekdays, and a status at 09:00 on weekdays.
    fn default() -> Self {
        Self {
            digest: Schedule {
                days: Day::ALL[..5].to_vec(),
                at: "08:00".to_owned(),
                every: Some(1),
                until: Some("18:00".to_owned()),
            },
            status: Some(Schedule { days: Day::ALL[..5].to_vec(), at: "09:00".to_owned(), every: None, until: None }),
            quiet_hours: None,
            quiet_means_silent: false,
            sounds: None,
        }
    }
}

/// Something an assistant does on a schedule of its own: an automation without a folder or a pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
    #[serde(default = "yes")]
    pub on: bool,
}

/// A new id for an assistant made at `now` (Unix seconds), not one of `taken`.
#[must_use]
pub fn new_id(taken: &[String], now: i64) -> String {
    let mut seconds = now;
    loop {
        let id = format!("asst-{seconds}");
        if !taken.contains(&id) {
            return id;
        }
        seconds += 1;
    }
}

/// Whether `id` is one [`new_id`] could have made. An id names a folder, and can come from another
/// device, so nothing else ever becomes part of a path.
#[must_use]
pub fn is_id(id: &str) -> bool {
    id.strip_prefix("asst-").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

impl Assistant {
    /// What keeps it from being saved, in words for the person; `None` when nothing does.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("An assistant needs a name.".to_owned());
        }
        let mut schedules = std::iter::once(&self.notify.digest)
            .chain(&self.notify.status)
            .chain(self.tasks.iter().map(|task| &task.schedule));
        if let Some(problem) = schedules.find_map(Schedule::problem) {
            return Some(problem.to_owned());
        }
        let times = self.notify.quiet_hours.iter().flatten();
        if times.into_iter().any(|time| chrono::NaiveTime::parse_from_str(time, "%H:%M").is_err()) {
            return Some("Quiet hours are two times, like 22:00 and 07:00.".to_owned());
        }
        let watched = self.sources.iter().find(|source| !self.servers.contains(&source.server));
        watched.map(|source| format!("{} watches {}, which it hasn't been given.", source.label, source.server))
    }

    /// A new assistant on `agent`, with nothing to watch yet.
    #[must_use]
    pub fn new(id: String, name: &str, agent: Agent, now: i64) -> Self {
        Self {
            id,
            name: name.to_owned(),
            persona: String::new(),
            engine: Engine { agent, ..Engine::default() },
            runs_on: None,
            on: true,
            sources: Vec::new(),
            servers: Vec::new(),
            tools: Vec::new(),
            notify: NotifyPolicy::default(),
            tasks: Vec::new(),
            commands: commands::Commands::default(),
            created: now,
        }
    }
}
