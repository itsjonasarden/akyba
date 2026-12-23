//! Setting, changing and stopping what an assistant does on its own ([`super::super::jobs`]): by the
//! assistant as the person's words ask, by hand in Settings, and by going back to a version of it.

use std::fmt::Write as _;
use std::sync::Arc;

use chrono::{Local, TimeZone as _};
use serde_json::Value;

use super::{Answering, Card, CardState, Event, From, Message, ReadClock, Service, Thread};
use crate::assistants::engine::RunKind;
use crate::assistants::gateway::{self, RunContext};
use crate::assistants::home::{Home, read_json, write_json};
use crate::assistants::items;
use crate::assistants::job_runs::{Came, Ran, Runs, SHOWN};
use crate::assistants::jobs::{self, Around, Job, Kept, MOST, Missing, Need, Origin, Wanted, When};
use crate::assistants::learning::{Said, check_quote};
use crate::assistants::length::Length;
use crate::assistants::personality::{Level, Personality};
use crate::assistants::reach::Look;
use crate::assistants::reminders::{Reminders, short};
use crate::assistants::servers::State;
use crate::assistants::versions::{self, By, Stood, Version, Versions};
use crate::assistants::{Assistant, commands, examples, frame, home, log, new_id, watch};
use crate::phone::protocol::{AssistantChange, SetupJob, SetupVersion, ToPhone};

/// An assistant's jobs, as they're changed together.
struct Change<'a> {
    assistant: &'a mut Assistant,
    kept: &'a mut Kept,
    reminders: &'a mut Reminders,
}

impl Change<'_> {
    fn jobs(&self) -> Vec<Job> {
        self.kept.jobs(self.assistant, self.reminders)
    }

    /// Puts a job as it was, a reminder in the file of its own.
    fn put(&mut self, job: &Job, now: i64) {
        let When::Reminder(reminder) = &job.when else { return self.kept.put(self.assistant, job) };
        let mut reminder = reminder.clone();
        let id = reminder.id.clone();
        if let Some(there) =
            self.reminders.waiting.iter().find(|there| there.id == id && there.repeat == reminder.repeat)
        {
            reminder.due = there.due;
        }
        self.reminders.cancel(&id);
        self.reminders.waiting.push(reminder);
        // One whose time passed meanwhile comes at its next.
        if let Some(at) = Local.timestamp_opt(now, 0).single() {
            self.reminders.pause(&id, false, &at);
            self.reminders.pause(&id, !job.on, &at);
        }
        if let Some(reminder) = self.reminders.waiting.iter_mut().find(|there| there.id == id) {
            reminder.paused_until = job.until.filter(|_| !job.on);
        }
    }

    fn take(&mut self, id: &str) {
        self.reminders.cancel(id);
        self.kept.take(self.assistant, id);
    }
}

/// Whether `message` is a card that still asks for `server`.
fn asks_for(message: &Message, server: &str) -> bool {
    matches!(&message.card, Some(Card::Connect { server: asked, .. }) if asked == server)
        && message.state.is_none_or(|state| state == CardState::Later)
}

/// Notes what came of a job's run.
pub(super) fn note_run(home: &Home, job: &str, came: Came, at: i64) {
    note_run_with(home, job, came, Vec::new(), at);
}

/// Notes what came of a job's run, and the commands it ran.
pub(super) fn note_run_with(home: &Home, job: &str, came: Came, commands: Vec<commands::Line>, at: i64) {
    // Nothing of one that was deleted meanwhile is written again.
    if home.settings().exists() {
        let mut runs = Runs::load(&home.job_runs());
        runs.note(job, came, commands, at);
        let _ = runs.save(&home.job_runs());
    }
}

/// "Paused until Mon 28 Dec" inside a sentence.
fn mid_word(words: &str) -> String {
    let mut words = words.to_owned();
    words[..1].make_ascii_lowercase();
    words
}

fn text_of(error: &std::io::Error) -> String {
    error.to_string()
}

/// Keeps the text and jobs as they are now as a version, and those from before it when the history
/// only begins. `before` is as they were.
pub(super) fn note_version(home: &Home, before: &Stood, by: By, now: i64) {
    let Some(assistant) = home.load() else { return };
    let mut versions = Versions::load(&home.versions());
    let mut changed = false;
    if versions.kept.is_empty() && !before.is_blank() {
        changed = versions.note(before, By::Start, 0, assistant.created.min(now));
    }
    changed |= versions.note(&stood(home), by, log::last(&home.runs()), now);
    if changed {
        // Only a history: the change itself stands.
        let _ = versions.save(&home.versions());
    }
}

