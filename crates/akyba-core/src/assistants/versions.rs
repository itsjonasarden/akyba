//! What an assistant was told it does, and the jobs that came of it, as they were each time they changed
//! (`versions.json`): so there's an answer to "since when does it do this?", and a way back that takes no
//! model. A version is the text and every job as it stood, when, and what made it. It says nothing of
//! servers or tools' permissions: going back to one never brings those back.
//!
//! The history is only ever an extra. One that can't be read is put aside and a new one begun; the
//! assistant works on.

use std::path::Path;

use chrono::{Local, TimeZone as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::home::{read_json, write_json};
use super::jobs::{DIGEST, Job, QUIET, STATUS, When, mid_sentence};
use super::length::{self, Length};
use super::personality::{Level, Personality};
use super::reminders::{said, short};

/// How many are kept.
pub const MOST: usize = 100;

/// How long after one change by hand another is still the same edit, in seconds.
const ONE_EDIT: i64 = 5 * 60;

/// What made a version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum By {
    /// It was so when the history began.
    Start,
    /// The person, in Settings.
    Hand,
    /// Words of theirs in the conversation.
    Chat { quote: String, message: u64 },
    /// Going back to version `to`, of `at`.
    Restore { to: u64, at: i64 },
}

/// What an assistant was told and does, as it stands at a moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stood {
    pub text: String,
    pub personality: Personality,
    pub length: Length,
    pub jobs: Vec<Job>,
}

impl Stood {
    /// Whether nothing was asked of it yet.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
            && self.jobs.is_empty()
            && self.personality == Personality::default()
            && self.length == Length::default()
    }
}

fn is_normal(length: &Length) -> bool {
    *length == Length::default()
}

/// One version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// Counts up from 1.
    pub number: u64,
    /// Unix seconds.
    pub at: i64,
    pub text: String,
    /// The level and the person's own text, never a persona's words: those are always today's.
    #[serde(default)]
    pub personality: Personality,
    /// How long its messages are: the choice and the person's text, never the built-in words.
    #[serde(default, skip_serializing_if = "is_normal")]
    pub length: Length,
    /// Every job but one-time reminders, which come and go by themselves.
    pub jobs: Vec<Job>,
    pub by: By,
    /// What changed from the one before, on a line.
    pub changed: String,
}

/// A piece of a version beside what's there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Both,
    /// Only the version has it: going back brings it.
    Then,
    /// Only now has it: going back takes it away.
    Now,
}

/// The longest text compared word by word, in words; past it the whole of each is shown.
const COMPARED: usize = 2000;

/// The text of a version beside the text now, in runs of words, in reading order.
#[must_use]
pub fn compared(then: &str, now: &str) -> Vec<(Side, String)> {
    let words = |text: &str| text.split_inclusive(char::is_whitespace).map(str::to_owned).collect::<Vec<_>>();
    beside(&words(then), &words(now)).into_iter().fold(Vec::new(), |mut runs: Vec<(Side, String)>, (side, word)| {
        if let Some((_, run)) = runs.last_mut().filter(|(last, _)| *last == side) {
            run.push_str(&word);
            return runs;
        }
        // The last word of either ends without a space of its own.
        if let Some((_, run)) = runs.last_mut().filter(|(_, run)| !run.ends_with(char::is_whitespace)) {
            run.push(' ');
        }
        runs.push((side, word));
        runs
    })
}

/// `then` and `now` as one list, what they share once.
fn beside(then: &[String], now: &[String]) -> Vec<(Side, String)> {
    let all = |side, of: &[String]| of.iter().map(|word| (side, word.clone())).collect::<Vec<_>>();
    if then.len() > COMPARED || now.len() > COMPARED {
        return [all(Side::Now, now), all(Side::Then, then)].concat();
    }
    // The last word of a text ends without a space: that alone doesn't make it another.
    let same = |a: &String, b: &String| a.trim_end() == b.trim_end();
    let mut shared = vec![vec![0_u16; now.len() + 1]; then.len() + 1];
    for (at, word) in then.iter().enumerate().rev() {
        for (index, other) in now.iter().enumerate().rev() {
            shared[at][index] = if same(word, other) {
                shared[at + 1][index + 1] + 1
            } else {
                shared[at + 1][index].max(shared[at][index + 1])
            };
        }
    }
    let (mut at, mut index, mut merged) = (0, 0, Vec::new());
    while at < then.len() && index < now.len() {
        if same(&then[at], &now[index]) {
            merged.push((Side::Both, then[at].clone()));
            (at, index) = (at + 1, index + 1);
        } else if shared[at][index + 1] >= shared[at + 1][index] {
            merged.push((Side::Now, now[index].clone()));
            index += 1;
        } else {
            merged.push((Side::Then, then[at].clone()));
            at += 1;
        }
    }
    merged.extend(all(Side::Now, &now[index..]));
    merged.extend(all(Side::Then, &then[at..]));
    merged
}

