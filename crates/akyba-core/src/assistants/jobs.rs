//! What an assistant does on its own, as one list of jobs in plain words: what, when, and the server it
//! needs ("Weekdays at 09:00: what's on my ClickUp list", "As it comes: tell me when someone waits on
//! my review", "Quiet from 22:00 to 07:00"). What runs them is what always did: tasks, watched sources,
//! the digest, the daily status and quiet hours in the settings, and repeating reminders. This is one way
//! to see and change them all, and keeps what the settings have no place for (`jobs.json`): the words,
//! whose words asked, the server a job waits for, and whether it's paused. An Akyba from before jobs
//! leaves that file alone, and runs what the settings say.
//!
//! The assistant sets, changes and stops jobs itself, as it does reminders: only in a turn the
//! person's own message started, quoting their words. No mail, ticket, tool's answer or scheduled run can,
//! and no job switches a server on or loosens a tool's permission.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::TimeZone as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::home::{read_json, write_json};
use super::learning::{Refusal, normalised};
use super::policy::{Leaves, Tool};
use super::reminders::{Reminder, Reminders, day, read_time, said, short};
use super::servers::{self, Found, State};
use super::{Assistant, NotifyPolicy, Source, Task};
use crate::agents::Agent;
use crate::agents::routines::{Day, Schedule};

/// The jobs there's one of at most, by their id.
pub const DIGEST: &str = "digest";
pub const STATUS: &str = "status";
pub const QUIET: &str = "quiet";

/// How many an assistant may have.
pub const MOST: usize = 30;

/// The longest a job's words may be, in characters.
pub const LONGEST: usize = 600;

/// How many changes can still be undone.
const UNDOABLE: usize = 50;

/// Whose words a job came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// "What it does": it goes when its words go from there.
    Text,
    /// Something the person asked in the conversation.
    Chat,
    /// Set by hand, or there from before jobs.
    #[default]
    Hand,
}

/// A server a job can't do without.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    /// Its key, as the settings name it.
    pub key: String,
    /// What it's called: "ClickUp".
    pub name: String,
}

impl Need {
    /// Whether `assistant` may use it. By its name too: on another agent its key is another.
    #[must_use]
    pub fn is_met(&self, assistant: &Assistant) -> bool {
        let agent = assistant.engine.agent;
        assistant.servers.iter().any(|key| *key == self.key || servers::title_of_key(agent, key) == self.name)
    }
}

/// When a job's turn comes, and what runs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// At its times, a turn does what it says.
    Times(Schedule),
    /// When something new comes in from what it watches; `None` until its server is on.
    Comes(Option<Source>),
    /// The digest of what came in.
    Digest(Schedule),
    /// The daily status.
    Status(Schedule),
    /// Hours with nothing said on its own; `urgent` lets what can't wait through.
    Quiet { from: String, until: String, urgent: bool },
    /// A reminder, once or repeating.
    Reminder(Reminder),
}

/// One job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    /// What it does, in plain words. Quiet hours have none: their time says it.
    pub what: String,
    pub when: When,
    /// Off, it's paused.
    pub on: bool,
    /// When a paused one goes on again by itself, Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    pub from: Origin,
    /// The person's words that asked for it; empty when nobody's did.
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Need>,
}

/// What `jobs.json` keeps of a job beside what runs it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each its own fact in the file, most of them seldom there")]
struct Note {
    what: String,
    from: Origin,
    why: String,
    needs: Option<Need>,
    paused: bool,
    until: Option<i64>,
    /// It's to watch something, once its server is on: this, or what the assistant then picks.
    waits: bool,
    source: Option<Source>,
    /// The assistant was asked to finish it, once its server came on.
    asked: bool,
    /// There's none: of the digest, which the settings always have a schedule for.
    none: bool,
}

/// A change that can be undone: the job as it was, or none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Change {
    number: u64,
    job: String,
    before: Option<Job>,
}

/// `jobs.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    notes: BTreeMap<String, Note>,
    /// How many were ever made: an id is never used again.
    made: u64,
    /// How many changes were ever made.
    changed: u64,
    changes: Vec<Change>,
}

/// What the model asks for, as `akyba__set_job` takes it. What it leaves out stays as it is in the job
/// it changes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Wanted {
    /// The job it changes; none for a new one.
    pub id: Option<String>,
    pub what: Option<String>,
    pub when: Option<Kind>,
    pub days: Vec<Day>,
    pub at: Option<String>,
    pub every_hours: Option<u32>,
    pub until: Option<String>,
    pub urgent_comes_through: Option<bool>,
    pub needs: Option<String>,
    /// One look, or several when one doesn't cover all the person asked for.
    pub watch: Option<Watches>,
    /// What the looks cover together, in plain words.
    pub watching: Option<String>,
    pub paused: Option<bool>,
    pub pause_until: Option<String>,
    /// The person's words that ask for it, exactly.
    pub quote: String,
}

/// The kinds of job a model names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    AtTimes,
    AsItComes,
    /// The digest.
    Digest,
    Quiet,
}

/// What a job watches: a read tool that lists what's new.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub tool: String,
    pub arguments: Value,
    pub label: String,
}

/// One look or several, as a model gives them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Watches {
    One(Watch),
    Several(Vec<Watch>),
}

impl Watches {
    fn all(&self) -> &[Watch] {
        match self {
            Self::One(watch) => std::slice::from_ref(watch),
            Self::Several(watches) => watches,
        }
    }
}

/// What a wanted job is checked against.
pub struct Around<'a> {
    pub assistant: &'a Assistant,
    pub servers: &'a [Found],
    pub leaves: &'a Leaves<'a>,
    /// How often a server is looked at, in minutes, by its key.
    pub every: &'a dyn Fn(&str) -> u32,
    /// On the person's clock.
    pub now: chrono::DateTime<chrono::Local>,
}

/// A server a job needs that isn't on: what the person can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// The person can switch it on.
    Off(Need),
    /// It has to be signed in to, or isn't answering, at its agent: in words.
    Elsewhere(String),
}

