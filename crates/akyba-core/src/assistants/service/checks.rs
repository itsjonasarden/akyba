//! Doing an assistant's jobs, and being honest about it: one whose server is signed out, offline or refused
//! says so once, in words, and says when it works again. The person tries any of them at once from here too.

use std::collections::BTreeMap;

use serde_json::Value;

use super::live::STOPPED;
use super::{Answering, Came, Event, From, RunKind, RunResult, Service, Thread, frame, jobs};
use crate::agents::Agent;
use crate::assistants::home::{read_json, write_json};
use crate::assistants::jobs::{DIGEST, Job, STATUS, When};
use crate::assistants::policy::Leaves;
use crate::assistants::reach::Look;
use crate::assistants::reminders::short;
use crate::assistants::servers::{self, Found, State};
use crate::assistants::{Assistant, Source, items, job_runs, mcp};

/// How many looks in a row must fail before the person hears of what may pass by itself, such as a
/// network that's away.
const IN_A_ROW: u32 = 3;

/// Why a server can't be looked in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Blind {
    pub why: String,
    /// It may be over by the next look.
    pub passing: bool,
}

impl Blind {
    fn lasting(why: String) -> Self {
        Self { why, passing: false }
    }

    pub(super) fn passing(why: String) -> Self {
        Self { why, passing: true }
    }

    /// Whether the person hears of it, once it happened `failing` times in a row.
    pub(super) fn is_told(&self, failing: u32) -> bool {
        !self.passing || failing >= IN_A_ROW
    }
}

/// The server `key` names, when it can be used now.
fn usable<'a>(servers: &'a Result<Vec<Found>, String>, key: &str, agent: Agent) -> Result<&'a Found, Blind> {
    let servers = servers.as_ref().map_err(|why| Blind::passing(why.clone()))?;
    let Some(server) = servers.iter().find(|server| server.key == key) else {
        let name = servers::title_of_key(agent, key);
        return Err(Blind::lasting(format!("{} no longer has {name}.", agent.name())));
    };
    let name = servers::title(&server.name);
    match server.state {
        State::Ready => Ok(server),
        State::SignIn => {
            let how = servers::how_to_sign_in(agent, &server.agent_name);
            Err(Blind::lasting(format!("{name} isn't signed in. {how}")))
        }
        State::Offline => Err(Blind::passing(format!("{name} isn't answering in {}.", agent.name()))),
    }
}

/// Whether a source may be looked at now.
pub(super) fn watchable(
    servers: &Result<Vec<Found>, String>,
    leaves: &Leaves,
    source: &Source,
    agent: Agent,
) -> Result<(), Blind> {
    let server = usable(servers, &source.server, agent)?;
    let tool = server.tools.iter().find(|tool| tool.name == source.tool);
    if tool.is_some_and(|tool| leaves.may_watch(&source.server, tool)) {
        Ok(())
    } else {
        let name = servers::title(&server.name);
        Err(Blind::lasting(format!("what it looked with in {name} isn't there any more, or doesn't only read.")))
    }
}

/// What a job is called in a line of Akyba's.
fn name(job: &Job) -> String {
    match job.id.as_str() {
        DIGEST => "The digest".to_owned(),
        STATUS => "The daily status".to_owned(),
        _ => format!("\"{}\"", short(job.what.trim_end_matches('.'))),
    }
}

fn sentence(why: &str) -> String {
    let why = why.trim();
    if why.ends_with(['.', '!', '?']) { why.to_owned() } else { format!("{why}.") }
}

impl Service {
    /// Says, once, that a job can't do its work and why, and once that it works again.
    pub(super) fn report(&self, assistant: &Assistant, job: &Job, why: Option<&str>, now: i64) {
        let words = self.with_files(&assistant.id, |home| {
            if !home.settings().exists() {
                return None;
            }
            let mut troubles: BTreeMap<String, String> = read_json(&home.troubles()).unwrap_or_default();
            let words = match (why, troubles.contains_key(&job.id)) {
                (Some(why), false) => {
                    troubles.insert(job.id.clone(), why.to_owned());
                    format!("{} didn't work: {} You'll hear here once it works again.", name(job), sentence(why))
                }
                (None, true) => {
                    troubles.remove(&job.id);
                    format!("{} works again.", name(job))
                }
                _ => return None,
            };
            write_json(&home.troubles(), &troubles).ok().map(|()| words)
        });
        if let Some(words) = words {
            self.note(assistant, &words, now);
        }
    }

    /// Runs a job's turn. One whose server can't be used runs none: a model could only guess.
    pub(super) fn run_job(&self, assistant: &Assistant, job: &Job, now: i64) -> RunResult {
        if let Some(need) = job.needs.as_ref().filter(|need| need.is_met(assistant)) {
            let servers = self.look(assistant, Look::Fresh);
            if let Err(blind) = usable(&servers, &need.key, assistant.engine.agent) {
                return RunResult { error: Some(blind.why), ..RunResult::default() };
            }
        }
        let (kind, prompt) = match &job.when {
            When::Status(_) => (RunKind::Status, frame::status_prompt().to_owned()),
            When::Reminder(reminder) => (RunKind::Task, reminder.prompt(now)),
            _ => (RunKind::Task, frame::job_prompt(&job.what, &job.why)),
        };
        let mut result = self.turn(assistant, kind, &prompt, None, now);
        job_runs::honest(&mut result);
        result
    }

