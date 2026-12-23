//! Bringing an assistant's reminders ([`super::super::reminders`]) to the second: a thread of its own
//! sleeps until the next one, beside the minute's tick, which would be up to a minute late.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use chrono::{Local, TimeZone as _};
use serde_json::Value;

use super::jobs::{note_run, note_run_with, note_version, stood};
use super::live::STOPPED;
use super::{Card, CardState, Event, From, Message, Service, Thread};
use crate::assistants::Assistant;
use crate::assistants::engine::RunKind;
use crate::assistants::gateway::{self, RunContext};
use crate::assistants::home::Home;
use crate::assistants::job_runs::Came;
use crate::assistants::learning::check_quote;
use crate::assistants::reminders::{Reminder, Reminders, Wanted};

/// The longest the thread sleeps while one waits. Its sleep doesn't count the time the Mac itself
/// slept, so on waking one that's due comes this late at most.
const NAP: Duration = Duration::from_secs(5);

/// How much of a message a notification shows.
const NOTIFIED: usize = 240;

/// What the reminders' thread knows.
#[derive(Default)]
pub(super) struct Reminding {
    /// Something changed since the thread last read them.
    changed: Mutex<bool>,
    wake: Condvar,
    /// Those whose turn runs now, by assistant and id.
    running: Mutex<HashSet<(String, String)>>,
}

impl Reminding {
    /// Whether one of assistant `id`'s has its turn now.
    pub(super) fn runs(&self, id: &str) -> bool {
        self.running.lock().expect("not poisoned").iter().any(|(running, _)| running == id)
    }

    /// Has the thread read the reminders again.
    pub(super) fn look_again(&self) {
        *self.changed.lock().expect("not poisoned") = true;
        self.wake.notify_all();
    }

    /// Sleeps until something changed or `due` (Unix seconds) has come.
    fn sleep_until(&self, due: Option<i64>) {
        let mut changed = self.changed.lock().expect("not poisoned");
        while !*changed {
            let Some(due) = due else {
                changed = self.wake.wait(changed).expect("not poisoned");
                continue;
            };
            let left = u64::try_from(due * 1000 - chrono::Utc::now().timestamp_millis()).unwrap_or(0);
            if left == 0 {
                break;
            }
            let nap = Duration::from_millis(left).min(NAP);
            changed = self.wake.wait_timeout(changed, nap).expect("not poisoned").0;
        }
        *changed = false;
    }
}

/// The conversation's line that says reminder `id` was set: what comes of it answers that one, so it's
/// known from anything else the assistant says.
pub(super) fn set_line(home: &Home, id: &str) -> Option<Message> {
    let messages = Thread::at(&home.thread()).messages();
    messages
        .into_iter()
        .find(|message| matches!(&message.card, Some(Card::Reminder { reminder, .. }) if reminder == id))
}

/// Notes on the conversation's line for reminder `id` what became of it, once it no longer waits: its
/// Undo goes.
fn answer_line(home: &Home, reminders: &Reminders, id: &str, state: CardState, now: i64) {
    if reminders.waiting.iter().any(|reminder| reminder.id == id) {
        return;
    }
    if let Some(line) = set_line(home, id) {
        let _ = Thread::at(&home.thread()).mark(line.id, state, now);
    }
}

impl Service {
    /// Brings every assistant's reminders at their time, from now on, on a thread of its own. Those
    /// missed while Akyba was closed come at once.
    pub fn keep_reminders(self: &Arc<Self>) {
        let service = self.clone();
        let _ = std::thread::Builder::new().name("akyba-assistant-reminders".into()).spawn(move || {
            loop {
                let next = service.remind_all(chrono::Utc::now().timestamp());
                service.reminding.sleep_until(next);
            }
        });
    }

    /// Brings what's due at `now`, and answers when the next one is. A paused assistant's wait until
    /// it's on again. Quiet hours don't count: the person asked for each at its time.
    pub fn remind_all(self: &Arc<Self>, now: i64) -> Option<i64> {
        let list = self.list();
        for assistant in &list {
            self.start_waiting(&assistant.id, now);
        }
        list.iter().filter_map(|assistant| self.remind(&assistant.id, now)).min()
    }