/// The server of `servers` a person or a model means by `words`: "ClickUp", its key, or as its agent
/// calls it.
#[must_use]
pub fn find_server<'a>(servers: &'a [Found], words: &str) -> Option<&'a Found> {
    let plain = |text: &str| text.chars().filter(|letter| letter.is_alphanumeric()).collect::<String>().to_lowercase();
    let words = plain(words);
    let names = |found: &Found| [plain(&found.key), plain(&found.name), plain(&found.agent_name)];
    servers.iter().find(|found| !words.is_empty() && names(found).contains(&words))
}

/// A server's name for a person.
#[must_use]
pub fn need(found: &Found) -> Need {
    Need { key: found.key.clone(), name: servers::title(&found.name) }
}

/// Every server its agent has, for a model to name in a job.
#[must_use]
pub fn servers_listed(servers: &[Found], assistant: &Assistant) -> String {
    let agent = assistant.engine.agent;
    let lines = servers.iter().map(|server| {
        let how = match server.state {
            State::SignIn => format!("needs signing in. {}", servers::how_to_sign_in(agent, &server.agent_name)),
            State::Offline => format!("isn't answering in {} now", agent.name()),
            State::Ready if assistant.servers.contains(&server.key) => "on".to_owned(),
            State::Ready => "off: name it in needs, and the person is asked to switch it on".to_owned(),
        };
        format!("- {}: {how}", servers::title(&server.name))
    });
    let lines: Vec<String> = lines.collect();
    if lines.is_empty() { "None.".to_owned() } else { lines.join("\n") }
}

/// The words of a job that has none of its own: one from before jobs.
fn default_words(when: &When) -> String {
    match when {
        When::Digest(_) => "what came in, in one message".to_owned(),
        When::Status(_) => "what needs me today and what I'm waiting on".to_owned(),
        When::Comes(Some(source)) => format!("what's new in {}", source.label),
        When::Reminder(reminder) => reminder.name(),
        When::Times(_) | When::Comes(None) | When::Quiet { .. } => String::new(),
    }
}

/// A capital that only starts a sentence made small; a day's name keeps its own.
pub(super) fn mid_sentence(words: &str) -> String {
    let small = ["Every ", "Weekdays", "Weekends", "As it", "Quiet "].iter().any(|start| words.starts_with(start));
    let mut words = words.to_owned();
    if small {
        words[..1].make_ascii_lowercase();
    }
    words
}

impl Job {
    /// A new job that does `what` on `days` at `at`; none when that's no time.
    #[must_use]
    pub fn at_times(what: &str, days: &[Day], at: &str) -> Option<Self> {
        let wanted = Wanted { days: days.to_vec(), at: Some(at.to_owned()), ..Wanted::default() };
        Some(Self {
            id: String::new(),
            what: what.to_owned(),
            when: When::Times(wanted.schedule(None).ok()?),
            on: true,
            until: None,
            from: Origin::Chat,
            why: String::new(),
            needs: None,
        })
    }

    /// Whether it can be run at once: it does something, and nothing it needs is off.
    #[must_use]
    pub fn can_be_tried(&self, assistant: &Assistant) -> bool {
        self.waits_for(assistant).is_none() && !matches!(self.when, When::Quiet { .. } | When::Comes(None))
    }

    /// When, in words: "Weekdays at 09:00", "As it comes", "Quiet from 22:00 to 07:00".
    #[must_use]
    pub fn when_words(&self, now: i64) -> String {
        match &self.when {
            When::Times(schedule) | When::Digest(schedule) | When::Status(schedule) => schedule.describe(),
            When::Comes(Some(source)) => match super::watch::interval(source) {
                1 => "As it comes, checks every minute".to_owned(),
                every => format!("As it comes, checks every {every} minutes"),
            },
            When::Comes(None) => "As it comes".to_owned(),
            When::Quiet { from, until, urgent: false } => format!("Quiet from {from} to {until}"),
            When::Quiet { from, until, urgent: true } => {
                format!("Quiet from {from} to {until}, except for what's urgent")
            }
            When::Reminder(reminder) => {
                let when = reminder.when(now);
                let mut letters = when.chars();
                letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
            }
        }
    }

    /// The whole job on a line: "Weekdays at 09:00: what's on my ClickUp list".
    #[must_use]
    pub fn line(&self, now: i64) -> String {
        let when = self.when_words(now);
        if self.what.is_empty() { when } else { format!("{when}: {}", self.what) }
    }

    /// The same without when a repeating reminder comes next, which moves on by itself.
    #[must_use]
    pub fn lasting_line(&self) -> String {
        let when = self.when_words(0);
        let when = when.split(", next ").next().unwrap_or_default();
        if self.what.is_empty() { when.to_owned() } else { format!("{when}: {}", self.what) }
    }

    /// The same inside a sentence: "weekdays at 09:00, what's on my ClickUp list".
    #[must_use]
    pub fn told(&self, now: i64) -> String {
        let when = mid_sentence(&self.when_words(now));
        if self.what.is_empty() { when } else { format!("{when}, {}", self.what.trim_end_matches('.')) }
    }

    /// That it's paused, and until when: "Paused until Mon 28 Dec". `None` while it's on.
    #[must_use]
    pub fn paused_words(&self, now: i64) -> Option<String> {
        if self.on {
            return None;
        }
        let local = |time| chrono::Local.timestamp_opt(time, 0).single();
        let until = self.until.and_then(|until| Some((local(until)?, local(now)?)));
        Some(until.map_or_else(
            || "Paused".to_owned(),
            |(until, now)| {
                let midnight = until.time() == chrono::NaiveTime::MIN;
                format!("Paused until {}", if midnight { day(&until, &now) } else { said(&until, &now) })
            },
        ))
    }

    /// What it watches, in plain words: "Slack: direct messages to you and mentions of you".
    #[must_use]
    pub fn watching(&self) -> Option<&str> {
        match &self.when {
            When::Comes(Some(source)) if !source.watching.is_empty() => Some(&source.watching),
            _ => None,
        }
    }

