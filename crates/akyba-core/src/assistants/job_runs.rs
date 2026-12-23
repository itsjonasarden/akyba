//! What came of each job's last runs (`job-runs.json`): it told the person something, had nothing to say, or
//! didn't work. A job may have nothing to say ("only tell me if something is late"): then the conversation
//! stays quiet, and this is where it shows that the assistant looked. The assistant answers "did you check
//! this morning?" from here too.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{Local, TimeZone as _};
use serde::{Deserialize, Serialize};

use super::commands::Line;
use super::engine::RunResult;
use super::home::{read_json, write_json};
use super::reminders::{said, short};

/// How many of each job's are kept, and how many are shown.
const KEPT: usize = 20;
pub const SHOWN: usize = 5;

/// The word an answer starts with that says there's nothing to tell.
pub const NOTHING: &str = "NOTHING";

/// The word one starts with that says it couldn't look.
pub const FAILED: &str = "FAILED";

/// Makes a job's answer tell no more than its turn saw: one that says it couldn't look failed, and so did
/// one that says there's nothing when none of its calls came back.
pub fn honest(result: &mut RunResult) {
    if result.error.is_some() {
        return;
    }
    let unseen = result.unseen.clone().filter(|_| nothing(&result.text).is_some());
    if let Some(why) = only_says(&result.text, FAILED).or(unseen) {
        let why = if why.is_empty() { "it couldn't look.".to_owned() } else { why };
        (result.error, result.text) = (Some(why), String::new());
    }
}

/// What came of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "came", rename_all = "snake_case")]
pub enum Came {
    /// The person was told this, by its first words.
    Told { words: String },
    /// There was nothing to say, and why.
    Nothing { why: String },
    /// It didn't work, or its time passed, and why.
    Failed { why: String },
}

/// One run of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    /// Unix seconds.
    pub at: i64,
    #[serde(flatten)]
    pub came: Came,
    /// The commands it ran on this Mac, with what came of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<Line>,
}

/// Every job's last runs, by its id, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runs(pub BTreeMap<String, Vec<Ran>>);

impl Came {
    /// What a turn's answer came to.
    #[must_use]
    pub fn of(result: &RunResult) -> Self {
        match (&result.error, nothing(&result.text)) {
            (Some(error), _) => Self::Failed { why: short(error) },
            (None, Some(why)) => Self::Nothing { why: short(&why) },
            (None, None) if result.text.trim().is_empty() => Self::Nothing { why: String::new() },
            (None, None) => Self::told(&result.text),
        }
    }

    #[must_use]
    pub fn told(text: &str) -> Self {
        let line = text.lines().map(|line| line.trim_start_matches(['#', '-', '*', '>', ' ']).replace("**", ""));
        Self::Told { words: short(&line.into_iter().find(|line| !line.trim().is_empty()).unwrap_or_default()) }
    }

    /// In words: "Told you: 3 issues wait on you", "Nothing to say: nothing is late".
    #[must_use]
    pub fn words(&self) -> String {
        let with =
            |start: &str, rest: &str| if rest.is_empty() { start.to_owned() } else { format!("{start}: {rest}") };
        match self {
            Self::Told { words } => with("Told you", words),
            Self::Nothing { why } => with("Nothing to say", why),
            Self::Failed { why } => with("Didn't work", why),
        }
    }
}

impl Ran {
    /// When, as people say it: "Today at 09:00".
    #[must_use]
    pub fn when(&self, now: i64) -> String {
        let local = |time| Local.timestamp_opt(time, 0).single();
        let (Some(at), Some(now)) = (local(self.at), local(now)) else { return String::new() };
        let when = said(&at, &now);
        let mut letters = when.chars();
        letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
    }
}

/// Why an answer says there's nothing to tell; `None` when it tells something. Only an answer that is
/// nothing else counts: one that tells something is never kept back.
#[must_use]
pub fn nothing(text: &str) -> Option<String> {
    only_says(text, NOTHING)
}

/// What an answer says after `word`, when it's only that, on a line.
fn only_says(text: &str, word: &str) -> Option<String> {
    let text = text.trim().trim_matches(['*', '"', '`']);
    let rest = text.strip_prefix(word)?;
    let rest = match rest.chars().next() {
        None => "",
        Some(':' | '.' | '-' | '–' | '—') => rest.trim_start_matches([':', '.', '-', '–', '—', ' ']),
        Some(_) => return None,
    };
    (!rest.trim().contains('\n')).then(|| rest.trim().trim_matches(['*', '"', '`']).to_owned())
}

impl Runs {
    /// Those in the file; none when it can't be read.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        Self(read_json(path).unwrap_or_default())
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_json(path, &self.0)
    }

    /// Notes a run of `job`, and the commands it ran. One that fails the same way again, running none, is one
    /// failure, at its last time.
    pub fn note(&mut self, job: &str, came: Came, commands: Vec<Line>, at: i64) {
        let runs = self.0.entry(job.to_owned()).or_default();
        if matches!(came, Came::Failed { .. })
            && commands.is_empty()
            && runs.last().is_some_and(|last| last.came == came && last.commands.is_empty())
        {
            runs.pop();
        }
        runs.push(Ran { at, came, commands });
        let past = runs.len().saturating_sub(KEPT);
        runs.drain(..past);
    }

    /// A job's last ones, the newest first.
    #[must_use]
    pub fn last(&self, job: &str) -> Vec<Ran> {
        self.0.get(job).into_iter().flatten().rev().take(SHOWN).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_that_says_nothing_else_is_kept_back() {
        assert_eq!(nothing("NOTHING: nothing is late").as_deref(), Some("nothing is late"));
        assert_eq!(nothing(" **NOTHING** ").as_deref(), Some(""));
        assert_eq!(nothing("NOTHING.").as_deref(), Some(""));
        for told in [
            "Nothing is late, but ABC-123 is close.",
            "NOTHINGNESS",
            "NOTHING: x\n\nABC-123 is late.",
            "ABC-123 is late.\nNOTHING",
        ] {
            assert_eq!(nothing(told), None, "{told}");
        }
    }

    #[test]
    fn the_last_few_are_kept_and_a_failure_that_goes_on_is_one() {
        let mut runs = Runs::default();
        runs.note("j1", Came::told("## **3 issues** wait\n- ABC-123"), Vec::new(), 1);
        assert_eq!(runs.last("j1")[0].came.words(), "Told you: 3 issues wait");
        runs.note("j1", Came::Failed { why: "Mail isn't answering".into() }, Vec::new(), 2);
        runs.note("j1", Came::Failed { why: "Mail isn't answering".into() }, Vec::new(), 3);
        assert_eq!(runs.last("j1").iter().map(|ran| ran.at).collect::<Vec<_>>(), [3, 1]);
        for at in 4..40 {
            runs.note("j1", Came::Nothing { why: String::new() }, Vec::new(), at);
        }
        assert_eq!((runs.0["j1"].len(), runs.last("j1").len(), runs.last("j1")[0].at), (KEPT, SHOWN, 39));
        assert_eq!(runs.last("j2"), []);
    }
}
