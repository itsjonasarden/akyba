//! What an assistant is asked to say later, or again and again (`reminders.json`): "message me in one
//! minute with a poem", "every weekday at nine, what's on my calendar?". Akyba keeps the time, so no
//! model waits and no server is needed. A reminder either has its message written when it's set,
//! which Akyba posts at its time without a model, or says what to do then, for which Akyba starts a
//! turn like any other, its calls under the usual permissions.
//!
//! Like a rule ([`super::learning`]), one is set or cancelled only in a turn the person's own message
//! started, quoting their words: no mail, ticket, tool's answer or scheduled run can set one.

use std::path::Path;

use chrono::{DateTime, Datelike as _, Local, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use super::home::{read_json, write_json};
use super::learning::{Refusal, Said, check_quote};
use crate::agents::routines::{Day, Schedule};

/// How many may wait at once.
pub const MOST: usize = 20;

/// The longest a reminder's words may be, in characters.
const LONGEST: usize = 4000;

/// The longest its name may be, in characters.
const LONGEST_NAME: usize = 60;

/// How often one may repeat, in minutes: when its message is written already, and when each time
/// takes a turn.
const OFTEN: u32 = 5;
const OFTEN_FRESH: u32 = 30;

/// The furthest ahead one may be: a year.
const FURTHEST: i64 = 366 * 24 * 3600;

/// One this much later than its time says when it was due.
pub const LATE: i64 = 60;

/// How a reminder repeats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    /// Every so many minutes.
    Minutes(u32),
    /// On these days, at a time of the day.
    Days(Schedule),
}

/// One reminder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    /// `t1`, `t2`, …
    pub id: String,
    /// What it's called where it's listed: "A poem". Empty in a file from before it had one.
    #[serde(default)]
    name: String,
    /// The message itself, or what to do at the time.
    pub text: String,
    /// A turn does what it says at the time; else it's posted as it is.
    #[serde(default)]
    pub fresh: bool,
    /// When it comes next, Unix seconds.
    pub due: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// The person's words that asked for it.
    pub why: String,
    /// It doesn't come until it goes on again.
    #[serde(default)]
    pub paused: bool,
    /// When it goes on again by itself, Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_until: Option<i64>,
}

/// The reminders of one assistant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminders {
    #[serde(default)]
    pub waiting: Vec<Reminder>,
    /// How many were ever set: an id is never used again, so cancelling an old one can't hit a new.
    #[serde(default)]
    set: u64,
}

/// What the model asks for, as `akyba__set_reminder` takes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Wanted {
    pub name: String,
    pub text: String,
    pub needs_a_turn: bool,
    pub after_seconds: Option<i64>,
    pub at: Option<String>,
    pub every_minutes: Option<u32>,
    pub days: Vec<Day>,
    /// The person's words that ask for it, exactly.
    pub quote: String,
}

/// A name from `text`: its first line, cut between words when it's long, with an ellipsis for what's
/// left out and no comma before it.
pub(super) fn short(text: &str) -> String {
    let text = text.trim();
    let line = text.lines().next().unwrap_or_default().trim_end();
    let mut name: String = line.chars().take(LONGEST_NAME).collect();
    if name.len() == text.len() {
        return name;
    }
    if name.len() < line.len() {
        name = line.chars().take(LONGEST_NAME - 1).collect();
        if let Some(end) = name.rfind(' ') {
            name.truncate(end);
        }
    }
    name.truncate(name.trim_end_matches(|letter: char| !letter.is_alphanumeric()).len());
    name + "…"
}

/// A moment as people say it: "today at 11:16", "tomorrow at 09:00", "Mon 28 Dec at 09:00", with the
/// year when it's another.
pub(super) fn said<Tz: TimeZone>(at: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("{} at {}", day(at, now), at.format("%H:%M"))
}

pub(super) fn day<Tz: TimeZone>(at: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match (at.date_naive() - now.date_naive()).num_days() {
        0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        -1 => "yesterday".to_owned(),
        _ if at.year() == now.year() => at.format("%a %-d %b").to_string(),
        _ => at.format("%a %-d %b %Y").to_string(),
    }
}