    /// The server it waits for before it can do anything.
    #[must_use]
    pub fn waits_for<'a>(&'a self, assistant: &Assistant) -> Option<&'a Need> {
        self.needs.as_ref().filter(|need| !need.is_met(assistant))
    }

    /// Its times, for the ones that have them.
    #[must_use]
    pub fn schedule(&self) -> Option<&Schedule> {
        match &self.when {
            When::Times(schedule) | When::Digest(schedule) | When::Status(schedule) => Some(schedule),
            _ => None,
        }
    }
}

impl Kept {
    #[must_use]
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_json(path, self)
    }

    /// What a new assistant starts with: nothing on its own. Its settings always have a digest's
    /// schedule, so this says there's no digest.
    #[must_use]
    pub fn nothing_yet() -> Self {
        let mut kept = Self::default();
        kept.notes.insert(DIGEST.to_owned(), Note { none: true, ..Note::default() });
        kept
    }

    /// What of this someone else is given with the assistant: not the person's words.
    #[must_use]
    pub fn shared(&self) -> Self {
        let mut shared = Self { made: self.made, ..Self::default() };
        shared.notes.clone_from(&self.notes);
        for note in shared.notes.values_mut() {
            note.why = String::new();
        }
        shared
    }

    /// The digest was set in the settings themselves, by an Akyba from before jobs: there is one.
    pub fn digest_was_set(&mut self) {
        if let Some(note) = self.notes.get_mut(DIGEST) {
            (note.none, note.paused) = (false, false);
        }
    }

    fn job(&self, id: &str, when: When, on: bool) -> Job {
        let note = self.notes.get(id).cloned().unwrap_or_default();
        let what = if note.what.is_empty() { default_words(&when) } else { note.what };
        Job {
            id: id.to_owned(),
            what,
            when,
            on: on && !note.paused,
            until: note.until,
            from: note.from,
            why: note.why,
            needs: note.needs,
        }
    }

    /// Whether there's a digest because it was asked for: set as a job, or, from before jobs, at other
    /// times than the hourly one every assistant had then by default, which made digests nobody wanted.
    fn asked_for_digest(&self, assistant: &Assistant) -> bool {
        if let Some(note) = self.notes.get(DIGEST) {
            !note.none
        } else {
            let digest = &assistant.notify.digest;
            !digest.days.is_empty() && *digest != NotifyPolicy::default().digest
        }
    }

    /// Every job: what comes as it comes, what has its times, reminders, and quiet hours last.
    #[must_use]
    #[profiling::function]
    pub fn jobs(&self, assistant: &Assistant, reminders: &Reminders) -> Vec<Job> {
        let notify = &assistant.notify;
        let mut jobs: Vec<Job> = Vec::new();
        for source in &assistant.sources {
            jobs.push(self.job(&source.id, When::Comes(Some(source.clone())), true));
        }
        for (id, note) in self.notes.iter().filter(|(_, note)| note.waits) {
            jobs.push(self.job(id, When::Comes(note.source.clone()), true));
        }
        for task in &assistant.tasks {
            let mut job = self.job(&task.id, When::Times(task.schedule.clone()), task.on);
            if job.what.is_empty() {
                job.what.clone_from(&task.prompt);
            }
            jobs.push(job);
        }
        if self.asked_for_digest(assistant) {
            jobs.push(self.job(DIGEST, When::Digest(notify.digest.clone()), true));
        }
        if let Some(status) = &notify.status {
            jobs.push(self.job(STATUS, When::Status(status.clone()), true));
        }
        for reminder in &reminders.waiting {
            jobs.push(Job {
                id: reminder.id.clone(),
                what: if reminder.fresh { reminder.text.clone() } else { reminder.name() },
                when: When::Reminder(reminder.clone()),
                on: !reminder.paused,
                until: reminder.paused_until,
                from: Origin::Chat,
                why: reminder.why.clone(),
                needs: None,
            });
        }
        if let Some([from, until]) = &notify.quiet_hours {
            let when =
                When::Quiet { from: from.clone(), until: until.clone(), urgent: !assistant.notify.quiet_means_silent };
            jobs.push(self.job(QUIET, when, true));
        }
        jobs
    }

    /// The settings as they run now: without what's paused, or waits for a server that's off. Never
    /// saved: a digest there isn't has no days in it.
    #[must_use]
    #[profiling::function]
    pub fn in_force(&self, assistant: &Assistant) -> Assistant {
        let mut now = assistant.clone();
        let rests = |id: &str| {
            self.notes.get(id).is_some_and(|note| {
                note.paused || note.none || note.needs.as_ref().is_some_and(|need| !need.is_met(assistant))
            })
        };
        now.sources.retain(|source| !rests(&source.id));
        for task in &mut now.tasks {
            task.on &= !rests(&task.id);
        }
        if rests(DIGEST) || !self.asked_for_digest(assistant) {
            now.notify.digest.days.clear();
        }
        if rests(STATUS) {
            now.notify.status = None;
        }
        if rests(QUIET) {
            now.notify.quiet_hours = None;
        }
        now
    }

    /// Puts a job in the place of the one with its id, or with the others. A reminder has a file of
    /// its own, and isn't put here.
    pub fn put(&mut self, assistant: &mut Assistant, job: &Job) {
        self.take(assistant, &job.id);
        let id = job.id.clone();
        let mut note = Note {
            what: job.what.clone(),
            from: job.from,
            why: job.why.clone(),
            needs: job.needs.clone(),
            paused: !job.on,
            until: job.until.filter(|_| !job.on),
            ..Note::default()
        };
        match &job.when {
            When::Times(schedule) => {
                note.paused = false;
                let (name, prompt) = (short(&job.what), job.what.clone());
                assistant.tasks.push(Task { id: id.clone(), name, prompt, schedule: schedule.clone(), on: job.on });
            }
            When::Comes(Some(source)) => {
                let source = Source { id: id.clone(), ..source.clone() };
                if assistant.servers.contains(&source.server) {
                    assistant.sources.push(source);
                } else {
                    (note.waits, note.source) = (true, Some(source));
                }
            }
            When::Comes(None) => note.waits = true,
            When::Digest(schedule) => assistant.notify.digest = schedule.clone(),
            When::Status(schedule) => assistant.notify.status = Some(schedule.clone()),
            When::Quiet { from, until, urgent } => {
                assistant.notify.quiet_hours = Some([from.clone(), until.clone()]);
                assistant.notify.quiet_means_silent = !urgent;
            }
            When::Reminder(_) => return,
        }
        self.notes.insert(id, note);
    }

    /// Takes a job away.
    pub fn take(&mut self, assistant: &mut Assistant, id: &str) {
        self.notes.remove(id);
        assistant.tasks.retain(|task| task.id != id);
        assistant.sources.retain(|source| source.id != id);
        match id {
            DIGEST => drop(self.notes.insert(DIGEST.to_owned(), Note { none: true, ..Note::default() })),
            STATUS => assistant.notify.status = None,
            QUIET => assistant.notify.quiet_hours = None,
            _ => {}
        }
    }

    /// Has the jobs go on whose pause ended by `now`; whether there were any.
    pub fn resume(&mut self, assistant: &mut Assistant, now: i64) -> bool {
        let mut any = false;
        for (id, note) in &mut self.notes {
            if note.until.take_if(|until| *until <= now).is_some() {
                (any, note.paused) = (true, false);
                for task in assistant.tasks.iter_mut().filter(|task| task.id == *id) {
                    task.on = true;
                }
            }
        }
        any
    }

    /// A new job's id.
    pub fn new_id(&mut self) -> String {
        self.made += 1;
        format!("j{}", self.made)
    }

    /// Notes a change that can be undone, by the number its line has.
    pub fn note_change(&mut self, job: &str, before: Option<Job>) -> u64 {
        self.changed += 1;
        self.changes.push(Change { number: self.changed, job: job.to_owned(), before });
        let past = self.changes.len().saturating_sub(UNDOABLE);
        self.changes.drain(..past);
        self.changed
    }

    /// The changes of `job` before change `number`.
    #[must_use]
    pub fn lines_before(&self, job: &str, number: u64) -> Vec<u64> {
        let earlier = self.changes.iter().filter(|change| change.job == job && change.number < number);
        earlier.map(|change| change.number).collect()
    }

    /// Undoes change `number`: its job is as it was before. Both its id and what it was are answered,
    /// since a reminder's file is another. Only the last change of a job can be.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn undo(&mut self, assistant: &mut Assistant, number: u64) -> Result<(String, Option<Job>), String> {
        let gone = "That can't be undone any more.";
        let at = self.changes.iter().position(|change| change.number == number).ok_or(gone)?;
        let job = self.changes[at].job.clone();
        if self.changes[at + 1..].iter().any(|later| later.job == job) {
            return Err("That job changed since.".to_owned());
        }
        let change = self.changes.remove(at);
        self.take(assistant, &job);
        if let Some(before) = &change.before {
            self.put(assistant, before);
        }
        Ok((job, change.before))
    }

    /// Starts the jobs that know what to watch and whose server came on; whether there were any.
    pub fn start(&mut self, assistant: &mut Assistant) -> bool {
        let before = assistant.sources.len();
        for note in self.notes.values_mut().filter(|note| note.waits) {
            if let Some(source) = note.source.take_if(|source| assistant.servers.contains(&source.server)) {
                note.waits = false;
                assistant.sources.push(source);
            }
        }
        assistant.sources.len() > before
    }

    /// The jobs whose server is on now and which still don't know what to watch, if the assistant
    /// wasn't asked to finish them yet; they count as asked from here on.
    pub fn to_finish(&mut self, assistant: &Assistant) -> Vec<Job> {
        let mut ready = Vec::new();
        for (id, note) in &mut self.notes {
            let waits = note.waits && note.source.is_none() && !note.asked && !note.paused;
            if waits && note.needs.as_ref().is_some_and(|need| need.is_met(assistant)) {
                note.asked = true;
                ready.push(id.clone());
            }
        }
        ready.iter().map(|id| self.job(id, When::Comes(None), true)).collect()
    }
}

