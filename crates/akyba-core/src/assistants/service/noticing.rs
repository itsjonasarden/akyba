//! The weekly question: when an assistant looks for what to remember, asks it, and keeps what the person
//! says yes to ([`crate::assistants::noticing`]).

use chrono::{DateTime, Local, TimeZone};

use super::{Assistant, Card, CardState, Event, From, RunKind, Service, Thread, schedule};
use crate::assistants::jobs::Origin;
use crate::assistants::learning::{self, Said};
use crate::assistants::noticing::{self, Answer, CALM, Known, Noticed, Noticing, What};
use crate::assistants::versions::By;

impl Service {
    /// Whether an assistant asks once a week what to remember.
    #[must_use]
    pub fn asks_weekly(&self, id: &str) -> bool {
        !Noticing::load(&self.home(id).noticing()).off
    }

    /// The person has it ask, or not.
    ///
    /// # Errors
    /// When it can't be kept.
    pub fn set_asks_weekly(&self, id: &str, on: bool) -> Result<(), String> {
        self.change_noticing(id, |noticing| {
            noticing.off = !on;
            noticing.ready.clear();
        })?;
        self.changed(id);
        Ok(())
    }

    fn change_noticing(&self, id: &str, change: impl FnOnce(&mut Noticing)) -> Result<(), String> {
        self.with_files(id, |home| {
            if !home.settings().exists() {
                return Err("There's no such assistant.".to_owned());
            }
            let mut noticing = Noticing::load(&home.noticing());
            change(&mut noticing);
            noticing.save(&home.noticing()).map_err(|error| error.to_string())
        })
    }

    /// Whether nothing is being written or was just said, so a question doesn't come in between.
    fn is_calm(&self, id: &str, now: i64) -> bool {
        let last = Thread::at(&self.home(id).thread()).page(None, 1).0.pop();
        !self.live.lock().expect("not poisoned").contains_key(id) && last.is_none_or(|last| now - last.at >= CALM)
    }

    /// Looks for what to remember once a week, and asks at the next calm moment.
    pub(super) fn notice<Tz: TimeZone>(&self, assistant: &Assistant, at: &DateTime<Tz>) {
        let (id, now) = (assistant.id.as_str(), at.timestamp());
        if schedule::is_quiet(assistant.notify.quiet_hours.as_ref(), at) || !self.is_calm(id, now) {
            return;
        }
        let home = self.home(id);
        let messages = Thread::at(&home.thread()).messages();
        let known = Noticing::load(&home.noticing());
        if known.is_due(&messages, assistant.created, now)
            // An agent that mayn't run now is asked again when it may: this never says why it's quiet.
            && self.upstream.may_run(&self.who(assistant), false).is_ok()
        {
            // Noted first: a run that fails isn't made again this week.
            if self.change_noticing(id, |noticing| noticing.looked = now).is_err() {
                return;
            }
            let habits = noticing::habits(&messages, &Thread::at(&home.thread()).edits(), now);
            let Some(prompt) = noticing::prompt(&messages, &habits, &known.refused, now) else { return };
            // What it asks is written as long as the person chose, as everything it writes.
            let prompt = prompt + &crate::assistants::length::Length::load(&home.length()).words();
            let result = self.turn(assistant, RunKind::Notice, &prompt, None, now);
            let found = noticing::noticed(
                result.json.as_ref().filter(|_| result.error.is_none()),
                &Known {
                    messages: &messages,
                    habits: &habits,
                    rules: &learning::load_rules(&home.rules()),
                    facts: &learning::load_memory(&home.memory()),
                    jobs: &self.jobs(id),
                    refused: &known.refused,
                },
                now,
            );
            let _ = self.change_noticing(id, |noticing| noticing.ready = if noticing.off { Vec::new() } else { found });
        }
        // The run took a while: what was said meanwhile comes first.
        if self.is_calm(id, now) {
            self.ask_what_was_noticed(id, now);
        }
    }

    fn ask_what_was_noticed(&self, id: &str, now: i64) {
        let asked = self.with_files(id, |home| {
            let mut noticing = Noticing::load(&home.noticing());
            if noticing.ready.is_empty() {
                return None;
            }
            let thread = Thread::at(&home.thread());
            // One nobody answered in a month makes way.
            if let Some(before) = noticing::waiting(&thread.messages()) {
                let _ = thread.mark(before.id, CardState::Expired, now);
            }
            let noticed = std::mem::take(&mut noticing.ready);
            noticing.save(&home.noticing()).ok()?;
            let title = noticing::title(&noticed);
            thread.say(From::Assistant, &title, Some(Card::Noticed { noticed }), None, now).ok()
        });
        if let Some(message) = asked {
            self.emit(Event::Said { assistant: id.to_owned(), message: message.id });
        }
    }