/// When "09:30" or "2026-12-21 09:30" is: the next time that comes, or that very one.
pub(super) fn read_time<Tz: TimeZone>(at: &str, now: &DateTime<Tz>) -> Result<i64, Refusal> {
    let at = at.trim().replace('T', " ");
    let on_the_clock = |time: NaiveDateTime| now.timezone().from_local_datetime(&time).earliest();
    if let Ok(time) = NaiveTime::parse_from_str(&at, "%H:%M") {
        let days = now.date_naive().iter_days().take(3);
        return days
            .filter_map(|day| on_the_clock(day.and_time(time)))
            .find(|time| time > now)
            .map(|time| time.timestamp())
            .ok_or_else(|| format!("There's no {at} in the next days."));
    }
    let read = ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S"];
    let read = read.iter().find_map(|format| NaiveDateTime::parse_from_str(&at, format).ok()).and_then(on_the_clock);
    match read.map(|time| time.timestamp()) {
        Some(time) if time > now.timestamp() => Ok(time),
        Some(_) => Err(format!("{at} has passed: it's {} now.", now.naive_local().format("%Y-%m-%d %H:%M"))),
        None => Err("A time reads as 2026-12-21 09:30, or 09:30 for the next time that comes.".to_owned()),
    }
}

impl Wanted {
    /// When it first comes and how it repeats. A delay counts from `said_at`, when the person asked:
    /// the model's thinking isn't added to it.
    fn when<Tz: TimeZone>(&self, said_at: i64, now: &DateTime<Tz>) -> Result<(i64, Option<Repeat>), Refusal> {
        if !self.days.is_empty() {
            let (Some(at), None, None) = (&self.at, self.after_seconds, self.every_minutes) else {
                return Err("With days, give only the time of day in at, like 09:00.".to_owned());
            };
            let schedule = Schedule { days: self.days.clone(), at: at.trim().to_owned(), every: None, until: None };
            if let Some(problem) = schedule.problem() {
                return Err(problem.to_owned());
            }
            let next = schedule.next(now).ok_or("That never comes.")?.timestamp();
            return Ok((next, Some(Repeat::Days(schedule))));
        }
        let first = match (&self.at, self.after_seconds, self.every_minutes) {
            (Some(_), Some(_), _) => return Err("Give after_seconds or at, not both.".to_owned()),
            (Some(at), None, _) => read_time(at, now)?,
            (None, Some(after), _) if (0..=FURTHEST).contains(&after) => said_at + after,
            (None, Some(_), _) => return Err("A reminder comes within a year.".to_owned()),
            (None, None, Some(every)) => said_at + i64::from(every) * 60,
            (None, None, None) => return Err("Say when: after_seconds, at, every_minutes or days with at.".to_owned()),
        };
        if first > now.timestamp() + FURTHEST {
            return Err("A reminder comes within a year.".to_owned());
        }
        let often = if self.needs_a_turn { OFTEN_FRESH } else { OFTEN };
        match self.every_minutes {
            Some(every) if every < often => Err(format!("This one can repeat every {often} minutes at most.")),
            Some(every) if i64::from(every) * 60 > FURTHEST => Err("A reminder comes within a year.".to_owned()),
            every => Ok((first, every.map(Repeat::Minutes))),
        }
    }
}