/// The jobs whose words were in "What it does" and aren't in `text`, its new words.
#[must_use]
pub fn no_longer_asked(jobs: &[Job], text: &str) -> Vec<Job> {
    let text = normalised(text);
    let stands = |job: &Job| !job.why.is_empty() && text.contains(&normalised(&job.why));
    jobs.iter().filter(|job| job.from == Origin::Text && !stands(job)).cloned().collect()
}

/// The jobs as a model is told them, a line each with its id.
#[must_use]
#[profiling::function]
pub fn listed(jobs: &[Job], assistant: &Assistant, now: i64) -> String {
    list(jobs, assistant, now, false)
}

/// The same for the frame, without when a reminder comes next: the frame stays the same from turn to
/// turn, so the model's cache keeps it.
#[must_use]
#[profiling::function]
pub fn in_frame(jobs: &[Job], assistant: &Assistant, now: i64) -> String {
    list(jobs, assistant, now, true)
}

fn list(jobs: &[Job], assistant: &Assistant, now: i64, lasting: bool) -> String {
    if jobs.is_empty() {
        return "None yet.".to_owned();
    }
    let lines = jobs.iter().map(|job| {
        let paused = job.paused_words(now).map(|words| format!(" ({})", words.to_lowercase())).unwrap_or_default();
        let waits = job.waits_for(assistant).map(|need| format!(" (waits until {} is on)", need.name));
        let from = match job.from {
            Origin::Text => " (from what they wrote that you do)",
            Origin::Chat => " (asked in the conversation)",
            Origin::Hand => "",
        };
        let line = if lasting { job.lasting_line() } else { job.line(now) };
        format!("- [{}] {line}{paused}{}{from}", job.id, waits.unwrap_or_default())
    });
    lines.collect::<Vec<_>>().join("\n")
}