impl Version {
    /// When it was made: "Today at 09:12", "Fri 18 Dec at 14:00".
    #[must_use]
    pub fn when(&self, now: i64) -> String {
        let when = time_words(self.at, now);
        let mut letters = when.chars();
        letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
    }

    /// What made it, in words.
    #[must_use]
    pub fn by_words(&self, now: i64) -> String {
        match &self.by {
            By::Start => "Where its history begins".to_owned(),
            By::Hand => "Changed by you".to_owned(),
            By::Chat { quote, .. } => format!("You asked: “{}”", short(quote)),
            By::Restore { at, .. } => format!("Back to {}", time_words(*at, now)),
        }
    }

    /// Its jobs beside those there are now, a line each.
    #[must_use]
    pub fn jobs_beside(&self, now: &[Job]) -> Vec<(Side, String)> {
        let line = |job: &Job| {
            let line = job.lasting_line();
            if job.on { line } else { format!("{line} (paused)") }
        };
        let now = lasting(now);
        let mut lines = Vec::new();
        for job in &self.jobs {
            match now.iter().find(|other| other.id == job.id) {
                Some(other) if line(other) == line(job) => lines.push((Side::Both, line(job))),
                other => {
                    lines.extend(other.map(|other| (Side::Now, line(other))));
                    lines.push((Side::Then, line(job)));
                }
            }
        }
        let gone = now.iter().filter(|job| !self.jobs.iter().any(|kept| kept.id == job.id));
        lines.extend(gone.map(|job| (Side::Now, line(job))));
        lines
    }

    fn is(&self, stood: &Stood) -> bool {
        self.text == stood.text
            && self.personality == stood.personality
            && self.length == stood.length
            && self.jobs == stood.jobs
    }
}

/// An assistant's versions, oldest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Versions {
    pub kept: Vec<Version>,
}

/// The jobs a version keeps.
fn lasting(jobs: &[Job]) -> Vec<Job> {
    let once = |job: &&Job| !matches!(&job.when, When::Reminder(reminder) if reminder.repeat.is_none());
    let mut jobs: Vec<Job> = jobs.iter().filter(once).cloned().collect();
    // When a repeating one comes next isn't a change.
    for job in &mut jobs {
        if let When::Reminder(reminder) = &mut job.when {
            reminder.due = 0;
        }
    }
    jobs.sort_by(|a, b| a.id.cmp(&b.id));
    jobs
}

impl Versions {
    /// Those in the file; each that can't be read is left out.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let read: Vec<Value> = read_json(path).unwrap_or_default();
        Self { kept: read.into_iter().filter_map(|version| serde_json::from_value(version).ok()).collect() }
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if path.exists() && read_json::<Vec<Value>>(path).is_none() {
            let _ = std::fs::rename(path, path.with_extension("unreadable.json"));
        }
        write_json(path, &self.kept)
    }

    #[must_use]
    pub fn get(&self, number: u64) -> Option<&Version> {
        self.kept.iter().find(|version| version.number == number)
    }

    /// Keeps what `stood` at `now`; whether anything had changed. `ran` is when the
    /// assistant last ran: a change by hand soon after another, with no run between them, is the same
    /// edit, as are two that one message asked for.
    pub fn note(&mut self, stood: &Stood, by: By, ran: i64, now: i64) -> bool {
        let stood = Stood {
            text: stood.text.trim().to_owned(),
            personality: stood.personality.clone(),
            length: stood.length.clone(),
            jobs: lasting(&stood.jobs),
        };
        if self.kept.last().is_some_and(|last| last.is(&stood)) {
            return false;
        }
        let same = self.kept.last().is_some_and(|last| match (&last.by, &by) {
            (By::Hand, By::Hand) => now - last.at <= ONE_EDIT && ran <= last.at,
            (By::Chat { message: before, .. }, By::Chat { message, .. }) => before == message,
            _ => false,
        });
        let number = self.kept.last().map_or(1, |last| last.number + 1);
        let replaced = if same { self.kept.pop() } else { None };
        let (number, by) = replaced.map_or((number, by), |last| (last.number, last.by));
        let before = self.kept.last();
        if before.is_some_and(|before| before.is(&stood)) {
            // The edit was taken back before anything ran.
            return true;
        }
        let changed = before.map_or_else(|| "The first one".to_owned(), |before| what_changed(before, &stood));
        let Stood { text, personality, length, jobs } = stood;
        self.kept.push(Version { number, at: now, text, personality, length, jobs, by, changed });
        let past = self.kept.len().saturating_sub(MOST);
        self.kept.drain(..past);
        true
    }

    /// These for someone else: without the person's words.
    #[must_use]
    pub fn shared(mut self) -> Self {
        for version in &mut self.kept {
            for job in &mut version.jobs {
                job.why = String::new();
                if let When::Reminder(reminder) = &mut job.when {
                    reminder.why = String::new();
                }
            }
            version.jobs.retain(|job| !matches!(job.when, When::Reminder(_)));
            if matches!(version.by, By::Chat { .. }) {
                version.by = By::Hand;
            }
        }
        self
    }
}