    /// Writes a job's answer in the thread, unless it says there's nothing to tell; what came of the run is
    /// kept either way, and one that didn't work is told once.
    pub(super) fn post_job(&self, assistant: &Assistant, job: &Job, result: &RunResult, now: i64) {
        let came = Came::of(result);
        let ran = result.commands.clone();
        self.with_files(&assistant.id, |home| jobs::note_run_with(home, &job.id, came.clone(), ran, now));
        match (&came, &result.error) {
            (_, Some(why)) if why == STOPPED => self.note(assistant, "Stopped.", now),
            (_, Some(why)) => self.report(assistant, job, Some(why), now),
            (Came::Nothing { .. }, _) => {
                self.report(assistant, job, None, now);
                // Its row and its runs show it; the thread and the screen stay quiet.
                self.changed(&assistant.id);
            }
            _ => {
                self.report(assistant, job, None, now);
                self.post_answer(assistant, result, None, None, now);
            }
        }
    }

    /// The person tries a job: it runs once, now, and what comes of it is said in the conversation, also when
    /// that's nothing. Its times stay, and what it would change is held as always. Blocks for as long as
    /// that takes.
    ///
    /// # Errors
    /// Why it can't run, in words.
    pub fn try_job(&self, id: &str, job: &str, now: i64) -> Result<(), String> {
        let assistant = self.get(id).ok_or("There's no such assistant.")?;
        let job = self.jobs(id).into_iter().find(|known| known.id == job).ok_or("That job isn't there any more.")?;
        if let Some(need) = job.waits_for(&assistant) {
            let why = format!("It waits until {} is on.", need.name);
            self.ask_to_connect(&assistant, need, now);
            return Err(why);
        }
        let _answering = Answering::of(self, &assistant.id);
        let mut ran = Vec::new();
        let came = match &job.when {
            When::Quiet { .. } => return Err("Quiet hours have nothing to try.".to_owned()),
            When::Comes(None) => return Err("It isn't set up yet. Ask for it in the conversation.".to_owned()),
            When::Comes(Some(source)) => self.look_now(&assistant, source, now),
            When::Digest(_) => {
                if self.digest(&assistant, now) {
                    Came::told("what came in")
                } else {
                    Came::Nothing { why: "nothing came in since the last one".to_owned() }
                }
            }
            When::Reminder(reminder) if !reminder.fresh => {
                let said = self.with_files(id, |home| {
                    Thread::at(&home.thread()).say(From::Assistant, &reminder.text, None, None, now).ok()
                });
                if let Some(message) = said {
                    self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
                }
                Came::told(&reminder.text)
            }
            _ => {
                let result = self.run_job(&assistant, &job, now);
                let came = Came::of(&result);
                if matches!(came, Came::Told { .. }) {
                    self.post_answer(&assistant, &result, None, None, now);
                }
                ran.clone_from(&result.commands);
                came
            }
        };
        match &came {
            Came::Told { .. } => self.report(&assistant, &job, None, now),
            Came::Nothing { why } => {
                self.report(&assistant, &job, None, now);
                let why = if why.is_empty() { String::new() } else { format!(": {}", why.trim_end_matches('.')) };
                self.note(&assistant, &format!("Tried {}. Nothing to say{why}.", lowered(&name(&job))), now);
            }
            Came::Failed { why } if why == STOPPED => self.note(&assistant, "Stopped.", now),
            // Said each time it's tried: they're waiting for it.
            Came::Failed { why } => {
                self.note(&assistant, &format!("{} didn't work: {}", name(&job), sentence(why)), now);
            }
        }
        self.with_files(id, |home| jobs::note_run_with(home, &job.id, came, ran, now));
        self.changed(id);
        Ok(())
    }

    /// Looks once at what a job watches, and says what's there. What's new since the last look stays new.
    fn look_now(&self, assistant: &Assistant, source: &Source, now: i64) -> Came {
        let who = self.who(assistant);
        let servers = self.look(assistant, Look::Fresh);
        if let Err(blind) = watchable(&servers, &self.may(&assistant.id).leaves(), source, who.agent) {
            return Came::Failed { why: blind.why };
        }
        let me = self.me.lock().expect("not poisoned").clone();
        let arguments: Value = items::fill(&source.arguments, now - 86_400, &me);
        let called = match self.upstream.call(&who, &source.server, &source.tool, &arguments) {
            Ok(called) => called,
            Err(why) => return Came::Failed { why },
        };
        self.note_carried(assistant, called.usage, now);
        if mcp::is_error(&called.result) {
            return Came::Failed { why: super::first_line(&mcp::result_text(&called.result)) };
        }
        let there = items::split(&called.result, &source.label, source.items_at.as_deref(), source.id_field.as_deref());
        let words = match there.as_slice() {
            [] => format!("Looked in {}: nothing there now.", source.label),
            [one] => format!("Looked in {}: \"{}\" is there now.", source.label, short(&one.title)),
            [first, ..] => {
                format!("Looked in {}: {} there now, such as \"{}\".", source.label, there.len(), short(&first.title))
            }
        };
        self.note(assistant, &format!("{words} You're told of what's new, as it comes."), now);
        Came::told(&words)
    }
}

/// "the digest", inside a sentence.
fn lowered(name: &str) -> String {
    name.strip_prefix("The ").map_or_else(|| name.to_owned(), |rest| format!("the {rest}"))
}