    fn remind(self: &Arc<Self>, id: &str, now: i64) -> Option<i64> {
        let at = Local.timestamp_opt(now, 0).single()?;
        let (assistant, posted, turns, next) = self.with_files(id, |home| {
            // As it is now: it may have been paused, or have left for another Mac.
            let assistant = home.load().filter(|assistant| assistant.on)?;
            let mut reminders = Reminders::load(&home.reminders());
            if reminders.resume(&at) {
                let _ = reminders.save(&home.reminders());
            }
            let (mut posted, mut turns) = (Vec::new(), Vec::new());
            for due in reminders.waiting.clone().into_iter().filter(|reminder| reminder.due <= now && !reminder.paused)
            {
                if due.fresh {
                    let key = (id.to_owned(), due.id.clone());
                    if self.reminding.running.lock().expect("not poisoned").insert(key) {
                        turns.push(due);
                    }
                    continue;
                }
                // Kept first: one that couldn't be would come again each time.
                let before = reminders.clone();
                reminders.came(&due.id, &at);
                if reminders.save(&home.reminders()).is_err() {
                    reminders = before;
                    continue;
                }
                let text = due.message(now);
                let line = set_line(home, &due.id).map(|line| line.id);
                if let Ok(message) = Thread::at(&home.thread()).say(From::Assistant, &text, None, line, now) {
                    answer_line(home, &reminders, &due.id, CardState::Sent, now);
                    note_run(home, &due.id, Came::told(&text), now);
                    posted.push((message.id, text));
                } else {
                    reminders = before;
                    let _ = reminders.save(&home.reminders());
                }
            }
            // One that's still due couldn't be kept or runs now: it isn't waited for.
            let waiting = reminders.waiting.iter().filter(|reminder| !reminder.paused);
            let wakes = reminders.waiting.iter().filter_map(|reminder| reminder.paused_until);
            let next = waiting.map(|reminder| reminder.due).chain(wakes).filter(|due| *due > now).min();
            Some((assistant, posted, turns, next))
        })?;
        for (message, text) in posted {
            self.tell_reminder(&assistant, message, &text);
        }
        for reminder in turns {
            let (service, assistant) = (self.clone(), assistant.clone());
            let _ = std::thread::Builder::new()
                .name("akyba-assistant".into())
                .spawn(move || service.remind_with_a_turn(&assistant, &reminder, now));
        }
        next
    }

    /// Does what a reminder says, and brings its answer. It waits on until that's done, so one that
    /// Akyba closed on runs again at the next start.
    fn remind_with_a_turn(&self, assistant: &Assistant, reminder: &Reminder, now: i64) {
        let job = self.jobs(&assistant.id).into_iter().find(|job| job.id == reminder.id);
        let mut result = match &job {
            Some(job) => self.run_job(assistant, job, now),
            None => self.turn(assistant, RunKind::Task, &reminder.prompt(now), None, now),
        };
        let ended = chrono::Utc::now().timestamp().max(now);
        let kept = self.with_files(&assistant.id, |home| {
            // Deleted meanwhile, nothing of it is written again.
            if !home.settings().exists() {
                return None;
            }
            let mut reminders = Reminders::load(&home.reminders());
            let at = Local.timestamp_opt(ended, 0).single()?;
            // Cancelled meanwhile, it says nothing.
            let there = reminders.waiting.iter().any(|waiting| waiting.id == reminder.id);
            reminders.came(&reminder.id, &at);
            Some(reminders.save(&home.reminders()).map(|()| {
                if there {
                    answer_line(home, &reminders, &reminder.id, CardState::Sent, ended);
                }
                there
            }))
        });
        // One that can't be kept as done stays marked as running, rather than running again and again.
        let Some(Ok(there)) = kept else { return };
        self.reminding.running.lock().expect("not poisoned").remove(&(assistant.id.clone(), reminder.id.clone()));
        self.reminding.look_again();
        if !there {
            return;
        }
        let came = Came::of(&result);
        if let Some(job) = job.filter(|_| reminder.repeat.is_some()) {
            // One that comes again says once that it doesn't work; one that came its only time, each time.
            let why = result.error.clone().filter(|why| why != STOPPED);
            self.report(assistant, &job, why.as_deref(), now);
            if result.error.is_some() {
                let ran = result.commands.clone();
                self.with_files(&assistant.id, |home| note_run_with(home, &reminder.id, came, ran, now));
                return;
            }
        }
        if let Some(error) = &mut result.error {
            *error = format!("{error}\n\nThe reminder was: {}", reminder.text);
        }
        let nothing = matches!(came, Came::Nothing { .. });
        let ran = result.commands.clone();
        let line = self.with_files(&assistant.id, |home| {
            note_run_with(home, &reminder.id, came, ran, now);
            set_line(home, &reminder.id)
        });
        if nothing {
            return;
        }
        let line = line.map(|line| line.id);
        if let Some(message) = self.post_answer(assistant, &result, None, line, ended) {
            self.tell_reminder(assistant, message.id, &message.text);
        }
    }