fn time_words(at: i64, now: i64) -> String {
    let local = |time| Local.timestamp_opt(time, 0).single();
    local(at).zip(local(now)).map_or_else(String::new, |(at, now)| said(&at, &now))
}

/// A job's name at the start of a sentence: "Digest", "What's on my ClickUp list".
fn name(job: &Job) -> String {
    match job.id.as_str() {
        DIGEST => "Digest".to_owned(),
        STATUS => "Daily status".to_owned(),
        QUIET => "Quiet hours".to_owned(),
        _ => {
            let words = short(&job.what);
            let mut letters = words.chars();
            letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
        }
    }
}

/// Where a job's time went: the time alone when only that changed.
fn moved(before: &Job, after: &Job) -> String {
    let once = |job: &Job| job.schedule().filter(|schedule| schedule.every.is_none()).cloned();
    if let (Some(was), Some(is)) = (once(before), once(after))
        && was.days == is.days
    {
        return format!("{} moved to {}", name(after), is.at);
    }
    let when = after.when_words(0);
    let mut when = when.split(", next ").next().unwrap_or_default().to_owned();
    if let When::Quiet { from, until, urgent } = &after.when {
        let still = matches!(&before.when, When::Quiet { from: was, until: had, .. } if was == from && had == until);
        when = match (still, urgent) {
            (true, true) => return "Quiet hours let what's urgent through".to_owned(),
            (true, false) => return "Quiet hours let nothing through".to_owned(),
            _ => format!("{from} to {until}"),
        };
    } else {
        when = mid_sentence(&when);
    }
    format!("{} moved to {when}", name(after))
}