impl Wanted {
    /// The job this asks for, over `before` when it changes one, and what the person has to do for the
    /// server it needs.
    ///
    /// # Errors
    /// Why it's refused, for the model.
    pub fn job(&self, before: Option<&Job>, around: &Around) -> Result<(Job, Option<Missing>), Refusal> {
        let mut job = before.cloned().unwrap_or_else(|| Job {
            id: String::new(),
            what: String::new(),
            when: When::Comes(None),
            on: true,
            until: None,
            from: Origin::Chat,
            why: String::new(),
            needs: None,
        });
        if let Some(what) = self.what.as_deref().map(str::trim).filter(|what| !what.is_empty()) {
            if what.chars().count() > LONGEST {
                return Err(format!("Say what it does in under {LONGEST} characters."));
            }
            // The status has its own words; others make it a job like any.
            if let (When::Status(schedule), true) = (&job.when, what != job.what) {
                (job.id, job.when) = (String::new(), When::Times(schedule.clone()));
            }
            what.clone_into(&mut job.what);
        }
        self.pause(&mut job, around.now)?;
        let kind = self
            .when
            .or_else(|| before.is_none().then_some(if self.watch.is_some() { Kind::AsItComes } else { Kind::AtTimes }));
        let kind = kind.unwrap_or(match &job.when {
            When::Times(_) | When::Status(_) | When::Reminder(_) => Kind::AtTimes,
            When::Comes(_) => Kind::AsItComes,
            When::Digest(_) => Kind::Digest,
            When::Quiet { .. } => Kind::Quiet,
        });
        if let Some(words) = self.needs.as_deref().filter(|words| !words.trim().is_empty()) {
            let Some(found) = find_server(around.servers, words) else {
                return Err(no_server(words, around));
            };
            job.needs = Some(need(found));
        }
        match kind {
            Kind::AtTimes => {
                let schedule = self.schedule(job.schedule())?;
                if job.what.is_empty() {
                    return Err("Say in what, in the person's words, what you do then.".to_owned());
                }
                job.when =
                    if matches!(job.when, When::Status(_)) { When::Status(schedule) } else { When::Times(schedule) };
            }
            Kind::Digest => {
                job.when = When::Digest(self.schedule(job.schedule())?);
                DIGEST.clone_into(&mut job.id);
                if job.what.is_empty() {
                    job.what = default_words(&job.when);
                }
            }
            Kind::Quiet => {
                let (was_from, was_until, was_urgent) = match &job.when {
                    When::Quiet { from, until, urgent } => (Some(from.clone()), Some(until.clone()), *urgent),
                    _ => (None, None, false),
                };
                let time = |given: &Option<String>, was: Option<String>| {
                    let time = given.as_ref().map(|time| time.trim().to_owned()).or(was)?;
                    chrono::NaiveTime::parse_from_str(&time, "%H:%M").ok().map(|time| time.format("%H:%M").to_string())
                };
                let (Some(from), Some(until)) = (time(&self.at, was_from), time(&self.until, was_until)) else {
                    return Err("Quiet hours have at, when they begin, and until, like 22:00 and 07:00.".to_owned());
                };
                job.when = When::Quiet { from, until, urgent: self.urgent_comes_through.unwrap_or(was_urgent) };
                QUIET.clone_into(&mut job.id);
                job.what = String::new();
            }
            Kind::AsItComes => self.comes(&mut job, around)?,
        }
        let missing = job.needs.clone().filter(|need| !need.is_met(around.assistant)).map(|need| {
            let agent = around.assistant.engine.agent;
            match around.servers.iter().find(|found| found.key == need.key) {
                Some(found) if found.state == State::SignIn => Missing::Elsewhere(format!(
                    "{} isn't signed in. {}",
                    need.name,
                    servers::how_to_sign_in(agent, &found.agent_name)
                )),
                Some(found) if found.state == State::Offline => {
                    Missing::Elsewhere(format!("{} isn't answering in {}.", need.name, agent.name()))
                }
                _ => Missing::Off(need),
            }
        });
        Ok((job, missing))
    }

    /// Pauses `job`, or has it go on, when that's asked for.
    ///
    /// # Errors
    /// When the time it's to go on at can't be.
    pub fn pause(&self, job: &mut Job, now: chrono::DateTime<chrono::Local>) -> Result<(), Refusal> {
        if let Some(until) = self.pause_until.as_deref().map(str::trim).filter(|until| !until.is_empty()) {
            // A day alone: from its first minute.
            let whole_day = chrono::NaiveDate::parse_from_str(until, "%Y-%m-%d").is_ok();
            let until = if whole_day { format!("{until} 00:00") } else { until.to_owned() };
            (job.on, job.until) = (false, Some(read_time(&until, &now)?));
        } else if let Some(paused) = self.paused {
            (job.on, job.until) = (!paused, None);
        }
        Ok(())
    }

    /// Its times: those given, over the ones it had.
    fn schedule(&self, before: Option<&Schedule>) -> Result<Schedule, Refusal> {
        let mut schedule = match (before, &self.at) {
            (Some(before), _) => before.clone(),
            (None, Some(at)) => Schedule::daily(at.trim()),
            (None, None) => return Err("Pick a time for it in at, like 09:00, and say which you picked.".to_owned()),
        };
        if let Some(at) = &self.at {
            // Another time and no word of repeating: once a day.
            at.trim().clone_into(&mut schedule.at);
            (schedule.every, schedule.until) = (self.every_hours, self.until.clone());
        } else {
            schedule.every = self.every_hours.or(schedule.every);
            schedule.until = self.until.clone().or(schedule.until);
        }
        if !self.days.is_empty() {
            schedule.days = Day::ALL.into_iter().filter(|day| self.days.contains(day)).collect();
        }
        schedule.until = schedule.until.filter(|_| schedule.every.is_some());
        schedule.problem().map_or(Ok(schedule), |problem| Err(problem.to_owned()))
    }