    /// Notifies of a reminder as of anything that can't wait: on the Mac, a linked one and the phone.
    fn tell_reminder(&self, assistant: &Assistant, message: u64, text: &str) {
        let mut body: String = text.chars().take(NOTIFIED).collect();
        if body.len() < text.len() {
            body.push('…');
        }
        let (assistant, name) = (assistant.id.clone(), assistant.name.clone());
        self.emit(Event::Urgent { assistant, name, title: "Reminder".to_owned(), body, message });
    }

    /// An assistant's reminders, the next one first.
    #[must_use]
    pub fn reminders(&self, id: &str) -> Vec<Reminder> {
        let mut waiting = Reminders::load(&self.home(id).reminders()).waiting;
        waiting.sort_by_key(|reminder| reminder.due);
        waiting
    }

    /// Cancels one; whether it was there.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn cancel_reminder(&self, id: &str, reminder: &str) -> std::io::Result<bool> {
        let cancelled = self.with_files(id, |home| {
            let mut reminders = Reminders::load(&home.reminders());
            let cancelled = reminders.cancel(reminder);
            reminders.save(&home.reminders())?;
            if cancelled {
                answer_line(home, &reminders, reminder, CardState::Undone, chrono::Utc::now().timestamp());
            }
            Ok::<_, std::io::Error>(cancelled)
        })?;
        self.changed(id);
        Ok(cancelled)
    }

    /// The model sets a reminder. The conversation says so in Akyba's own words, with Undo, whatever
    /// the model says of it: one the person didn't ask for is seen at once.
    pub(super) fn set_reminder(&self, assistant: &Assistant, context: &RunContext, wanted: &Wanted, now: i64) -> Value {
        let set = self.with_files(&assistant.id, |home: &Home| {
            let at = Local.timestamp_opt(now, 0).single().ok_or("There's no clock to go by.")?;
            let asked = context.said.as_ref().and_then(|said| {
                Thread::at(&home.thread()).messages().into_iter().find(|message| message.id == said.message)
            });
            let (before, mut reminders) = (stood(home), Reminders::load(&home.reminders()));
            let set = reminders.set(wanted, context.said.as_ref(), asked.map_or(now, |asked| asked.at), &at)?;
            // The line first: none is set without it.
            let card = Card::Reminder { reminder: set.id.clone(), text: set.line(now) };
            let thread = Thread::at(&home.thread());
            let line = thread.say(From::Akyba, &set.line(now), Some(card), None, now);
            let line = line.map_err(|error| error.to_string())?;
            if let Err(error) = reminders.save(&home.reminders()) {
                let _ = thread.mark(line.id, CardState::Failed, now);
                return Err(error.to_string());
            }
            if let Some(by) = Self::made_by(context, &wanted.quote) {
                note_version(home, &before, by, now);
            }
            Ok::<_, String>((set, line.id))
        });
        match set {
            Ok((reminder, message)) => {
                self.changed(&assistant.id);
                self.emit(Event::Said { assistant: assistant.id.clone(), message });
                gateway::said(&reminder.set_words(), false)
            }
            Err(why) => gateway::said(&why, true),
        }
    }

    /// The model cancels one, as the person asked.
    pub(super) fn cancel_asked(
        &self,
        assistant: &Assistant,
        context: &RunContext,
        (id, quote): (&str, &str),
        now: i64,
    ) -> Value {
        let before = self.with_files(&assistant.id, stood);
        let cancelled = check_quote(quote, context.said.as_ref())
            .and_then(|()| self.cancel_reminder(&assistant.id, id).map_err(|error| error.to_string()));
        if let (Ok(true), Some(by)) = (&cancelled, Self::made_by(context, quote)) {
            self.with_files(&assistant.id, |home| note_version(home, &before, by, now));
        }
        match cancelled {
            Ok(true) => gateway::said("Cancelled.", false),
            Ok(false) => gateway::said(&format!("There's no reminder {id}. List them first."), true),
            Err(why) => gateway::said(&why, true),
        }
    }
}