/// What changed from `before`, on a line, without a model: the first change, and how many more.
fn what_changed(before: &Version, stood: &Stood) -> String {
    let jobs = &stood.jobs;
    let mut changes = Vec::new();
    for job in jobs {
        let Some(was) = before.jobs.iter().find(|was| was.id == job.id) else {
            changes.push(match job.id.as_str() {
                DIGEST | STATUS | QUIET => format!("{} added", name(job)),
                _ => format!("New: {}", job.lasting_line()),
            });
            continue;
        };
        if was.on != job.on {
            changes.push(format!("{} {}", name(job), if job.on { "goes on" } else { "paused" }));
        } else if was.what != job.what {
            changes.push(format!("{} is now: {}", name(was), short(&job.what)));
        } else if was.when_words(0) != job.when_words(0) && job.schedule().is_some() == was.schedule().is_some() {
            changes.push(moved(was, job));
        } else if matches!(was.when, When::Comes(None)) && was.when != job.when {
            changes.push(format!("{} began", name(job)));
        } else if was.when != job.when {
            changes.push(format!("{} looks somewhere else", name(job)));
        }
    }
    for was in before.jobs.iter().filter(|was| !jobs.iter().any(|job| job.id == was.id)) {
        changes.push(format!("{} stopped", name(was)));
    }
    let (was, is) = (&before.personality, &stood.personality);
    if was.level != is.level {
        changes.push(format!("Personality set to {}", is.level.name()));
    } else if was.own != is.own {
        changes.push(if is.level == Level::Own {
            "How it talks reworded".to_owned()
        } else {
            "Your words for how it talks changed".to_owned()
        });
    }
    let (was, is) = (&before.length, &stood.length);
    if was.level != is.level {
        changes.push(format!("Length set to {}", is.level.name()));
    } else if was.own != is.own {
        changes.push(if is.level == length::Level::Own {
            "How long it writes reworded".to_owned()
        } else {
            "Your words for how long it writes changed".to_owned()
        });
    }
    if before.text != stood.text && changes.is_empty() {
        return "Other words, the same jobs".to_owned();
    }
    match changes.len() {
        // Only whose words a job came from.
        0 => "Asked for anew".to_owned(),
        1 => changes.remove(0),
        2 => format!("{}, and 1 more change", changes[0]),
        more => format!("{}, and {} more changes", changes[0], more - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::routines::{Day, Schedule};
    use crate::assistants::jobs::Origin;

    fn job(id: &str, what: &str, at: &str) -> Job {
        Job {
            id: id.into(),
            what: what.into(),
            when: When::Times(Schedule { days: Day::ALL[..5].to_vec(), ..Schedule::daily(at) }),
            on: true,
            until: None,
            from: Origin::Text,
            why: "every weekday".into(),
            needs: None,
        }
    }

    fn stood(text: &str, jobs: &[Job]) -> Stood {
        Stood { text: text.into(), jobs: jobs.to_vec(), ..Stood::default() }
    }

    fn lines(versions: &Versions) -> Vec<&str> {
        versions.kept.iter().map(|version| version.changed.as_str()).collect()
    }

    #[test]
    fn each_version_says_what_changed_in_words() {
        let mut versions = Versions::default();
        let mut now = 0;
        let mut note = |jobs: &[Job], text: &str| {
            now += 1000;
            versions.note(&stood(text, jobs), By::Hand, now, now)
        };
        let digest = |at: &str| Job { when: When::Digest(Schedule::daily(at)), ..job(DIGEST, "what came in", at) };
        let quiet = |from: &str| Job {
            when: When::Quiet { from: from.into(), until: "07:00".into(), urgent: false },
            ..job(QUIET, "", "")
        };
        assert!(note(&[digest("08:00")], "a"));
        assert!(!note(&[digest("08:00")], " a "), "the same text and jobs make none");
        note(&[digest("09:00")], "a");
        note(&[digest("09:00"), job("j1", "what's on my list", "09:00")], "b");
        note(&[digest("09:00"), Job { on: false, ..job("j1", "what's on my list", "09:00") }], "b");
        note(&[digest("09:00"), Job { on: false, ..job("j1", "what's on my list", "09:00") }], "c");
        note(&[quiet("22:00")], "c");
        note(&[quiet("21:00")], "c");
        assert_eq!(
            lines(&versions),
            [
                "The first one",
                "Digest moved to 09:00",
                "New: Weekdays at 09:00: what's on my list",
                "What's on my list paused",
                "Other words, the same jobs",
                "Quiet hours added, and 2 more changes",
                "Quiet hours moved to 21:00 to 07:00",
            ]
        );
    }

    #[test]
    fn a_version_says_how_it_talked_in_the_persons_choice_and_never_the_built_in_words() {
        let mut versions = Versions::default();
        for (level, own, now) in [
            (Level::Balanced, "", 0),
            (Level::Subtle, "", 1000),
            (Level::Own, "Like a ship's log.", 2000),
            (Level::Own, "Like a captain's log.", 3000),
        ] {
            let personality = Personality { level, own: own.into() };
            assert!(versions.note(&Stood { personality, ..Stood::default() }, By::Hand, i64::MAX, now));
        }
        assert_eq!(
            lines(&versions),
            ["The first one", "Personality set to Subtle", "Personality set to My own", "How it talks reworded"]
        );
        let kept = serde_json::to_string(&versions.kept).expect("JSON");
        assert!(crate::assistants::persona::PERSONAS.iter().all(|persona| !kept.contains(persona.character)));
    }

    #[test]
    fn a_version_says_how_long_it_wrote_and_never_the_built_in_words() {
        let mut versions = Versions::default();
        for (level, own, now) in [
            (length::Level::Normal, "", 0),
            (length::Level::Short, "", 1000),
            (length::Level::Own, "Bullet points.", 2000),
            (length::Level::Own, "Numbered points.", 3000),
        ] {
            let length = Length { level, own: own.into() };
            assert!(versions.note(&Stood { length, ..Stood::default() }, By::Hand, i64::MAX, now));
        }
        assert_eq!(
            lines(&versions),
            ["The first one", "Length set to Short", "Length set to My own", "How long it writes reworded"]
        );
        let kept = serde_json::to_string(&versions.kept).expect("JSON");
        assert!(!kept.contains("one or two sentences"), "{kept}");
        assert!(!serde_json::to_string(&versions.kept[0]).expect("JSON").contains("length"), "Normal writes nothing");
    }

    #[test]
    fn a_version_shows_what_going_back_would_change() {
        let runs = |then, now| compared(then, now);
        assert_eq!(runs("At nine my mail.", "At nine my mail."), [(Side::Both, "At nine my mail.".into())]);
        assert_eq!(
            runs("At nine my mail. Quiet at night.", "At ten my mail."),
            [
                (Side::Both, "At ".into()),
                (Side::Now, "ten ".into()),
                (Side::Then, "nine ".into()),
                (Side::Both, "my mail. ".into()),
                (Side::Then, "Quiet at night.".into()),
            ]
        );
        assert_eq!(runs("", "New."), [(Side::Now, "New.".into())]);
        assert_eq!(runs("Mine.", "Yours."), [(Side::Now, "Yours. ".into()), (Side::Then, "Mine.".into())]);
        let mut versions = Versions::default();
        versions.note(&stood("", &[job("j1", "my mail", "09:00"), job("j2", "my list", "10:00")]), By::Hand, 0, 1);
        let now = [job("j1", "my mail", "11:00"), job("j2", "my list", "10:00"), job("j3", "reviews", "12:00")];
        assert_eq!(
            versions.kept[0].jobs_beside(&now),
            [
                (Side::Now, "Weekdays at 11:00: my mail".into()),
                (Side::Then, "Weekdays at 09:00: my mail".into()),
                (Side::Both, "Weekdays at 10:00: my list".into()),
                (Side::Now, "Weekdays at 12:00: reviews".into()),
            ]
        );
    }

    #[test]
    fn edits_by_hand_close_together_are_one_unless_something_ran_between() {
        let mut versions = Versions::default();
        let list = |at: &str| [job("j1", "my list", at)];
        versions.note(&stood("", &list("08:00")), By::Hand, 0, 1000);
        versions.note(&stood("", &list("08:30")), By::Hand, 900, 1060);
        versions.note(&stood("", &list("09:00")), By::Hand, 900, 1120);
        assert_eq!((versions.kept.len(), versions.kept[0].at), (1, 1120));
        versions.note(&stood("", &list("09:30")), By::Hand, 1130, 1140);
        assert_eq!(versions.kept.len(), 2, "it ran between");
        versions.note(&stood("", &list("10:00")), By::Hand, 1130, 1140 + ONE_EDIT + 1);
        assert_eq!(versions.kept.len(), 3, "too long after");
        let chat = |message| By::Chat { quote: "make it eleven".into(), message };
        versions.note(&stood("", &list("11:00")), chat(5), 1130, 1141 + ONE_EDIT);
        versions.note(&stood("", &list("12:00")), chat(5), 1130, 1142 + ONE_EDIT);
        versions.note(&stood("", &list("13:00")), chat(7), 1130, 1143 + ONE_EDIT);
        assert_eq!(versions.kept.len(), 5, "one for each message");
        // Taken back before anything ran, an edit leaves nothing.
        versions.note(&stood("", &list("14:00")), By::Hand, 1130, 2000);
        versions.note(&stood("", &list("13:00")), By::Hand, 1130, 2010);
        assert_eq!(versions.kept.len(), 5);
    }

    #[test]
    fn a_hundred_are_kept_and_a_file_that_cant_be_read_stops_nothing() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("versions.json");
        let mut versions = Versions::default();
        for number in 0..105 {
            versions.note(&stood(&format!("text {number}"), &[]), By::Hand, i64::MAX, number);
        }
        assert_eq!((versions.kept.len(), versions.kept[0].number), (MOST, 6), "the oldest go first");
        versions.save(&path).expect("saved");
        assert_eq!(Versions::load(&path), versions);

        // One a newer Akyba wrote that this one can't read is left out, not the rest.
        let mut newer: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("JSON");
        newer[0]["by"] = serde_json::json!({"kind": "sync"});
        write_json(&path, &newer).expect("written");
        assert_eq!(Versions::load(&path).kept.len(), MOST - 1);

        std::fs::write(&path, "{ torn").expect("written");
        let mut versions = Versions::load(&path);
        assert_eq!(versions.kept, []);
        versions.note(&stood("text", &[]), By::Hand, 0, 1);
        versions.save(&path).expect("saved");
        assert_eq!(Versions::load(&path).kept.len(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("versions.unreadable.json")).ok().as_deref(),
            Some("{ torn")
        );
    }
}