    /// The person answers one line of a card (`line`), or every line that waits. What they said yes to is
    /// kept as anything it learns is, with its own line and Undo.
    pub(super) fn answer_noticed(
        &self,
        assistant: &Assistant,
        card: u64,
        line: Option<&str>,
        answer: Answer,
        now: i64,
    ) -> Result<(), String> {
        let answered = self.mark_noticed(
            &assistant.id,
            card,
            |one| (one.answer.is_none() && line.is_none_or(|line| line == one.id)).then_some(answer),
            now,
        )?;
        if answered.is_empty() {
            return Err("That was already answered.".to_owned());
        }
        if answer == Answer::Refused {
            return self.change_noticing(&assistant.id, |noticing| {
                noticing.refused.extend(answered.iter().map(|one| one.gist().to_owned()));
            });
        }
        let mut problem = None;
        for one in answered {
            if let Err(why) = self.keep_noticed(assistant, &one, now) {
                // Not kept: its line waits again.
                let id = one.id.clone();
                self.mark_noticed(&assistant.id, card, |line| (line.id == id).then_some(None), now)?;
                problem = Some(why);
            }
        }
        problem.map_or(Ok(()), Err)
    }

    /// Notes answers in a card, those `say` has one for, and gives the lines they're of.
    fn mark_noticed<A: Into<Option<Answer>>>(
        &self,
        id: &str,
        card: u64,
        say: impl Fn(&Noticed) -> Option<A>,
        now: i64,
    ) -> Result<Vec<Noticed>, String> {
        self.with_files(id, |home| {
            let thread = Thread::at(&home.thread());
            let message = thread.messages().into_iter().find(|message| message.id == card);
            let Some(Card::Noticed { mut noticed }) = message.and_then(|message| message.card) else {
                return Err("There's no such card.".to_owned());
            };
            let mut changed = Vec::new();
            for one in &mut noticed {
                if let Some(answer) = say(one) {
                    one.answer = answer.into();
                    changed.push(one.clone());
                }
            }
            let state = if noticed.iter().any(|one| one.answer.is_none()) {
                CardState::Later
            } else if noticed.iter().any(|one| one.answer == Some(Answer::Kept)) {
                CardState::Allowed
            } else {
                CardState::Denied
            };
            if !changed.is_empty() {
                let card_now = Card::Noticed { noticed };
                thread.mark_sent(card, state, Some(card_now), now).map_err(|error| error.to_string())?;
            }
            Ok(changed)
        })
    }

    fn keep_noticed(&self, assistant: &Assistant, one: &Noticed, now: i64) -> Result<(), String> {
        // Its words were checked against the person's when it was noticed, and they said yes to it.
        let said = Said { message: one.from_message, text: one.why.clone(), what_it_does: false };
        let learned = match &one.what {
            What::Job { job } => {
                let mut job = job.as_ref().clone();
                (job.from, job.why) = (Origin::Chat, one.why.clone());
                let by = By::Chat { quote: one.why.clone(), message: one.from_message };
                return self.change_with_line(&assistant.id, Some(by), "Job set", "", Some(&job), now).map(drop);
            }
            What::Fact => self.with_files(&assistant.id, |home| {
                let date = Local.timestamp_opt(now, 0).single();
                let date = date.map(|at| at.format("%Y-%m-%d").to_string()).unwrap_or_default();
                let mut facts = learning::load_memory(&home.memory());
                let fact = learning::remember(&mut facts, &one.text, &one.why, Some(&said), &date)?;
                learning::save_memory(&home.memory(), &facts).map_err(|error| error.to_string())?;
                Ok::<_, String>((fact.id, fact.text))
            }),
            What::Rule { rule } => self.with_files(&assistant.id, |home| {
                let mut rules = learning::load_rules(&home.rules());
                let rule = learning::keep(&mut rules, (&one.text, *rule, None), &said, now);
                learning::save_rules(&home.rules(), &rules).map_err(|error| error.to_string())?;
                Ok::<_, String>((rule.id, rule.text))
            }),
        }?;
        self.note_learned(assistant, Ok(learned), one.what == What::Fact, now);
        Ok(())
    }
}