/// What it's told and does, as it stands now.
pub(super) fn stood(home: &Home) -> Stood {
    Stood {
        text: home.load_instructions(),
        personality: Personality::load(&home.personality()),
        length: Length::load(&home.length()),
        jobs: jobs_in(home),
    }
}

pub(super) fn jobs_in(home: &Home) -> Vec<Job> {
    let Some(assistant) = home.load() else { return Vec::new() };
    Kept::load(&home.jobs()).jobs(&assistant, &Reminders::load(&home.reminders()))
}

impl Service {
    /// Everything an assistant does on its own.
    #[must_use]
    pub fn jobs(&self, id: &str) -> Vec<Job> {
        self.with_files(id, jobs_in)
    }

    /// What came of a job's last runs, the newest first. What it watches is looked at every few
    /// minutes: of those, only the last look is told, beside each time it had something to tell.
    #[must_use]
    pub fn job_runs(&self, id: &str, job: &str) -> Vec<Ran> {
        let home = self.home(id);
        let mut runs = Runs::load(&home.job_runs()).last(job);
        let looked = items::load_cursors(&home.cursors()).get(job).map(|cursor| (cursor.tried, cursor.error.clone()));
        if let Some((tried, error)) = looked.filter(|(tried, _)| *tried > runs.first().map_or(0, |last| last.at)) {
            let came = error.map_or_else(
                || Came::Nothing { why: "nothing new".to_owned() },
                |why| Came::Failed { why: short(&why) },
            );
            runs.insert(0, Ran { at: tried, came, commands: Vec::new() });
            runs.truncate(SHOWN);
        }
        runs
    }

    /// Since when an assistant does a job asked for in the conversation, in words; none for the others.
    #[must_use]
    pub fn asked_words(&self, id: &str, job: &Job) -> Option<String> {
        if job.from != Origin::Chat {
            return None;
        }
        let versions = Versions::load(&self.home(id).versions()).kept;
        // From the change that asked for it as it is now; the history may not go back that far.
        let asks = |version: &&Version| version.jobs.iter().any(|kept| kept.id == job.id && kept.why == job.why);
        let first = versions.iter().rev().take_while(asks).last().filter(|first| matches!(first.by, By::Chat { .. }));
        let day = first.and_then(|first| Local.timestamp_opt(first.at, 0).single());
        let day = day.map(|day| day.format(", %-d %b").to_string()).unwrap_or_default();
        Some(format!("You asked for this in the chat{day}"))
    }