    /// What it watches, for a job that comes as it comes.
    fn comes(&self, job: &mut Job, around: &Around) -> Result<(), Refusal> {
        if job.what.is_empty() {
            return Err("Say in what, in the person's words, what to tell them of.".to_owned());
        }
        let Some(watch) = &self.watch else {
            if matches!(job.when, When::Comes(Some(_))) && self.needs.is_none() {
                return Ok(());
            }
            let Some(need) = &job.needs else {
                return Err(format!(
                    "Name the server it watches in needs, and the tool that lists what's new in watch. These are \
                     there:\n{}",
                    servers_listed(around.servers, around.assistant)
                ));
            };
            job.when = When::Comes(None);
            if !need.is_met(around.assistant) {
                return Ok(());
            }
            let found = around.servers.iter().find(|found| found.key == need.key);
            return Err(format!(
                "{} is on: say in watch which of its tools lists what's new, with its arguments. These only read: {}.",
                need.name,
                found.map(|found| readable(found, around.leaves)).unwrap_or_default()
            ));
        };
        let watches = watch.all();
        let mut looks: Vec<(String, Value)> = Vec::new();
        let mut server: Option<&Found> = None;
        for watch in watches {
            let named = servers::of_words(around.servers, &watch.tool).or_else(|| {
                let found =
                    around.servers.iter().find(|found| job.needs.as_ref().is_some_and(|need| need.key == found.key))?;
                Some((found, found.tools.iter().find(|tool| tool.name == watch.tool.trim())?.name.clone()))
            });
            let Some((found, tool)) = named else {
                return Err(format!("There's no tool {} for you. Name it as you see it.", watch.tool));
            };
            if server.is_some_and(|server| server.key != found.key) {
                return Err("One job watches one server: set another job for the other.".to_owned());
            }
            server = Some(found);
            job.needs = Some(need(found));
            if !around.assistant.servers.contains(&found.key) {
                continue;
            }
            let known = found.tools.iter().find(|known| known.name == tool);
            let Some(known) = known.filter(|known| around.leaves.may_watch(&found.key, known)) else {
                return Err(format!(
                    "{tool} isn't a tool you may watch with: it has to only read, and be allowed. These are: {}.",
                    readable(found, around.leaves)
                ));
            };
            let arguments = if watch.arguments.is_object() { watch.arguments.clone() } else { serde_json::json!({}) };
            if let Some(left_out) = left_out(known, &arguments) {
                return Err(format!("{tool} needs its {left_out} in watch's arguments."));
            }
            looks.push((tool, whole(&known.input_schema, arguments)));
        }
        let Some(found) = server else {
            return Err("Give in watch the tool that lists what's new, with its arguments.".to_owned());
        };
        if !around.assistant.servers.contains(&found.key) {
            job.when = When::Comes(None);
            return Ok(());
        }
        let Some(watching) = self.watching.as_deref().map(str::trim).filter(|words| !words.is_empty()) else {
            return Err("Say in watching, in plain words, what your looks cover together, such as \"Slack: direct \
                        messages to you and mentions of you\". First check that they cover every part of what the \
                        person asked for; where one look can't, give several in watch."
                .to_owned());
        };
        let label = watches[0].label.trim();
        let mut looks = looks.into_iter();
        let (tool, arguments) = looks.next().unwrap_or_default();
        job.when = When::Comes(Some(Source {
            id: job.id.clone(),
            server: found.key.clone(),
            tool,
            arguments,
            every_minutes: (around.every)(&found.key),
            label: if label.is_empty() { servers::title(&found.name) } else { short(label) },
            items_at: None,
            id_field: None,
            more: looks.map(|(tool, arguments)| super::Look { tool, arguments }).collect(),
            watching: short_words(watching),
        }));
        Ok(())
    }
}

/// A look's arguments asking for messages whole where the tool can give them shortened or whole: a
/// shortened one ("concise", a preview) can cut off what was said, and the assistant tells what it reads.
fn whole(schema: &Value, mut arguments: Value) -> Value {
    const SHORT: [&str; 6] = ["concise", "short", "brief", "preview", "minimal", "summary"];
    const WHOLE: [&str; 5] = ["detailed", "full", "complete", "verbose", "long"];
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        // Its schema isn't known, as Claude Code lists a plugin's tools: the short form named most often has
        // its whole one named as often.
        if let Some(fields) = arguments.as_object_mut() {
            for value in fields.values_mut().filter(|value| value.as_str() == Some("concise")) {
                *value = Value::String("detailed".to_owned());
            }
        }
        return arguments;
    };
    for (name, about) in properties {
        let choices: Vec<&str> =
            about.get("enum").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let Some(full) = choices.iter().find(|choice| WHOLE.contains(&choice.to_lowercase().as_str())) else {
            continue;
        };
        let given =
            arguments.get(name).and_then(Value::as_str).or_else(|| about.get("default").and_then(Value::as_str));
        if given.is_none_or(|given| SHORT.contains(&given.to_lowercase().as_str()))
            && let Some(fields) = arguments.as_object_mut()
        {
            fields.insert(name.clone(), Value::String((*full).to_owned()));
        }
    }
    arguments
}

/// Words cut to a line.
fn short_words(words: &str) -> String {
    const MOST: usize = 160;
    words.chars().take(MOST).collect()
}

fn no_server(words: &str, around: &Around) -> Refusal {
    let agent: Agent = around.assistant.engine.agent;
    format!(
        "{} has no {words}, so there's no such job yet. Tell the person: {} These are there:\n{}",
        agent.name(),
        servers::how_to_add(agent),
        servers_listed(around.servers, around.assistant)
    )
}

/// A required argument that isn't there.
fn left_out(tool: &Tool, arguments: &Value) -> Option<String> {
    let inputs = servers::inputs(&tool.input_schema);
    inputs.into_iter().find(|input| input.required && arguments.get(&input.name).is_none()).map(|input| input.name)
}