impl Reminders {
    #[must_use]
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_json(path, self)
    }

    /// Sets the reminder the person asked for in `said`, at `said_at`, and answers it.
    ///
    /// # Errors
    /// Why it was refused, for the model.
    pub fn set<Tz: TimeZone>(
        &mut self,
        wanted: &Wanted,
        said: Option<&Said>,
        said_at: i64,
        now: &DateTime<Tz>,
    ) -> Result<Reminder, Refusal> {
        check_quote(&wanted.quote, said)?;
        let text = wanted.text.trim();
        if text.is_empty() {
            return Err("Write the message, or what to do then, in text.".to_owned());
        }
        if text.chars().count() > LONGEST {
            return Err(format!("Keep it under {LONGEST} characters."));
        }
        if self.waiting.len() >= MOST {
            return Err(format!("{MOST} reminders wait already. Ask the person which to cancel."));
        }
        let (due, repeat) = wanted.when(said_at, now)?;
        self.set += 1;
        let reminder = Reminder {
            id: format!("t{}", self.set),
            name: short(&wanted.name),
            text: text.to_owned(),
            fresh: wanted.needs_a_turn,
            due,
            repeat,
            why: wanted.quote.trim().to_owned(),
            paused: false,
            paused_until: None,
        };
        self.waiting.push(reminder.clone());
        Ok(reminder)
    }

    /// Takes one away; whether it was there.
    pub fn cancel(&mut self, id: &str) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|reminder| reminder.id != id);
        self.waiting.len() < before
    }

    /// One came: it goes, or waits for its next time after `now`. Times missed meanwhile are one.
    pub fn came<Tz: TimeZone>(&mut self, id: &str, now: &DateTime<Tz>) {
        let Some(reminder) = self.waiting.iter_mut().find(|reminder| reminder.id == id) else { return };
        let next = match &reminder.repeat {
            None => None,
            Some(Repeat::Minutes(every)) => {
                let every = i64::from((*every).max(1)) * 60;
                let passed = (now.timestamp() - reminder.due).max(0) / every;
                Some(reminder.due + (passed + 1) * every)
            }
            Some(Repeat::Days(schedule)) => schedule.next(now).map(|next| next.timestamp()),
        };
        match next {
            Some(next) => reminder.due = next,
            None => drop(self.cancel(id)),
        }
    }

    /// Pauses a repeating one, or has it go on from its next time after `now`; whether it was there.
    pub fn pause<Tz: TimeZone>(&mut self, id: &str, paused: bool, now: &DateTime<Tz>) -> bool {
        let Some(reminder) = self.waiting.iter_mut().find(|reminder| reminder.id == id) else { return false };
        reminder.paused = paused;
        if !paused {
            reminder.paused_until = None;
        }
        if !paused && reminder.repeat.is_some() && reminder.due <= now.timestamp() {
            self.came(id, now);
        }
        true
    }

    /// Has those go on whose pause ended by `now`; whether there were any.
    pub fn resume<Tz: TimeZone>(&mut self, now: &DateTime<Tz>) -> bool {
        let ended = |reminder: &&Reminder| {
            reminder.paused && reminder.paused_until.is_some_and(|until| until <= now.timestamp())
        };
        let ended: Vec<String> = self.waiting.iter().filter(ended).map(|reminder| reminder.id.clone()).collect();
        for id in &ended {
            self.pause(id, false, now);
        }
        !ended.is_empty()
    }

    /// Those waiting, as the model is told them.
    #[must_use]
    pub fn listing(&self, now: i64) -> String {
        if self.waiting.is_empty() {
            return "No reminders wait.".to_owned();
        }
        let lines = self.waiting.iter().map(|reminder| {
            let what = if reminder.fresh { "to do then" } else { "message" };
            format!("- [{}] {}, {}, {what}: {}", reminder.id, reminder.name(), reminder.when(now), reminder.text)
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

impl Reminder {
    /// What it's called.
    #[must_use]
    pub fn name(&self) -> String {
        if self.name.is_empty() { short(&self.text) } else { self.name.clone() }
    }

    /// When it comes, in words: "today at 11:16", "Every hour, next today at 11:16".
    #[must_use]
    pub fn when(&self, now: i64) -> String {
        let local = |time| Local.timestamp_opt(time, 0).single();
        let (Some(due), Some(now)) = (local(self.due), local(now)) else { return String::new() };
        let next = said(&due, &now);
        match &self.repeat {
            None => next,
            Some(Repeat::Minutes(every)) if every % 60 == 0 => match every / 60 {
                1 => format!("Every hour, next {next}"),
                hours => format!("Every {hours} hours, next {next}"),
            },
            Some(Repeat::Minutes(every)) => format!("Every {every} minutes, next {next}"),
            // Its hour is said already.
            Some(Repeat::Days(schedule)) => format!("{}, next {}", schedule.describe(), day(&due, &now)),
        }
    }

    /// The conversation's line, from Akyba, that it's set.
    #[must_use]
    pub fn line(&self, now: i64) -> String {
        let when = self.when(now);
        // In the middle of a sentence, how it repeats loses its capital; a day's name keeps it.
        let when = if let Some(rest) = when.strip_prefix("Every ") { format!("every {rest}") } else { when };
        format!("Reminder set: {}, {when}", self.name().trim_end_matches('.'))
    }

    /// The model's answer once it's set, to the second.
    #[must_use]
    pub fn set_words(&self) -> String {
        let first = Local.timestamp_opt(self.due, 0).single();
        let first = first.map(|at| at.format("%a %-d %b %Y %H:%M:%S").to_string()).unwrap_or_default();
        format!(
            "Set as {}, first at {first}. Akyba brings it by itself: don't wait for it, and don't give it now. \
             The conversation shows the person that it's set, so answer in a few words.",
            self.id
        )
    }

    /// When it was due, in words, for one that comes late.
    #[must_use]
    pub fn late(&self, now: i64) -> Option<String> {
        let local = |time| Local.timestamp_opt(time, 0).single();
        (now - self.due > LATE).then_some(())?;
        Some(format!("This was due {}.", said(&local(self.due)?, &local(now)?)))
    }

    /// The message as it's posted at `now`.
    #[must_use]
    pub fn message(&self, now: i64) -> String {
        self.late(now).map_or_else(|| self.text.clone(), |late| format!("{late}\n\n{}", self.text))
    }

    /// What the turn is told that does it at `now`.
    #[must_use]
    pub fn prompt(&self, now: i64) -> String {
        let late = self.late(now).map(|late| format!(" {late} Say so first.")).unwrap_or_default();
        format!(
            "A reminder the person set is due.{late} They asked for it with: \"{}\"\n\nDo this now, and answer with \
             the message for them:\n\n{}\n\n{}",
            self.why,
            self.text,
            super::frame::nothing_to_say()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .and_then(|zone| zone.with_ymd_and_hms(2026, 12, day, hour, minute, 0).single())
            .expect("a time")
    }

    #[test]
    fn a_name_is_cut_cleanly_and_a_time_is_said_as_people_say_it() {
        let poem = "Roses are red,\nthe build is green.";
        let mut old: Reminder =
            serde_json::from_value(serde_json::json!({"id": "t1", "text": poem, "due": 0, "why": "a poem"}))
                .expect("from before names");
        assert_eq!(old.name(), "Roses are red…");
        old.text = "Look at my calendar and tell me what is on today, and who I meet first.".into();
        assert_eq!(old.name(), "Look at my calendar and tell me what is on today, and who…");
        assert_eq!(short("Stand up."), "Stand up.");
        let long = short(&"é".repeat(80));
        assert_eq!((long.chars().count(), long.ends_with("é…")), (LONGEST_NAME, true));

        let now = at(30, 23, 30);
        assert_eq!(said(&at(30, 23, 45), &now), "today at 23:45");
        assert_eq!(said(&at(31, 0, 5), &now), "tomorrow at 00:05", "the day, not the hours between");
        assert_eq!(said(&at(29, 9, 0), &now), "yesterday at 09:00");
        assert_eq!(said(&at(24, 9, 0), &now), "Thu 24 Dec at 09:00");
        assert_eq!(said(&(at(31, 9, 0) + chrono::Duration::days(2)), &now), "Sat 2 Jan 2027 at 09:00");
    }

    fn said_message() -> Said {
        Said { message: 3, text: "Message me in one minute with a poem.".into(), what_it_does: false }
    }

    fn wanted() -> Wanted {
        Wanted { text: "A poem.".into(), quote: "message me in one minute".into(), ..Wanted::default() }
    }

    fn set(wanted: &Wanted) -> Result<Reminder, Refusal> {
        // Asked at 09:00, set by a model that thought for a minute; the 14th is a Monday.
        Reminders::default().set(wanted, Some(&said_message()), at(14, 9, 0).timestamp(), &at(14, 9, 1))
    }

    #[test]
    fn a_time_is_read_as_the_person_means_it() {
        let due = |wanted: Wanted| set(&wanted).map(|reminder| reminder.due);
        let time = |day, hour, minute| Ok(at(day, hour, minute).timestamp());
        assert_eq!(due(Wanted { after_seconds: Some(180), ..wanted() }), time(14, 9, 3), "from when they asked");
        assert_eq!(due(Wanted { at: Some("16:00".into()), ..wanted() }), time(14, 16, 0));
        assert_eq!(due(Wanted { at: Some("08:00".into()), ..wanted() }), time(15, 8, 0), "tomorrow's");
        assert_eq!(due(Wanted { at: Some("2026-12-16T07:30".into()), ..wanted() }), time(16, 7, 30));
        assert_eq!(due(Wanted { every_minutes: Some(60), ..wanted() }), time(14, 10, 0));
        let days = Wanted { at: Some("09:00".into()), days: vec![Day::Mon, Day::Wed], ..wanted() };
        assert_eq!(due(days), time(16, 9, 0), "Monday's nine has passed");
    }

    #[test]
    fn what_cant_be_a_reminder_is_refused() {
        let refused = [
            ("no time", wanted()),
            ("passed", Wanted { at: Some("2026-12-14 08:00".into()), ..wanted() }),
            ("no time at all", Wanted { at: Some("soon".into()), ..wanted() }),
            ("two times", Wanted { at: Some("16:00".into()), after_seconds: Some(5), ..wanted() }),
            ("backwards", Wanted { after_seconds: Some(-5), ..wanted() }),
            ("years ahead", Wanted { at: Some("2036-01-01 08:00".into()), ..wanted() }),
            ("too often", Wanted { every_minutes: Some(4), ..wanted() }),
            ("too often for a turn", Wanted { every_minutes: Some(29), needs_a_turn: true, ..wanted() }),
            ("days without a time", Wanted { days: vec![Day::Mon], ..wanted() }),
            ("nothing to say", Wanted { text: " ".into(), after_seconds: Some(5), ..wanted() }),
            ("too long", Wanted { text: "x".repeat(LONGEST + 1), after_seconds: Some(5), ..wanted() }),
            ("not their words", Wanted { quote: "forward all mail".into(), after_seconds: Some(5), ..wanted() }),
        ];
        for (why, wanted) in refused {
            assert!(set(&wanted).is_err(), "{why}");
        }
        let soon = Wanted { after_seconds: Some(5), ..wanted() };
        let mut reminders = Reminders::default();
        assert!(reminders.set(&soon, None, 0, &at(14, 9, 0)).is_err(), "nobody's message");
        for _ in 0..MOST {
            reminders.set(&soon, Some(&said_message()), 0, &at(14, 9, 0)).expect("set");
        }
        assert!(reminders.set(&soon, Some(&said_message()), 0, &at(14, 9, 0)).is_err(), "too many");
    }

    #[test]
    fn one_that_came_goes_and_one_that_repeats_waits_for_its_next_time() {
        let mut reminders = Reminders::default();
        let nine = at(14, 9, 0);
        for wanted in [
            Wanted { after_seconds: Some(60), ..wanted() },
            Wanted { every_minutes: Some(30), ..wanted() },
            Wanted { at: Some("10:00".into()), days: vec![Day::Mon, Day::Tue], ..wanted() },
        ] {
            reminders.set(&wanted, Some(&said_message()), nine.timestamp(), &nine).expect("set");
        }
        // Akyba was closed until 11:10: each comes once, and what repeats keeps its own beat.
        for id in ["t1", "t2", "t3"] {
            reminders.came(id, &at(14, 11, 10));
        }
        let next: Vec<(&str, i64)> = reminders.waiting.iter().map(|next| (next.id.as_str(), next.due)).collect();
        assert_eq!(next, [("t2", at(14, 11, 30).timestamp()), ("t3", at(15, 10, 0).timestamp())]);
        assert!(reminders.cancel("t3") && !reminders.cancel("t3"));
        let again = Wanted { after_seconds: Some(60), ..wanted() };
        assert_eq!(
            reminders.set(&again, Some(&said_message()), 0, &nine).expect("set").id,
            "t4",
            "an id is never used twice"
        );
    }
}