    /// What could be asked of an assistant, one not made yet too, by what its agent is signed in to. Blocks
    /// while the agent is asked, when it never was.
    #[must_use]
    pub fn examples(&self, assistant: &Assistant) -> Vec<&'static str> {
        examples::of(&self.look(assistant, Look::Known).unwrap_or_default())
    }

    /// Has the jobs go on whose pause has ended.
    pub(super) fn resume(&self, id: &str, now: i64) {
        let resumed = self.with_files(id, |home| {
            let mut assistant = home.load()?;
            let mut kept = Kept::load(&home.jobs());
            if !kept.resume(&mut assistant, now) {
                return None;
            }
            home.save(&assistant).and_then(|()| kept.save(&home.jobs())).ok()
        });
        if resumed.is_some() {
            self.changed(id);
        }
    }

    /// An assistant's settings as they run now: without what's paused or waits for a server.
    #[must_use]
    pub fn in_force(&self, assistant: &Assistant) -> Assistant {
        Kept::load(&self.home(&assistant.id).jobs()).in_force(assistant)
    }

    /// Changes an assistant's jobs, all of it or nothing. `by` says whose change it is; without it the
    /// change is a part of one that's noted later.
    fn change_jobs<T>(
        &self,
        id: &str,
        by: Option<By>,
        now: i64,
        change: impl FnOnce(&Home, &mut Change) -> Result<T, String>,
    ) -> Result<T, String> {
        let done = self.with_files(id, |home| {
            let mut assistant = home.load().ok_or("There's no such assistant.")?;
            let mut kept = Kept::load(&home.jobs());
            let mut reminders = Reminders::load(&home.reminders());
            let before = kept.jobs(&assistant, &reminders);
            let waited = reminders.clone();
            let done =
                change(home, &mut Change { assistant: &mut assistant, kept: &mut kept, reminders: &mut reminders })?;
            assistant.problem().map_or(Ok(()), Err)?;
            kept.save(&home.jobs()).map_err(|error| text_of(&error))?;
            if reminders != waited {
                reminders.save(&home.reminders()).map_err(|error| text_of(&error))?;
            }
            home.save(&assistant).map_err(|error| text_of(&error))?;
            // A new one's times count from now, and so do those of one that's back.
            let mut clock: ReadClock = read_json(&home.clock()).unwrap_or_default();
            for task in assistant.tasks.iter().filter(|task| !before.iter().any(|job| job.id == task.id)) {
                clock.schedules.tasks.insert(task.id.clone(), now);
            }
            let _ = write_json(&home.clock(), &clock);
            if let Some(by) = by {
                note_version(home, &Stood { jobs: before, ..stood(home) }, by, now);
            }
            Ok::<_, String>(done)
        })?;
        self.changed(id);
        Ok(done)
    }

    /// Runs `change`, which changes an assistant's settings by hand, and notes what became of its jobs.
    pub(super) fn noting<T>(home: &Home, now: i64, change: impl FnOnce() -> T) -> T {
        let before = stood(home);
        let done = change();
        if stood(home) != before {
            note_version(home, &before, By::Hand, now);
        }
        done
    }

    /// Makes a new assistant that does what `text` asks and nothing else. [`Service::rewrite`] and
    /// [`Service::take_in`] then have it set that up.
    ///
    /// # Errors
    /// Why it can't be, in words for the person.
    #[profiling::function]
    pub fn begin(&self, mut assistant: Assistant, talks: &Personality, now: i64) -> Result<Assistant, String> {
        let talks = talks.checked()?;
        assistant.notify.status = None;
        assistant.notify.quiet_hours = None;
        if let Some(problem) = assistant.problem() {
            return Err(problem);
        }
        let taken: Vec<String> = self.list().into_iter().map(|assistant| assistant.id).collect();
        assistant.id = new_id(&taken, now);
        assistant.created = now;
        let made = home::create(&self.setup.root, &assistant, "").map_err(|error| text_of(&error))?;
        Kept::nothing_yet()
            .save(&made.jobs())
            .and_then(|()| talks.save(&made.personality()))
            .map_err(|error| text_of(&error))?;
        self.changed(&assistant.id);
        Ok(assistant)
    }

    /// The person says anew what an assistant does: it's kept and put in the conversation as their
    /// words, for [`Service::take_in`]. `None` when there's nothing to take in: it's the same text, or
    /// none, whose jobs are gone with it.
    ///
    /// # Errors
    /// Why it can't be, in words.
    #[profiling::function]
    pub fn rewrite(&self, id: &str, text: &str, now: i64) -> Result<Option<Message>, String> {
        let text = text.trim();
        if self.get(id).is_none() {
            return Err("There's no such assistant.".to_owned());
        }
        if self.instructions(id).trim() == text {
            return Ok(None);
        }
        if text.is_empty() {
            let before = self.with_files(id, stood);
            self.set_instructions(id, text).map_err(|error| text_of(&error))?;
            self.stop_left_out(id, now);
            self.with_files(id, |home| note_version(home, &before, By::Hand, now));
            return Ok(None);
        }
        // Said first: one on its way to another Mac isn't changed here.
        let message = self.say(id, text, None, now).map_err(|error| text_of(&error))?;
        self.with_files(id, |home| {
            // What it was before is the history's first, when there's none yet.
            let mut versions = Versions::load(&home.versions());
            let was = stood(home);
            if versions.kept.is_empty() && !was.is_blank() {
                let made = home.load().map_or(now, |assistant| assistant.created.min(now));
                versions.note(&was, By::Start, 0, made);
                let _ = versions.save(&home.versions());
            }
            home.save_instructions(text)
        })
        .map_err(|error| text_of(&error))?;
        self.changed(id);
        Ok(Some(message))
    }

    /// Has the assistant take in what the person wrote that it does: one turn sets its jobs up and says
    /// so. Those that came from the old words and aren't in the new ones go. Blocks for as long as that
    /// takes.
    #[profiling::function]
    pub fn take_in(&self, id: &str, message: &Message, now: i64) {
        let Some(assistant) = self.get(id) else { return };
        let _answering = Answering::of(self, id);
        let said = Said { message: message.id, text: message.text.clone(), what_it_does: true };
        let servers = self.look(&assistant, Look::Fresh).or_else(|_| self.look(&assistant, Look::Kept));
        let prompt = frame::take_in_prompt(
            &message.text,
            &jobs::listed(&self.jobs(id), &assistant, now),
            &jobs::servers_listed(&servers.unwrap_or_default(), &assistant),
        );
        let result = self.turn(&assistant, RunKind::Chat, &prompt, Some(&said), now);
        if result.error.is_none() {
            self.stop_left_out(id, now);
        }
        self.with_files(id, |home| {
            if home.settings().exists() {
                note_version(home, &Stood::default(), By::Hand, chrono::Utc::now().timestamp().max(now));
            }
        });
        self.post_answer(&assistant, &result, None, Some(message.id), now);
        self.changed(id);
    }

    /// Stops the jobs whose words aren't in what the person says it does now, each with its line.
    fn stop_left_out(&self, id: &str, now: i64) {
        let gone = jobs::no_longer_asked(&self.jobs(id), &self.instructions(id));
        for job in gone {
            let _ = self.change_with_line(id, None, "Job stopped", &job.id, None, now);
        }
    }

    /// Puts `job` in the place of `before` (none: takes it away) with its line in the conversation,
    /// which has Undo. The line comes first: nothing changes without it.
    pub(super) fn change_with_line(
        &self,
        id: &str,
        by: Option<By>,
        verb: &str,
        before: &str,
        job: Option<&Job>,
        now: i64,
    ) -> Result<Job, String> {
        let mut said = None;
        let done = self.change_jobs(id, by, now, |home, change| {
            let was = change.jobs().into_iter().find(|known| known.id == before);
            if job.is_none() && was.is_none() {
                return Err(format!("There's no job {before}. List them first."));
            }
            let mut now_is = job.cloned();
            if let Some(job) = &mut now_is
                && job.id.is_empty()
            {
                job.id = change.kept.new_id();
            }
            let told = now_is.clone().or_else(|| was.clone()).ok_or("There's no such job.")?;
            let undoes = change.kept.note_change(&told.id, was.clone().filter(|was| was.id == told.id));
            if let Some(was) = was.filter(|was| was.id != told.id || now_is.is_none()) {
                change.take(&was.id);
            }
            if let Some(job) = &now_is {
                change.put(job, now);
            }
            change.assistant.problem().map_or(Ok(()), Err)?;
            let watches = told.watching().map(|watching| format!(". Watches {watching}")).unwrap_or_default();
            let text = format!("{verb}: {}{watches}", told.told(now));
            let thread = Thread::at(&home.thread());
            // An earlier line of the same job can't be undone past this one.
            let earlier = change.kept.lines_before(&told.id, undoes);
            for message in thread.messages() {
                if matches!(&message.card, Some(Card::Job { change, .. }) if earlier.contains(change))
                    && message.state.is_none()
                {
                    let _ = thread.mark(message.id, CardState::Dropped, now);
                }
            }
            let card = Card::Job { change: undoes, text: text.clone() };
            let line = thread.say(From::Akyba, &text, Some(card), None, now).map_err(|error| text_of(&error))?;
            said = Some(line.id);
            Ok(told)
        });
        if let Some(message) = said {
            if done.is_err() {
                let _ = self.with_files(id, |home| Thread::at(&home.thread()).mark(message, CardState::Failed, now));
            }
            self.emit(Event::Said { assistant: id.to_owned(), message });
        }
        done
    }

    /// Whose change one is that the model makes in `context`, quoting `quote`.
    pub(super) fn made_by(context: &RunContext, quote: &str) -> Option<By> {
        let said = context.said.as_ref().filter(|said| !said.what_it_does)?;
        Some(By::Chat { quote: quote.trim().to_owned(), message: said.message })
    }

    /// The model sets a job, or changes one, as the person's words ask.
    pub(super) fn set_job(&self, assistant: &Assistant, context: &RunContext, wanted: &Wanted, now: i64) -> Value {
        match self.try_set_job(assistant, context, wanted, now) {
            Ok(words) => gateway::said(&words, false),
            Err(why) => gateway::said(&why, true),
        }
    }

    #[profiling::function]
    fn try_set_job(
        &self,
        assistant: &Assistant,
        context: &RunContext,
        wanted: &Wanted,
        now: i64,
    ) -> Result<String, String> {
        check_quote(&wanted.quote, context.said.as_ref())?;
        let whole = context.said.as_ref().is_some_and(|said| said.what_it_does);
        let id = assistant.id.as_str();
        let known = self.jobs(id);
        let before = match wanted.id.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => {
                let found = known.iter().find(|job| job.id == id);
                Some(found.ok_or_else(|| format!("There's no job {id}. List them first."))?)
            }
            None => None,
        };
        if before.is_none() && known.len() >= MOST {
            return Err(format!("You have {MOST} jobs already. Ask the person which to stop."));
        }
        if whole && before.is_some_and(|job| job.from == Origin::Chat) {
            return Err("They asked for that one in the conversation: it stays as it is.".to_owned());
        }
        let servers = self.look(assistant, Look::Known).unwrap_or_default();
        let may = self.may(id);
        let who = self.who(assistant);
        let every = |server: &str| {
            if self.upstream.takes_a_model(&who, server) { watch::EVERY_WITH_MODEL } else { watch::EVERY }
        };
        let at = Local.timestamp_opt(now, 0).single().ok_or("There's no clock to go by.")?;
        let around = Around { assistant, servers: &servers, leaves: &may.leaves(), every: &every, now: at };
        let (mut job, missing) = if let Some(before) = before
            && let When::Reminder(_) = before.when
        {
            if wanted.paused.is_none() && wanted.pause_until.is_none() {
                return Err("That's a reminder: stop it, and set another with set_reminder.".to_owned());
            }
            let mut job = before.clone();
            wanted.pause(&mut job, at)?;
            (job, None)
        } else {
            wanted.job(before, &around)?
        };
        job.from = if whole { Origin::Text } else { Origin::Chat };
        wanted.quote.trim().clone_into(&mut job.why);
        // There's one digest and one time to be quiet: another takes its place.
        let was = before.or_else(|| known.iter().find(|known| known.id == job.id));
        let paused = job.paused_words(now).map(|words| format!("Job {}", mid_word(&words)));
        let verb = match was {
            None => "Job set",
            Some(was) if (was.on, was.until) != (job.on, job.until) => paused.as_deref().unwrap_or("Job goes on"),
            Some(_) => "Job changed",
        };
        let replaces = was.map(|was| was.id.clone()).unwrap_or_default();
        let by = Self::made_by(context, &wanted.quote);
        let job = self.change_with_line(id, by, verb, &replaces, Some(&job), now)?;
        let watches = job.watching().map(|watching| format!(" It watches {watching}.")).unwrap_or_default();
        let mut words = format!("Kept as {}: {}.{watches}", job.id, job.line(now).trim_end_matches('.'));
        // Its first look comes within the minute, and only learns what's already there.
        self.with_files(id, |home| {
            let mut cursors = items::load_cursors(&home.cursors());
            let before = cursors.len();
            cursors.retain(|source, _| source != &job.id && !source.starts_with(&format!("{}.", job.id)));
            if cursors.len() != before {
                let _ = items::save_cursors(&home.cursors(), &cursors);
            }
        });
        match missing {
            Some(Missing::Off(need)) => {
                self.ask_to_connect(assistant, &need, now);
                words = format!(
                    "{words} It starts once {name} is on: you can't switch it on, but a card in the conversation asks \
                     the person to. Don't ask them again; say that it waits for that.",
                    name = need.name
                );
            }
            Some(Missing::Elsewhere(why)) => {
                words = format!("{words} It can't start yet. Tell the person, in these words: {why}");
            }
            None => {
                words.push_str(" Akyba does it at its time by itself: don't do it now.");
                if assistant.servers.is_empty() && matches!(job.when, When::Times(_)) {
                    words.push_str(
                        " No server is on for you. If there's something to look up for it, say that it waits for a \
                         server that has it, which they switch on in Connections.",
                    );
                }
            }
        }
        Ok(words + " The conversation shows them the job, so don't repeat it whole.")
    }

    /// The model stops one, as the person asked.
    pub(super) fn stop_asked(
        &self,
        assistant: &Assistant,
        context: &RunContext,
        (job, quote): (&str, &str),
        now: i64,
    ) -> Value {
        let stopped = || {
            check_quote(quote, context.said.as_ref())?;
            let whole = context.said.as_ref().is_some_and(|said| said.what_it_does);
            let known = self.jobs(&assistant.id);
            if whole && known.iter().any(|known| known.id == job && known.from == Origin::Chat) {
                return Err("They asked for that one in the conversation: it stays.".to_owned());
            }
            self.change_with_line(&assistant.id, Self::made_by(context, quote), "Job stopped", job, None, now)
        };
        match stopped() {
            Ok(_) => gateway::said("Stopped.", false),
            Err(why) => gateway::said(&why, true),
        }
    }

    /// The jobs and servers, for the model.
    pub(super) fn list_jobs(&self, assistant: &Assistant, now: i64) -> Value {
        let servers = self.look(assistant, Look::Known).unwrap_or_default();
        let jobs = self.jobs(&assistant.id);
        let mut listed = String::new();
        for job in &jobs {
            let _ = writeln!(listed, "{}", jobs::listed(std::slice::from_ref(job), assistant, now));
            for ran in self.job_runs(&assistant.id, &job.id) {
                let _ = writeln!(listed, "  - {}: {}", ran.when(now), ran.came.words());
            }
        }
        if jobs.is_empty() {
            listed = jobs::listed(&jobs, assistant, now);
        }
        let servers = jobs::servers_listed(&servers, assistant);
        gateway::said(
            &format!("Your jobs, each with its last runs:\n{listed}\n\nServers a job can need:\n{servers}"),
            false,
        )
    }

    /// Asks the person, once, to switch on a server a job needs.
    pub(super) fn ask_to_connect(&self, assistant: &Assistant, need: &Need, now: i64) {
        let asked = self.with_files(&assistant.id, |home| {
            let thread = Thread::at(&home.thread());
            if thread.messages().iter().any(|message| asks_for(message, &need.key)) {
                return None;
            }
            let title = format!("Switch on {}?", need.name);
            let card = Card::Connect { server: need.key.clone(), name: need.name.clone() };
            let message = thread.say(From::Akyba, &title, Some(card), None, now).ok()?;
            Some((title, message.id))
        });
        if let Some((title, message)) = asked {
            let (assistant, name) = (assistant.id.clone(), assistant.name.clone());
            self.emit(Event::Action { assistant, name, title, message });
        }
    }

    /// A server came on, by its card or in Connections: no card asks for it any more.
    pub(super) fn connected(&self, id: &str, server: &str) {
        self.with_files(id, |home| {
            let thread = Thread::at(&home.thread());
            for message in thread.messages().iter().filter(|message| asks_for(message, server)) {
                let _ = thread.mark(message.id, CardState::Allowed, chrono::Utc::now().timestamp());
            }
        });
        self.changed(id);
    }

    /// The person answers a card that asks for a server: only this and Connections switch one on.
    pub(super) fn connect(&self, id: &str, card: u64, server: &str, on: bool, now: i64) -> Result<(), String> {
        if on {
            return self.give(id, server, true);
        }
        let denied = |home: &Home| Thread::at(&home.thread()).mark(card, CardState::Denied, now);
        self.with_files(id, denied).map_err(|error| text_of(&error))
    }

    /// What an assistant does on its own, as a phone shows it; none when there's no such assistant.
    #[must_use]
    pub fn setup(&self, id: &str, now: i64) -> Option<ToPhone> {
        let assistant = self.get(id)?;
        let jobs = self.jobs(id);
        let instructions = self.instructions(id);
        let shown = jobs.iter().map(|job| SetupJob {
            id: job.id.clone(),
            what: job.what.clone(),
            when: job.when_words(now),
            on: job.on,
            paused: job.paused_words(now),
            waits_for: job.waits_for(&assistant).map(|need| need.name.clone()),
            asked: self.asked_words(id, job),
            can_try: job.can_be_tried(&assistant),
            runs: self.job_runs(id, &job.id).iter().map(|ran| (ran.when(now), ran.came.words())).collect(),
        });
        let versions = self.versions(id).into_iter().map(|version| SetupVersion {
            version: version.number,
            when: version.when(now),
            by: version.by_words(now),
            text: versions::compared(&version.text, &instructions),
            jobs: version.jobs_beside(&jobs),
            changed: version.changed,
        });
        Some(ToPhone::AssistantSetup {
            jobs: shown.collect(),
            versions: versions.collect(),
            examples: self.examples(&assistant),
            asks_weekly: self.asks_weekly(id),
            assistant: assistant.id,
        })
    }

    /// The person changes something of that by hand, from a phone.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn change_setup(&self, id: &str, change: &AssistantChange, now: i64) -> Result<(), String> {
        let paused = |job: &str, on: bool| {
            let known = self.jobs(id).into_iter().find(|known| known.id == job);
            let job = known.ok_or("That job isn't there any more.")?;
            self.change_job(id, &Job { on, until: None, ..job }, now)
        };
        match change {
            AssistantChange::Try { job } => self.try_job(id, job, now),
            AssistantChange::Pause { job } => paused(job, false),
            AssistantChange::Resume { job } => paused(job, true),
            AssistantChange::Remove { job } => self.stop_job(id, job, now).map(drop),
            AssistantChange::Restore { version } => self.restore(id, *version, now),
            AssistantChange::AskWeekly { on } => self.set_asks_weekly(id, *on),
        }
    }

    /// The person undoes the change a line in the conversation is of.
    pub(super) fn undo_job(&self, id: &str, card: u64, change: u64, now: i64) -> Result<(), String> {
        self.change_jobs(id, Some(By::Hand), now, |home, changing| {
            let (job, before) = changing.kept.undo(changing.assistant, change)?;
            changing.reminders.cancel(&job);
            if let Some(before) = before {
                changing.put(&before, now);
            }
            changing.assistant.problem().map_or(Ok(()), Err)?;
            Thread::at(&home.thread()).mark(card, CardState::Undone, now).map_err(|error| text_of(&error))
        })
    }

    /// The person changes a job by hand, in Settings.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn change_job(&self, id: &str, job: &Job, now: i64) -> Result<(), String> {
        self.change_jobs(id, Some(By::Hand), now, |_, change| {
            let known = change.jobs().into_iter().find(|known| known.id == job.id);
            if known.is_none() {
                return Err("That job isn't there any more.".to_owned());
            }
            // Theirs from now on: other words in "What it does" don't take it away.
            let from = if known.as_ref() == Some(job) { job.from } else { Origin::Hand };
            change.put(&Job { from, ..job.clone() }, now);
            Ok(())
        })
    }

    /// The person stops a job by hand; whether it was there.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn stop_job(&self, id: &str, job: &str, now: i64) -> Result<bool, String> {
        if self.jobs(id).iter().any(|known| known.id == job && matches!(known.when, When::Reminder(_))) {
            // Its line in the conversation says so too.
            let before = self.with_files(id, stood);
            let stopped = self.cancel_reminder(id, job).map_err(|error| text_of(&error))?;
            self.with_files(id, |home| note_version(home, &before, By::Hand, now));
            return Ok(stopped);
        }
        self.change_jobs(id, Some(By::Hand), now, |_, change| {
            let there = change.jobs().iter().any(|known| known.id == job);
            change.take(job);
            Ok(there)
        })
    }

    /// How an assistant talks, as the person chose.
    #[must_use]
    pub fn personality(&self, id: &str) -> Personality {
        Personality::load(&self.home(id).personality())
    }

    /// The person chooses how an assistant talks.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn set_personality(&self, id: &str, chosen: &Personality, now: i64) -> Result<(), String> {
        let chosen = chosen.checked()?;
        self.with_files(id, |home| {
            if !home.settings().exists() {
                return Err("There's no such assistant.".to_owned());
            }
            Self::noting(home, now, || chosen.save(&home.personality())).map_err(|error| text_of(&error))
        })?;
        self.changed(id);
        Ok(())
    }

    /// How long an assistant's messages are, as the person chose.
    #[must_use]
    pub fn length(&self, id: &str) -> Length {
        Length::load(&self.home(id).length())
    }

    /// The person chooses how long an assistant's messages are.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn set_length(&self, id: &str, chosen: &Length, now: i64) -> Result<(), String> {
        let chosen = chosen.checked()?;
        self.with_files(id, |home| {
            if !home.settings().exists() {
                return Err("There's no such assistant.".to_owned());
            }
            Self::noting(home, now, || chosen.save(&home.length())).map_err(|error| text_of(&error))
        })?;
        self.changed(id);
        Ok(())
    }

    /// The model shows more or less of its character, as the person asked in the conversation.
    pub(super) fn set_level(
        &self,
        assistant: &Assistant,
        context: &RunContext,
        (level, quote): (&str, &str),
        now: i64,
    ) -> Value {
        match self.try_set_level(&assistant.id, context, level, quote, now) {
            Ok(message) => {
                self.changed(&assistant.id);
                self.emit(Event::Said { assistant: assistant.id.clone(), message });
                gateway::said("Changed, and the conversation says so. Talk that way from now on.", false)
            }
            Err(why) => gateway::said(&why, true),
        }
    }

    fn try_set_level(&self, id: &str, context: &RunContext, level: &str, quote: &str, now: i64) -> Result<u64, String> {
        check_quote(quote, context.said.as_ref())?;
        let as_rule = "Keep what they ask as a rule with akyba__propose_rule, of kind style.";
        let after = Level::named(level).ok_or("A level is subtle, balanced or expressive.")?;
        self.with_files(id, |home| {
            let before = stood(home);
            let was = before.personality.level;
            if was == Level::Own {
                return Err(format!("They say themselves how you talk: there's no level. {as_rule}"));
            }
            if was == after {
                return Err(format!("You're at that level already. {as_rule}"));
            }
            let thread = Thread::at(&home.thread());
            for message in thread.messages() {
                if matches!(message.card, Some(Card::Personality { .. })) && message.state.is_none() {
                    let _ = thread.mark(message.id, CardState::Dropped, now);
                }
            }
            let text = format!("Personality set to {}", after.name());
            let card = Card::Personality { before: was, after, text: text.clone() };
            // The line first: nothing changes without it.
            let line = thread.say(From::Akyba, &text, Some(card), None, now).map_err(|error| text_of(&error))?;
            let chosen = Personality { level: after, ..before.personality.clone() };
            if let Err(error) = chosen.save(&home.personality()) {
                let _ = thread.mark(line.id, CardState::Failed, now);
                return Err(text_of(&error));
            }
            note_version(home, &before, Self::made_by(context, quote).unwrap_or(By::Hand), now);
            Ok(line.id)
        })
    }

    /// The person undoes a level the assistant set, unless it was changed since.
    pub(super) fn undo_level(
        &self,
        id: &str,
        card: u64,
        (before, after): (Level, Level),
        now: i64,
    ) -> Result<(), String> {
        let chosen = self.personality(id);
        if chosen.level != after {
            return Err("Its personality was changed since.".to_owned());
        }
        self.set_personality(id, &Personality { level: before, ..chosen }, now)?;
        self.with_files(id, |home| Thread::at(&home.thread()).mark(card, CardState::Undone, now))
            .map_err(|error| text_of(&error))
    }

    /// What it was told and its jobs, as they were, newest first.
    #[must_use]
    pub fn versions(&self, id: &str) -> Vec<Version> {
        let mut versions = Versions::load(&self.home(id).versions()).kept;
        versions.reverse();
        versions
    }

    /// Brings back the text and jobs of a version exactly, with no model, as a new version. Servers and
    /// tools' permissions stay as they are now: a job whose server is off asks for it again. What it
    /// learned and one-time reminders stay too.
    ///
    /// # Errors
    /// Why it can't be, in words.
    pub fn restore(&self, id: &str, number: u64, now: i64) -> Result<(), String> {
        if self.leaving.lock().expect("not poisoned").contains_key(id) {
            return Err("It's moving to another Mac; change it there.".to_owned());
        }
        let version = Versions::load(&self.home(id).versions()).get(number).cloned();
        let version = version.ok_or("That version isn't kept any more.")?;
        let by = By::Restore { to: version.number, at: version.at };
        self.change_jobs(id, None, now, |home, change| {
            for job in change.jobs() {
                let once = matches!(&job.when, When::Reminder(reminder) if reminder.repeat.is_none());
                if !once && !version.jobs.iter().any(|kept| kept.id == job.id) {
                    change.take(&job.id);
                }
            }
            for job in &version.jobs {
                change.put(job, now);
            }
            change.assistant.problem().map_or(Ok(()), Err)?;
            home.save_instructions(&version.text)
                .and_then(|()| version.personality.save(&home.personality()))
                .and_then(|()| version.length.save(&home.length()))
                .map_err(|error| text_of(&error))
        })?;
        self.with_files(id, |home| note_version(home, &Stood::default(), by, now));
        let Some(assistant) = self.get(id) else { return Ok(()) };
        let at = Local.timestamp_opt(version.at, 0).single();
        let at = at.map(|at| at.format("%-d %b %Y at %H:%M").to_string()).unwrap_or_default();
        self.note(&assistant, &format!("Back to what I did on {at}."), now);
        let servers = self.look(&assistant, Look::Known).unwrap_or_default();
        for need in self.jobs(id).iter().filter(|job| job.on).filter_map(|job| job.waits_for(&assistant)) {
            let ready =
                |server: &crate::assistants::servers::Found| server.key == need.key && server.state == State::Ready;
            if servers.is_empty() || servers.iter().any(ready) {
                self.ask_to_connect(&assistant, need, now);
            }
        }
        Ok(())
    }

    /// Starts the jobs that waited for a server that's on now. One that doesn't know yet what to watch
    /// there takes a turn, in which the assistant finishes it from the same words of the person's.
    pub(super) fn start_waiting(self: &Arc<Self>, id: &str, now: i64) {
        let ready = self.with_files(id, |home| {
            let mut assistant = home.load().filter(|assistant| assistant.on)?;
            let mut kept = Kept::load(&home.jobs());
            let started = kept.start(&mut assistant);
            let ready = kept.to_finish(&assistant);
            if started || !ready.is_empty() {
                kept.save(&home.jobs()).ok()?;
            }
            if started {
                home.save(&assistant).ok()?;
            }
            Some((assistant, ready))
        });
        let Some((assistant, ready)) = ready.filter(|(_, ready)| !ready.is_empty()) else { return };
        let service = self.clone();
        let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
            let _answering = Answering::of(&service, &assistant.id);
            for job in ready {
                service.finish(&assistant, &job, now);
            }
        });
    }

    #[profiling::function]
    fn finish(&self, assistant: &Assistant, job: &Job, now: i64) {
        let message = self.with_files(&assistant.id, |home| {
            Thread::at(&home.thread()).messages().last().map_or(1, |last| last.id + 1)
        });
        let said = Said { message, text: job.why.clone(), what_it_does: job.from == Origin::Text };
        let servers = self.look(assistant, Look::Fresh).unwrap_or_default();
        let prompt = frame::finish_prompt(
            &jobs::listed(std::slice::from_ref(job), assistant, now),
            &job.why,
            &jobs::servers_listed(&servers, assistant),
        );
        let result = self.turn(assistant, RunKind::Chat, &prompt, Some(&said), now);
        if job.from == Origin::Text {
            // In the conversation's own, each change was noted as it was made.
            self.with_files(&assistant.id, |home| note_version(home, &Stood::default(), By::Hand, now));
        }
        self.post_answer(assistant, &result, None, None, now);
        self.changed(&assistant.id);
    }
}