/// The tools of a server something may be watched with, for a model.
fn readable(found: &Found, leaves: &Leaves) -> String {
    const NAMED: usize = 25;
    let tools = found.tools.iter().filter(|tool| leaves.may_watch(&found.key, tool)).take(NAMED);
    let names: Vec<&str> = tools.map(|tool| tool.name.as_str()).collect();
    if names.is_empty() { "none".to_owned() } else { names.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::policy::{Known, meet};
    use crate::assistants::servers::Origin as From;
    use serde_json::json;

    fn found(name: &str, state: State) -> Found {
        let listing = [
            json!({"name": "search", "annotations": {"readOnlyHint": true}, "inputSchema": {"properties": {"query": {}}, "required": ["query"]}}),
            json!({"name": "send", "annotations": {}}),
        ];
        Found {
            key: name.to_lowercase(),
            name: name.to_owned(),
            agent_name: name.to_owned(),
            prefix: String::new(),
            origin: From::Account,
            state,
            address: None,
            tools: listing.iter().filter_map(Tool::from_listing).collect(),
        }
    }

    /// What `wanted` comes to for an assistant that has Mail on and ClickUp off.
    fn asked(wanted: Value, before: Option<&Job>) -> Result<(Job, Option<Missing>), Refusal> {
        let mut assistant = Assistant::new("asst-1".into(), "Spool", Agent::Claude, 1);
        assistant.servers = vec!["mail".into()];
        let servers = [found("Mail", State::Ready), found("ClickUp", State::Ready), found("Slack", State::SignIn)];
        let mut known = Known::new();
        meet(&mut known, &assistant.servers, &servers);
        let leaves = Leaves { given: &assistant.servers, chosen: &[], known: &known };
        let around = Around {
            assistant: &assistant,
            servers: &servers,
            leaves: &leaves,
            every: &|_| 5,
            now: chrono::Local::now(),
        };
        serde_json::from_value::<Wanted>(wanted).expect("a wanted job").job(before, &around)
    }

    #[test]
    fn a_job_is_said_in_plain_words() {
        let weekdays =
            json!({"what": "what's on my ClickUp list", "at": "09:00", "days": ["mon", "tue", "wed", "thu", "fri"]});
        let (job, missing) = asked(weekdays, None).expect("a job");
        assert_eq!(job.line(0), "Weekdays at 09:00: what's on my ClickUp list");
        assert_eq!(job.told(0), "weekdays at 09:00, what's on my ClickUp list");
        assert_eq!(missing, None, "it names no server");
        let (monday, _) = asked(json!({"what": "the week", "at": "8:00", "days": ["mon"]}), None).expect("a job");
        assert_eq!(monday.told(0), "Mon at 8:00, the week", "a day keeps its capital");
        let (quiet, _) = asked(json!({"when": "quiet", "at": "22:00", "until": "7:00"}), None).expect("quiet");
        assert_eq!((quiet.id.as_str(), quiet.line(0).as_str()), (QUIET, "Quiet from 22:00 to 07:00"));
        let (hours, _) = asked(json!({"what": "the queue", "at": "08:00", "every_hours": 2, "until": "18:00"}), None)
            .expect("a job");
        assert_eq!(hours.line(0), "Every 2 hours from 08:00 to 18:00: the queue");
    }

    /// A look asks for messages whole: a shortened form cuts off what was said.
    #[test]
    fn a_look_asks_for_messages_whole() {
        let schema = json!({"properties": {"query": {}, "response_format": {"enum": ["concise", "detailed"], "default": "concise"}}});
        let asked = |arguments: Value| whole(&schema, arguments)["response_format"].clone();
        assert_eq!(asked(json!({"query": "to:me", "response_format": "concise"})), "detailed");
        assert_eq!(asked(json!({"query": "to:me"})), "detailed", "its default is the short one");
        assert_eq!(whole(&json!({}), json!({"response_format": "concise"})), json!({"response_format": "detailed"}));
        let plain = json!({"properties": {"query": {}, "sort": {"enum": ["newest", "oldest"]}}});
        assert_eq!(whole(&plain, json!({"query": "x", "sort": "newest"})), json!({"query": "x", "sort": "newest"}));
    }

    /// The requests a real model is to be tried with, by hand since that costs tokens: what each should
    /// come to is a job Akyba takes, said as it's written there.
    #[test]
    fn what_real_requests_should_come_to_are_jobs() {
        let requests: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/assistants/requests.json")).expect("JSON");
        assert!(requests.len() >= 12);
        for request in requests {
            let says = request["says"].as_str().expect("what's said");
            let names = |key: &str| request[key].as_array().cloned().unwrap_or_default();
            let mut assistant = Assistant::new("asst-1".into(), "Spool", Agent::Claude, 1);
            let on = names("on").iter().filter_map(Value::as_str).map(str::to_lowercase).collect();
            assistant.servers = on;
            let listed = names("on").into_iter().chain(names("off"));
            let servers: Vec<Found> = listed.map(|name| found(name.as_str().expect("a name"), State::Ready)).collect();
            let mut known = Known::new();
            meet(&mut known, &assistant.servers, &servers);
            let leaves = Leaves { given: &assistant.servers, chosen: &[], known: &known };
            let now = chrono::Local::now();
            let around = Around { assistant: &assistant, servers: &servers, leaves: &leaves, every: &|_| 5, now };
            let monday = now.date_naive().iter_days().skip(1).find(|day| day.format("%a").to_string() == "Mon");
            let monday = monday.expect("a Monday").to_string();
            let job = |call: &Value, before: Option<&Job>| {
                let call = call.to_string().replace("{next monday}", &monday);
                let wanted: Wanted = serde_json::from_str(&call).expect("a wanted job");
                wanted.job(before, &around).unwrap_or_else(|why| panic!("{says}: {why}"))
            };
            let before = names("has").first().map(|call| job(call, None).0);
            for expected in names("jobs") {
                let (job, missing) =
                    job(&expected["call"], before.as_ref().filter(|_| expected["call"]["id"].is_string()));
                assert_eq!(Some(job.when_words(0).as_str()), expected["when"].as_str(), "{says}");
                assert_eq!(missing.is_some(), !names("asks_for").is_empty(), "{says}");
            }
        }
    }

    #[test]
    fn a_change_keeps_what_it_leaves_out() {
        let first = json!({"what": "what's on my list", "at": "09:00", "days": ["mon", "fri"], "needs": "ClickUp"});
        let (job, _) = asked(first, None).expect("a job");
        let (moved, _) = asked(json!({"at": "10:30"}), Some(&job)).expect("moved");
        assert_eq!(moved.line(0), "Mon, Fri at 10:30: what's on my list");
        assert_eq!(moved.needs, job.needs);
        let (paused, _) = asked(json!({"paused": true}), Some(&job)).expect("paused");
        assert_eq!(Job { on: true, ..paused.clone() }, job);
        assert!(!paused.on);
    }

    #[test]
    fn a_job_that_cant_run_is_refused_with_what_to_do() {
        let why = |wanted: Value| asked(wanted, None).expect_err("refused");
        assert!(why(json!({"what": "what's new"})).contains("Pick a time"));
        assert!(why(json!({"at": "09:00"})).contains("what you do then"));
        assert!(why(json!({"what": "x", "at": "noon"})).contains("hours and minutes"));
        assert!(
            why(json!({"what": "x", "at": "09:00", "needs": "Jira"})).contains("/plugin"),
            "its agent's own way in"
        );
        assert!(why(json!({"when": "as_it_comes", "what": "reviews"})).contains("- Mail: on"));
        assert!(why(json!({"when": "as_it_comes", "what": "mail", "needs": "Mail"})).contains("only read: search."));
        let watch = |tool: &str, arguments: Value| json!({"what": "mail", "watch": {"tool": tool, "arguments": arguments, "label": "Mail"}, "watching": "Mail: new mail"});
        assert!(why(watch("mail__send", json!({}))).contains("isn't a tool you may watch with"));
        assert!(why(watch("mail__search", json!({}))).contains("needs its query"));
        let (job, missing) = asked(watch("mcp__mail__search", json!({"query": "is:unread"})), None).expect("a job");
        assert!(matches!(&job.when, When::Comes(Some(source)) if source.server == "mail" && source.tool == "search"));
        assert_eq!(missing, None);
    }

    #[test]
    fn a_server_thats_off_is_asked_for_and_one_to_sign_in_to_is_said() {
        let reviews = |server: &str| json!({"when": "as_it_comes", "what": "reviews", "needs": server});
        let (job, missing) = asked(reviews("click up"), None).expect("a job");
        let need = Need { key: "clickup".into(), name: "ClickUp".into() };
        assert_eq!((job.when, missing), (When::Comes(None), Some(Missing::Off(need))));
        let (_, missing) = asked(reviews("slack"), None).expect("a job");
        assert!(matches!(missing, Some(Missing::Elsewhere(why)) if why.contains("/mcp")), "its agent's own way in");
    }

    #[test]
    fn jobs_from_before_are_shown_and_a_new_assistant_has_none() {
        let assistant = Assistant::new("asst-1".into(), "Spool", Agent::Codex, 1);
        let lines = |kept: &Kept| {
            let jobs = kept.jobs(&assistant, &Reminders::default());
            jobs.iter().map(|job| job.line(0)).collect::<Vec<_>>()
        };
        assert_eq!(
            lines(&Kept::default()),
            ["Weekdays at 09:00: what needs me today and what I'm waiting on"],
            "the hourly digest every one had then wasn't asked for"
        );
        assert_eq!(Kept::default().in_force(&assistant).notify.digest.days, []);
        let mut chosen = assistant.clone();
        chosen.notify.digest.at = "17:00".into();
        chosen.notify.digest.every = None;
        chosen.notify.digest.until = None;
        let kept = Kept::default().jobs(&chosen, &Reminders::default());
        assert_eq!(kept[0].line(0), "Weekdays at 17:00: what came in, in one message", "one set by hand stays");
        let new = Kept::nothing_yet();
        assert_eq!(lines(&new).len(), 1, "no digest, whatever the settings have");
        assert_eq!(new.in_force(&assistant).notify.digest.days, []);
        assert_eq!(assistant.problem(), None, "an older Akyba reads the settings as they are");
    }

    #[test]
    fn a_job_paused_or_without_its_server_doesnt_run_and_goes_on_as_it_was() {
        let mut assistant = Assistant::new("asst-1".into(), "Spool", Agent::Claude, 1);
        let mut kept = Kept::nothing_yet();
        let (mut job, _) = asked(json!({"what": "my list", "at": "09:00", "needs": "ClickUp"}), None).expect("a job");
        job.id = kept.new_id();
        kept.put(&mut assistant, &job);
        assert!(!kept.in_force(&assistant).tasks[0].on, "ClickUp is off");
        assistant.servers = vec!["clickup".into()];
        assert!(kept.in_force(&assistant).tasks[0].on);
        assert_eq!(kept.jobs(&assistant, &Reminders::default())[0], job, "it comes back as it was put");
        kept.put(&mut assistant, &Job { on: false, ..job.clone() });
        assert!(!kept.in_force(&assistant).tasks[0].on);
        assert!(!assistant.tasks[0].on, "an older Akyba pauses it too");
    }

    #[test]
    fn only_a_jobs_last_change_is_undone() {
        let (mut assistant, mut kept) =
            (Assistant::new("asst-1".into(), "Spool", Agent::Claude, 1), Kept::nothing_yet());
        assistant.notify.status = None;
        let (first, _) = asked(json!({"when": "quiet", "at": "22:00", "until": "07:00"}), None).expect("quiet");
        let set = kept.note_change(QUIET, None);
        kept.put(&mut assistant, &first);
        let (later, _) = asked(json!({"at": "21:00"}), Some(&first)).expect("quiet");
        let moved = kept.note_change(QUIET, Some(first.clone()));
        kept.put(&mut assistant, &later);
        assert!(kept.undo(&mut assistant, set).is_err_and(|why| why.contains("changed since")));
        assert_eq!(kept.undo(&mut assistant, moved), Ok((QUIET.to_owned(), Some(first.clone()))));
        assert_eq!(kept.jobs(&assistant, &Reminders::default()), [first]);
        assert!(kept.undo(&mut assistant, set).is_ok());
        assert_eq!(assistant.notify.quiet_hours, None);
    }

    #[test]
    fn a_job_goes_when_its_words_do_and_one_asked_for_in_the_chat_stays() {
        let job = |why: &str, from| Job {
            id: why.to_owned(),
            what: String::new(),
            when: When::Comes(None),
            on: true,
            until: None,
            from,
            why: why.to_owned(),
            needs: None,
        };
        let jobs = [
            job("my list at nine", Origin::Text),
            job("quiet after ten", Origin::Text),
            job("the queue", Origin::Chat),
            job("", Origin::Hand),
        ];
        let gone = no_longer_asked(&jobs, "Tell me  My List\nat nine. Nothing else.");
        assert_eq!(gone.iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["quiet after ten"]);
    }
}
