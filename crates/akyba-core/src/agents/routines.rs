//! Scheduled agents: routines Akyba starts on its own, an agent with a prompt in a folder, once a
//! day or every few hours. Akyba can only start what's due while it's open, so the book keeps every
//! run, and the ones whose time passed while it was closed (or the Mac slept) show as missed, to run
//! by hand. Kept in `routines.json` beside Akyba's settings. People call them automations; the
//! code keeps its first name, and so does the file, so nothing has to move.
//!
//! One can run in a fresh worktree each time: made for the run, named after it and its time, and
//! removed once its pane closes, unless the run left work there (commits or anything uncommitted).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike as _, Days, Duration, NaiveTime, TimeZone, Timelike as _, Weekday};
use serde::{Deserialize, Serialize};

/// A run this much later than its time is missed, not started: a routine for nine in the morning
/// shouldn't start itself in the evening when Akyba opens.
pub const GRACE: i64 = 15 * 60;

/// How many runs the book keeps.
const KEPT_RUNS: usize = 300;

/// A day of the week a routine runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Day {
    /// The week, Monday first.
    pub const ALL: [Self; 7] = [Self::Mon, Self::Tue, Self::Wed, Self::Thu, Self::Fri, Self::Sat, Self::Sun];

    /// Its two letters, as a toggle shows it: "Mo".
    #[must_use]
    pub fn short(self) -> &'static str {
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"][self as usize]
    }

    /// Its three letters, in a list of days: "Mon".
    #[must_use]
    pub fn abbreviated(self) -> &'static str {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][self as usize]
    }

    /// Its whole name: "Monday".
    #[must_use]
    pub fn name(self) -> &'static str {
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][self as usize]
    }

    fn of(weekday: Weekday) -> Self {
        Self::ALL[weekday.num_days_from_monday() as usize]
    }
}

/// When a routine runs: on its days, at a time, or every few hours from that time until midnight
/// or until the end of its window (`until`). Kept as `{"days": ["mon", …], "at": "09:00", "every": 2}`
/// (`every` left out for once a day); with a window as `{"days", "every", "between": ["08:00",
/// "17:00"]}`, without `at`, so an Akyba from before windows can't read it as one that runs until
/// midnight (a linked Mac lists it as one it can't read, in this Mac's words). The first shape
/// (`{"kind": "daily", "at", "weekdays"}`, `{"kind": "every", "hours"}`) still reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredSchedule", into = "WrittenSchedule")]
pub struct Schedule {
    /// The days it runs on, Monday first. A window that crosses midnight belongs to the day it
    /// starts on: Monday's 22:00 to 04:00 runs on into Tuesday morning.
    pub days: Vec<Day>,
    /// Its time (`09:00`), or its first time of the day when it runs every few hours.
    pub at: String,
    /// Every this many hours from `at`; `None` runs once a day, at `at`.
    pub every: Option<u32>,
    /// The end of the window it runs every few hours in: its last time is at or before this one.
    /// At or before `at`, the window crosses midnight and ends the next morning. `None` runs until
    /// midnight; once a day it means nothing.
    pub until: Option<String>,
}

/// A schedule as `routines.json` may hold it: as now, with a window, or in its first shape.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredSchedule {
    Now {
        days: Vec<Day>,
        at: String,
        #[serde(default)]
        every: Option<u32>,
    },
    Window {
        days: Vec<Day>,
        between: [String; 2],
        #[serde(default)]
        every: Option<u32>,
    },
    First(FirstSchedule),
}

/// A schedule as it's written: `at`, or `between` in its place when it has a window.
#[derive(Serialize)]
struct WrittenSchedule {
    days: Vec<Day>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    every: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    between: Option<[String; 2]>,
}

impl From<Schedule> for WrittenSchedule {
    fn from(schedule: Schedule) -> Self {
        let Schedule { days, at, every, until } = schedule;
        match until.filter(|_| every.is_some()) {
            Some(until) => Self { days, at: None, every, between: Some([at, until]) },
            None => Self { days, at: Some(at), every, between: None },
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum FirstSchedule {
    Daily {
        at: String,
        #[serde(default)]
        weekdays: bool,
    },
    Every {
        hours: u32,
    },
}

impl From<StoredSchedule> for Schedule {
    fn from(stored: StoredSchedule) -> Self {
        match stored {
            StoredSchedule::Now { days, at, every } => Self { days, at, every, until: None },
            StoredSchedule::Window { days, between: [at, until], every } => {
                Self { days, at, until: every.map(|_| until), every }
            }
            StoredSchedule::First(FirstSchedule::Daily { at, weekdays }) => Self {
                days: if weekdays { Day::ALL[..5].to_vec() } else { Day::ALL.to_vec() },
                at,
                every: None,
                until: None,
            },
            // Counted from midnight, as it was.
            StoredSchedule::First(FirstSchedule::Every { hours }) => {
                Self { days: Day::ALL.to_vec(), at: "00:00".to_owned(), every: Some(hours), until: None }
            }
        }
    }
}

/// Minutes in a day.
const DAY_MINUTES: u32 = 24 * 60;

impl Schedule {
    /// Once a day at `at`, every day.
    #[must_use]
    pub fn daily(at: &str) -> Self {
        Self { days: Day::ALL.to_vec(), at: at.to_owned(), every: None, until: None }
    }

    /// Its days in words: "Every day", "Weekdays", "Weekends", or "Mon, Wed, Fri".
    #[must_use]
    pub fn days_in_words(&self) -> String {
        let has = |day: &Day| self.days.contains(day);
        if Day::ALL.iter().all(has) {
            "Every day".to_owned()
        } else if Day::ALL[..5].iter().all(has) && !Day::ALL[5..].iter().any(has) {
            "Weekdays".to_owned()
        } else if Day::ALL[5..].iter().all(has) && !Day::ALL[..5].iter().any(has) {
            "Weekends".to_owned()
        } else {
            Day::ALL.iter().filter(|day| has(day)).map(|day| day.abbreviated()).collect::<Vec<_>>().join(", ")
        }
    }

    /// The schedule in words: "Every day at 09:00", "Weekdays at 09:00", "Mon, Thu at 18:00",
    /// "Every 2 hours", "Weekdays, every hour from 08:00", "Every hour from 08:00 to 17:00".
    #[must_use]
    pub fn describe(&self) -> String {
        let days = self.days_in_words();
        match self.every {
            None => format!("{days} at {}", self.at),
            Some(hours) => {
                let every = if hours == 1 { "every hour".to_owned() } else { format!("every {hours} hours") };
                let span = match &self.until {
                    Some(until) => format!(" from {} to {until}", self.at),
                    None => parse_time(&self.at)
                        .filter(|time| *time != NaiveTime::MIN)
                        .map(|_| format!(" from {}", self.at))
                        .unwrap_or_default(),
                };
                if days == "Every day" {
                    let mut words = every;
                    words[..1].make_ascii_uppercase();
                    format!("{words}{span}")
                } else {
                    format!("{days}, {every}{span}")
                }
            }
        }
    }

    /// What keeps it from ever running, in words for its form; `None` when it can run.
    #[must_use]
    pub fn problem(&self) -> Option<&'static str> {
        if self.days.is_empty() {
            return Some("Pick a day for it to run on.");
        }
        let Some(first) = parse_time(&self.at) else {
            return Some("The time reads as hours and minutes, like 09:00.");
        };
        let hours = self.every?;
        if !(1..=24).contains(&hours) {
            return Some("It runs every 1 to 24 hours.");
        }
        match self.until.as_deref().map(parse_time) {
            Some(None) => Some("The window's end reads as hours and minutes, like 17:00."),
            Some(Some(end)) if end == first => Some("The window ends where it starts: pick another end."),
            _ => None,
        }
    }

    /// Whether it can ever run: a day, a time that reads, every 1 to 24 hours, and a window, when
    /// it has one, that ends at a time that reads and isn't its start.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.problem().is_none()
    }

    /// Its times on one of its days, in minutes from that day's midnight: `at`, or every few hours
    /// from `at` until midnight or through the end of its window. A window that ends at or before
    /// it starts crosses midnight, so its last times are past `DAY_MINUTES`: the next morning's.
    fn clock(&self) -> Vec<u32> {
        if !self.is_valid() {
            return Vec::new();
        }
        let Some(first) = parse_time(&self.at).map(minutes) else { return Vec::new() };
        let Some(hours) = self.every else { return vec![first] };
        let last = match self.until.as_deref().and_then(parse_time).map(minutes) {
            // Until midnight, not at it: midnight is the next day's.
            None => DAY_MINUTES - 1,
            Some(end) if end > first => end,
            Some(end) => end + DAY_MINUTES,
        };
        (first..=last).step_by(usize::try_from(hours * 60).unwrap_or(usize::MAX)).collect()
    }

    /// Its times after `after`, up to and including `until`, in order. They're wall-clock times:
    /// one the clocks skip (the spring change) is left out that day, and one they repeat (the
    /// autumn change) runs once, the first time it comes.
    #[must_use]
    pub fn times<Tz: TimeZone>(&self, after: &DateTime<Tz>, until: &DateTime<Tz>) -> Vec<DateTime<Tz>> {
        let zone = after.timezone();
        let clock = self.clock();
        let mut times = Vec::new();
        // The day before too: a window that crosses midnight runs on into this one.
        let mut day = after.date_naive().pred_opt().unwrap_or_else(|| after.date_naive());
        while day <= until.date_naive() {
            if self.days.contains(&Day::of(day.weekday())) {
                for minute in &clock {
                    let date = day.checked_add_days(Days::new(u64::from(minute / DAY_MINUTES)));
                    let time = NaiveTime::from_num_seconds_from_midnight_opt((minute % DAY_MINUTES) * 60, 0);
                    let (Some(date), Some(time)) = (date, time) else { continue };
                    if let Some(at) = zone.from_local_datetime(&date.and_time(time)).earliest()
                        && at > *after
                        && at <= *until
                    {
                        times.push(at);
                    }
                }
            }
            let Some(next) = day.succ_opt() else { break };
            day = next;
        }
        times.sort();
        times
    }

    /// Its next time after `now`, within the week ahead.
    #[must_use]
    pub fn next<Tz: TimeZone>(&self, now: &DateTime<Tz>) -> Option<DateTime<Tz>> {
        self.times(now, &(now.clone() + Duration::days(8))).into_iter().next()
    }
}

/// A moment as this Mac's clock shows it, for lists: `Mon 20 Oct 09:00`.
#[must_use]
pub fn local_label(seconds: i64) -> String {
    DateTime::from_timestamp(seconds, 0)
        .map(|at| at.with_timezone(&chrono::Local).format("%a %-d %b %H:%M").to_string())
        .unwrap_or_default()
}

/// A routine's next time after `now` (seconds since 1970), on this Mac's clock.
#[must_use]
pub fn next_time(routine: &Routine, now: i64) -> Option<i64> {
    let now = DateTime::from_timestamp(now, 0)?.with_timezone(&chrono::Local);
    routine.schedule.next(&now).map(|at| at.timestamp())
}

/// Looks at what came due, by this Mac's clock (see `Book::check`).
pub fn check_now(book: &mut Book) -> Vec<(String, i64)> {
    book.check(&chrono::Local::now())
}

/// `9:00` or `09:00`, a time of day.
fn parse_time(at: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(at.trim(), "%H:%M").ok()
}

/// A time of day in minutes from midnight.
fn minutes(time: NaiveTime) -> u32 {
    time.num_seconds_from_midnight() / 60
}

/// An agent Akyba starts on a schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routine {
    pub id: String,
    pub name: String,
    /// Where it runs.
    pub folder: PathBuf,
    /// What the agent is asked, as its first prompt.
    pub prompt: String,
    pub schedule: Schedule,
    /// Paused routines keep their place but don't run.
    #[serde(default = "on")]
    pub on: bool,
    /// The agent it starts; routines made before Codex start Claude Code.
    #[serde(default = "claude")]
    pub agent: crate::agents::Agent,
    /// Each run gets a worktree of its own, made for it and removed after it when it left nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh_worktree: bool,
    /// The agent's account it runs on, by its id; none, the agent's default at the time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The model the agent starts on, as its `--model` takes it (`agents::models`); none, the
    /// agent's default. Routines made before Model have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The work a run in a fresh worktree is named after: the routine's name and its local time, which
/// `git::branch_for` turns into its branch and folder (`morning-check-20261214-0900`).
#[must_use]
pub fn fresh_work(name: &str, due: i64) -> String {
    let time = chrono::Local
        .timestamp_opt(due, 0)
        .single()
        .map_or_else(|| due.to_string(), |time| time.format("%Y%m%d-%H%M").to_string());
    format!("{name} {time}")
}

/// What became of a run's fresh worktree once its pane closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tidied {
    Removed,
    /// Kept, and why: the run left commits or uncommitted work in it.
    Kept(String),
}

/// Removes a run's fresh worktree at `dir`, made at commit `base`, when the run left nothing there:
/// nothing uncommitted and no commits since `base`. Its branch goes too, having nothing of its own.
pub fn tidy_fresh_worktree(dir: &Path, base: &str) -> Result<Tidied, String> {
    let git = |args: &[&str]| -> Option<String> {
        let output = crate::git::command(dir).args(args).output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let status = git(&["status", "--porcelain"]).ok_or("git couldn't read the worktree")?;
    if !status.is_empty() {
        return Ok(Tidied::Kept("it has uncommitted work".to_owned()));
    }
    let commits = git(&["rev-list", "--count", &format!("{base}..HEAD")]).ok_or("git couldn't count its commits")?;
    if commits != "0" {
        let what = if commits == "1" { "a new commit".to_owned() } else { format!("{commits} new commits") };
        return Ok(Tidied::Kept(format!("it has {what}")));
    }
    let branch = crate::git::branch(dir);
    let main = crate::git::main_worktree(dir).ok_or("the main checkout isn't there")?;
    let worktree = crate::git::worktrees::Worktree { path: dir.to_owned(), branch: None, main: false, missing: false };
    crate::git::worktrees::remove(&main, &worktree, None)?;
    if let Some(branch) = branch {
        // It has no commits of its own, so nothing is lost; `-d` would refuse one not merged into
        // the main checkout's branch.
        let _ = crate::git::command(&main).args(["branch", "-D", &branch]).output();
    }
    Ok(Tidied::Removed)
}

fn claude() -> crate::agents::Agent {
    crate::agents::Agent::Claude
}

fn on() -> bool {
    true
}

/// One time a routine was due: started, or missed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The fresh worktree it ran in, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<PathBuf>,
    pub routine: String,
    /// When it was due, in seconds since 1970.
    pub due: i64,
    /// When it started; `None` when it was missed.
    pub ran: Option<i64>,
    /// The Claude session it started, once known, to resume.
    #[serde(default)]
    pub session: Option<String>,
    /// How it's going, as its pane's agent last said; none for a run from before Akyba kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// When `outcome` last changed, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<i64>,
}

/// How a run that started is going, from its pane's agent: the same for every agent, since it's
/// read from the pane's state (Claude Code's and Antigravity's hooks, Codex's turns and title).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Its agent is at work, or about to start.
    Running,
    /// Its agent finished its turn.
    Finished,
    /// Its agent waits for you: a question or a permission.
    NeedsYou,
    /// Its agent stopped on an error.
    Failed,
    /// Its pane closed, or Akyba quit, while its agent was at work or waiting.
    Closed,
}

impl Outcome {
    /// What a pane's state says of its run; nothing for a state that changes nothing (idle: a
    /// finished turn that's been looked at, or a shell).
    #[must_use]
    pub fn of(state: crate::agents::state::AgentState) -> Option<Self> {
        use crate::agents::state::AgentState;
        match state {
            AgentState::Working => Some(Self::Running),
            AgentState::YourTurn => Some(Self::Finished),
            AgentState::NeedsYou => Some(Self::NeedsYou),
            AgentState::Error => Some(Self::Failed),
            AgentState::Idle | AgentState::Shell => None,
        }
    }
}

/// What became of a run, as the list, its runs and the title bar's button show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    /// Its time passed while Akyba was closed.
    Missed,
    /// It started; nothing was heard of it since (a run from before Akyba kept how it went).
    Ran,
    Running,
    Finished,
    NeedsYou,
    Failed,
    Closed,
}

impl RunState {
    /// The agent state whose square shows it, so a run looks as a pane would: at work blue, finished
    /// green, waiting for you (or missed, to run by hand) orange, failed red, the rest idle.
    #[must_use]
    pub fn mark(self) -> crate::agents::state::AgentState {
        use crate::agents::state::AgentState;
        match self {
            Self::Running => AgentState::Working,
            Self::Finished => AgentState::YourTurn,
            Self::NeedsYou | Self::Missed => AgentState::NeedsYou,
            Self::Failed => AgentState::Error,
            Self::Ran | Self::Closed => AgentState::Idle,
        }
    }

    /// Its words in a run's line: "Finished", "Missed: Akyba wasn't open".
    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Self::Missed => "Missed: Akyba wasn't open",
            Self::Ran => "Ran",
            Self::Running => "Running",
            Self::Finished => "Finished",
            Self::NeedsYou => "Needs you",
            Self::Failed => "Failed",
            Self::Closed => "Closed before it finished",
        }
    }

    /// How much it matters on the title bar's button, most first; `None` for what isn't news.
    fn weight(self) -> Option<u8> {
        match self {
            Self::Failed => Some(4),
            Self::NeedsYou | Self::Missed => Some(3),
            Self::Running => Some(2),
            Self::Finished => Some(1),
            Self::Ran | Self::Closed => None,
        }
    }
}

impl Run {
    /// A run whose time passed with nothing started.
    #[must_use]
    pub fn missed(routine: &str, due: i64) -> Self {
        Self {
            routine: routine.to_owned(),
            due,
            ran: None,
            session: None,
            worktree: None,
            outcome: None,
            changed: None,
        }
    }

    /// What became of it.
    #[must_use]
    pub fn state(&self) -> RunState {
        match (self.ran, self.outcome) {
            (None, _) => RunState::Missed,
            (Some(_), None) => RunState::Ran,
            (Some(_), Some(Outcome::Running)) => RunState::Running,
            (Some(_), Some(Outcome::Finished)) => RunState::Finished,
            (Some(_), Some(Outcome::NeedsYou)) => RunState::NeedsYou,
            (Some(_), Some(Outcome::Failed)) => RunState::Failed,
            (Some(_), Some(Outcome::Closed)) => RunState::Closed,
        }
    }

    /// When it last did something: its outcome's change, else its start, else its time.
    #[must_use]
    pub fn when(&self) -> i64 {
        self.changed.or(self.ran).unwrap_or(self.due)
    }
}

/// The run that matters most of those that did something since Automations was last opened, for
/// the title bar's button: its automation's name, what became of it and when, and how many other
/// runs did something too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub name: String,
    pub state: RunState,
    pub when: i64,
    pub others: usize,
}

impl News {
    /// The button's tooltip: "Dependency update finished at 09:00", with ", and 2 more" when other
    /// runs did something too. `time` writes a moment as the Mac's clock shows it.
    #[must_use]
    pub fn words(&self, time: impl Fn(i64) -> String) -> String {
        let (name, at) = (&self.name, time(self.when));
        let what = match self.state {
            RunState::Running => format!("{name} is running, since {at}"),
            RunState::Finished => format!("{name} finished at {at}"),
            RunState::NeedsYou => format!("{name} needs you, since {at}"),
            RunState::Failed => format!("{name} failed at {at}"),
            RunState::Missed => format!("{name} missed its run at {at}: Akyba wasn't open"),
            RunState::Ran | RunState::Closed => format!("{name} ran at {at}"),
        };
        match self.others {
            0 => what,
            others => format!("{what}, and {others} more"),
        }
    }
}

/// A moment for a short line, as the clock in `now`'s zone shows it: "09:00" today, "Mon 09:00"
/// within the week before, "Mon 12 Oct" before that.
#[must_use]
pub fn short_label<Tz: TimeZone>(at: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let days = now.date_naive().signed_duration_since(at.date_naive()).num_days();
    let format = match days {
        0 => "%H:%M",
        1..=6 => "%a %H:%M",
        _ => "%a %-d %b",
    };
    at.format(format).to_string()
}

/// `short_label` on this Mac's clock, for seconds since 1970.
#[must_use]
pub fn short_local_label(seconds: i64, now: i64) -> String {
    let local = |seconds| DateTime::from_timestamp(seconds, 0).map(|at| at.with_timezone(&chrono::Local));
    match (local(seconds), local(now)) {
        (Some(at), Some(now)) => short_label(&at, &now),
        _ => String::new(),
    }
}

/// The routines and their runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub routines: Vec<Routine>,
    /// Oldest first.
    #[serde(default)]
    pub runs: Vec<Run>,
    /// When what was due was last looked at; runs due after it haven't been seen yet.
    #[serde(default)]
    pub checked: i64,
    /// When Automations was last opened: what runs did before it has been seen, and the title
    /// bar's button shows only what came after.
    #[serde(default)]
    pub seen: i64,
}

impl Book {
    /// The book with only each routine's newest `most` runs, to send.
    #[must_use]
    pub fn with_newest_runs(&self, most: usize) -> Self {
        let mut kept: Vec<Run> = Vec::new();
        for run in self.runs.iter().rev() {
            if kept.iter().filter(|known| known.routine == run.routine).count() < most {
                kept.push(run.clone());
            }
        }
        kept.reverse();
        Self { runs: kept, ..self.clone() }
    }

    /// The book in `file`, or an empty one.
    #[must_use]
    pub fn load(file: &Path) -> Self {
        std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(file, text)
    }

    /// Looks at what came due since the last look, up to `now`: each routine's latest time is
    /// returned to start, unless it's more than `GRACE` late; every other is written down as missed.
    /// The first look only starts the clock.
    pub fn check<Tz: TimeZone>(&mut self, now: &DateTime<Tz>) -> Vec<(String, i64)> {
        let now_seconds = now.timestamp();
        let first = self.checked == 0;
        let since = now.timezone().timestamp_opt(self.checked, 0).single();
        self.checked = now_seconds;
        let Some(since) = since.filter(|_| !first) else { return Vec::new() };
        let mut start = Vec::new();
        for routine in self.routines.iter().filter(|routine| routine.on) {
            let times = routine.schedule.times(&since, now);
            for (index, time) in times.iter().enumerate() {
                let due = time.timestamp();
                if index + 1 == times.len() && now_seconds - due <= GRACE {
                    start.push((routine.id.clone(), due));
                } else {
                    self.runs.push(Run::missed(&routine.id, due));
                }
            }
        }
        self.trim();
        start
    }

    /// Writes down that a routine started, for its time `due`, at `now`: running, until its
    /// pane's agent says otherwise.
    pub fn started(&mut self, routine: &str, due: i64, now: i64) {
        self.runs.push(Run {
            ran: Some(now),
            outcome: Some(Outcome::Running),
            changed: Some(now),
            ..Run::missed(routine, due)
        });
        self.trim();
    }

    /// Notes how the run of `routine` due at `due` is going, at `now`. Answers whether that
    /// changed anything.
    pub fn note_outcome(&mut self, routine: &str, due: i64, outcome: Outcome, now: i64) -> bool {
        let Some(run) = self.runs.iter_mut().rev().find(|run| run.routine == routine && run.due == due) else {
            return false;
        };
        if run.ran.is_none() || run.outcome == Some(outcome) {
            return false;
        }
        run.outcome = Some(outcome);
        run.changed = Some(now);
        true
    }

    /// Notes that the run of `routine` due at `due` lost its pane at `now`: closed, unless its
    /// agent had finished or failed.
    pub fn closed(&mut self, routine: &str, due: i64, now: i64) {
        let open = self
            .runs
            .iter()
            .rev()
            .find(|run| run.routine == routine && run.due == due)
            .is_some_and(|run| matches!(run.outcome, Some(Outcome::Running | Outcome::NeedsYou)));
        if open {
            self.note_outcome(routine, due, Outcome::Closed, now);
        }
    }

    /// Whether a run was left at work when Akyba last quit.
    #[must_use]
    pub fn has_open_runs(&self) -> bool {
        self.runs.iter().any(|run| run.outcome == Some(Outcome::Running))
    }

    /// Closes the runs left at work when Akyba last quit, at `now`: their panes are gone, and
    /// nothing will say how they end. A run left waiting for you still waits: its question was
    /// never answered, so it stays orange rather than reading as done.
    pub fn close_open_runs(&mut self, now: i64) {
        for run in &mut self.runs {
            if run.outcome == Some(Outcome::Running) {
                run.outcome = Some(Outcome::Closed);
                run.changed = Some(now);
            }
        }
    }

    /// What the title bar's button shows: the run that did something since `seen` that matters
    /// most (failed, then waiting for you or missed, then at work, then finished; the newest of
    /// those), with how many others did something. Runs of automations since deleted don't count.
    #[must_use]
    pub fn news(&self) -> Option<News> {
        let fresh: Vec<(&Run, &Routine, u8)> = self
            .runs
            .iter()
            .filter(|run| run.when() > self.seen)
            .filter_map(|run| Some((run, self.routine(&run.routine)?, run.state().weight()?)))
            .collect();
        let (run, routine, _) = fresh.iter().max_by_key(|(run, _, weight)| (*weight, run.when()))?;
        Some(News { name: routine.name.clone(), state: run.state(), when: run.when(), others: fresh.len() - 1 })
    }

    /// Ties the run of `routine` due at `due` to the Claude session it started.
    pub fn tie_session(&mut self, routine: &str, due: i64, session: &str) {
        if let Some(run) = self.runs.iter_mut().rev().find(|run| run.routine == routine && run.due == due) {
            run.session = Some(session.to_owned());
        }
    }

    /// Notes the fresh worktree the run of `routine` due at `due` runs in.
    pub fn ran_in(&mut self, routine: &str, due: i64, worktree: &Path) {
        if let Some(run) = self.runs.iter_mut().rev().find(|run| run.routine == routine && run.due == due) {
            run.worktree = Some(worktree.to_owned());
        }
    }

    /// A routine's name, for a run of it.
    #[must_use]
    pub fn routine(&self, id: &str) -> Option<&Routine> {
        self.routines.iter().find(|routine| routine.id == id)
    }

    fn trim(&mut self) {
        let extra = self.runs.len().saturating_sub(KEPT_RUNS);
        self.runs.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    fn at(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).expect("a time")
    }

    fn routine(id: &str, schedule: Schedule) -> Routine {
        Routine {
            id: id.to_owned(),
            name: id.to_owned(),
            folder: PathBuf::from("/code/acme-web"),
            prompt: "Update the dependencies".to_owned(),
            schedule,
            on: true,
            agent: crate::agents::Agent::Claude,
            fresh_worktree: false,
            account: None,
            model: None,
        }
    }

    #[test]
    fn a_model_is_kept_and_one_saved_before_model_starts_on_the_default() {
        let old = r#"{"id": "r1", "name": "Check", "folder": "/code/acme-web", "prompt": "Check",
            "schedule": {"days": ["mon"], "at": "09:00"}, "agent": "codex"}"#;
        let read: Routine = serde_json::from_str(old).expect("a routine from before Model");
        assert_eq!(read.model, None);
        // The default writes nothing, so an older Akyba reads the book as it did.
        let written = serde_json::to_string(&read).expect("written");
        assert!(!written.contains("model"));
        let chosen = Routine { model: Some("gpt-6.2-sol".to_owned()), ..read };
        let again: Routine =
            serde_json::from_str(&serde_json::to_string(&chosen).expect("written")).expect("read back");
        assert_eq!(again.model.as_deref(), Some("gpt-6.2-sol"));
    }

    fn days(days: &[Day], at: &str, every: Option<u32>) -> Schedule {
        Schedule { days: days.to_vec(), at: at.to_owned(), every, until: None }
    }

    fn window(days: &[Day], every: u32, from: &str, until: &str) -> Schedule {
        Schedule { days: days.to_vec(), at: from.to_owned(), every: Some(every), until: Some(until.to_owned()) }
    }

    fn rfc(times: &[DateTime<FixedOffset>]) -> Vec<String> {
        times.iter().map(DateTime::to_rfc3339).collect()
    }

    /// A zone with summer time, as Central Europe's: an hour ahead of UTC, two from 01:00 UTC on
    /// 29 March 2026 (02:00 local goes to 03:00) to 01:00 UTC on 25 October 2026 (03:00 local goes
    /// back to 02:00). Both changes fall on a Sunday.
    #[derive(Debug, Clone, Copy)]
    struct Summer;

    impl Summer {
        fn offset_at(utc: &chrono::NaiveDateTime) -> FixedOffset {
            let change = |month, day| {
                chrono::NaiveDate::from_ymd_opt(2026, month, day).and_then(|date| date.and_hms_opt(1, 0, 0))
            };
            let summer = change(3, 29).is_some_and(|spring| *utc >= spring)
                && change(10, 25).is_some_and(|autumn| *utc < autumn);
            FixedOffset::east_opt(if summer { 2 * 3600 } else { 3600 }).expect("an offset")
        }
    }

    impl TimeZone for Summer {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Self
        }

        fn offset_from_local_date(&self, local: &chrono::NaiveDate) -> chrono::offset::MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&local.and_time(NaiveTime::MIN))
        }

        /// The offsets that read `local` back as itself: none in the hour the clocks skip, both
        /// in the hour they repeat, the earlier moment (summer's) first.
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::offset::MappedLocalTime<FixedOffset> {
            let fits: Vec<FixedOffset> = [2, 1]
                .into_iter()
                .filter_map(|hours| FixedOffset::east_opt(hours * 3600))
                .filter(|offset| {
                    Self::offset_at(&(*local - Duration::seconds(i64::from(offset.local_minus_utc())))) == *offset
                })
                .collect();
            match fits.as_slice() {
                [one] => chrono::offset::MappedLocalTime::Single(*one),
                [earlier, later] => chrono::offset::MappedLocalTime::Ambiguous(*earlier, *later),
                _ => chrono::offset::MappedLocalTime::None,
            }
        }

        fn offset_from_utc_date(&self, utc: &chrono::NaiveDate) -> FixedOffset {
            Self::offset_at(&utc.and_time(NaiveTime::MIN))
        }

        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
            Self::offset_at(utc)
        }
    }

    fn summer(text: &str) -> DateTime<Summer> {
        at(text).with_timezone(&Summer)
    }

    #[test]
    fn runs_every_few_hours_through_its_window() {
        // Weekdays, every hour from 08:00 to 17:00: ten runs on Monday 19 October, 17:00 the last.
        let hourly = window(&Day::ALL[..5], 1, "08:00", "17:00");
        let monday = hourly.times(&at("2026-10-19T00:00:00+00:00"), &at("2026-10-19T23:59:00+00:00"));
        assert_eq!(monday.len(), 10);
        assert_eq!(monday.first().map(DateTime::to_rfc3339).as_deref(), Some("2026-10-19T08:00:00+00:00"));
        assert_eq!(monday.last().map(DateTime::to_rfc3339).as_deref(), Some("2026-10-19T17:00:00+00:00"));
        // Every 2 hours: the window's end needn't be one of its times.
        let every_two = window(&Day::ALL[..5], 2, "08:00", "17:00");
        let times = every_two.times(&at("2026-10-19T00:00:00+00:00"), &at("2026-10-19T23:59:00+00:00"));
        assert_eq!(
            rfc(&times),
            [
                "2026-10-19T08:00:00+00:00",
                "2026-10-19T10:00:00+00:00",
                "2026-10-19T12:00:00+00:00",
                "2026-10-19T14:00:00+00:00",
                "2026-10-19T16:00:00+00:00",
            ]
        );
        // Past the window's end, the next is the next day's start; past Friday's, Monday's.
        assert_eq!(hourly.next(&at("2026-10-19T17:00:00+00:00")), Some(at("2026-10-20T08:00:00+00:00")));
        assert_eq!(hourly.next(&at("2026-10-19T16:59:00+00:00")), Some(at("2026-10-19T17:00:00+00:00")));
        assert_eq!(hourly.next(&at("2026-10-23T17:30:00+00:00")), Some(at("2026-10-26T08:00:00+00:00")));
        // Before midnight and just after it, still the next morning's start.
        assert_eq!(hourly.next(&at("2026-10-19T23:59:00+00:00")), Some(at("2026-10-20T08:00:00+00:00")));
        assert_eq!(hourly.next(&at("2026-10-20T00:00:00+00:00")), Some(at("2026-10-20T08:00:00+00:00")));
    }

    #[test]
    fn a_window_that_crosses_midnight_belongs_to_the_day_it_starts() {
        // Mondays, every 2 hours from 22:00 to 04:00: Monday night into Tuesday morning, and
        // nothing on Tuesday night, which isn't one of its days.
        let night = window(&[Day::Mon], 2, "22:00", "04:00");
        let times = night.times(&at("2026-10-19T00:00:00+00:00"), &at("2026-10-26T00:00:00+00:00"));
        assert_eq!(
            rfc(&times),
            [
                "2026-10-19T22:00:00+00:00",
                "2026-10-20T00:00:00+00:00",
                "2026-10-20T02:00:00+00:00",
                "2026-10-20T04:00:00+00:00",
            ]
        );
        // Looked at from Tuesday, after midnight: Monday's window still has runs to come.
        assert_eq!(night.next(&at("2026-10-20T01:00:00+00:00")), Some(at("2026-10-20T02:00:00+00:00")));
        assert_eq!(night.next(&at("2026-10-20T04:00:00+00:00")), Some(at("2026-10-26T22:00:00+00:00")));
        assert_eq!(night.describe(), "Mon, every 2 hours from 22:00 to 04:00");
    }

    #[test]
    fn a_window_runs_on_the_wall_clock_when_the_clocks_change() {
        // Every hour from 00:00 to 05:00. In spring 02:00 doesn't exist: five runs, 03:00 an hour
        // after 01:00.
        let early = window(&Day::ALL, 1, "00:00", "05:00");
        let spring = early.times(&summer("2026-03-28T23:30:00+01:00"), &summer("2026-03-29T12:00:00+02:00"));
        assert_eq!(
            spring.iter().map(DateTime::to_rfc3339).collect::<Vec<_>>(),
            [
                "2026-03-29T00:00:00+01:00",
                "2026-03-29T01:00:00+01:00",
                "2026-03-29T03:00:00+02:00",
                "2026-03-29T04:00:00+02:00",
                "2026-03-29T05:00:00+02:00",
            ]
        );
        // In autumn 02:00 comes twice: it runs once, the first time.
        let autumn = early.times(&summer("2026-10-24T23:30:00+02:00"), &summer("2026-10-25T12:00:00+01:00"));
        assert_eq!(
            autumn.iter().map(DateTime::to_rfc3339).collect::<Vec<_>>(),
            [
                "2026-10-25T00:00:00+02:00",
                "2026-10-25T01:00:00+02:00",
                "2026-10-25T02:00:00+02:00",
                "2026-10-25T03:00:00+01:00",
                "2026-10-25T04:00:00+01:00",
                "2026-10-25T05:00:00+01:00",
            ]
        );
        // The next run from the evening before the spring change, and across the skipped hour.
        assert_eq!(
            early.next(&summer("2026-03-28T23:30:00+01:00")).as_ref().map(DateTime::to_rfc3339).as_deref(),
            Some("2026-03-29T00:00:00+01:00")
        );
        assert_eq!(
            early.next(&summer("2026-03-29T01:30:00+01:00")).as_ref().map(DateTime::to_rfc3339).as_deref(),
            Some("2026-03-29T03:00:00+02:00")
        );
        // Once a day at a time the clocks skip: no run that day, the next day's instead.
        let skipped = Schedule::daily("02:30");
        assert_eq!(
            skipped.next(&summer("2026-03-29T00:00:00+01:00")).as_ref().map(DateTime::to_rfc3339).as_deref(),
            Some("2026-03-30T02:30:00+02:00")
        );
    }

    #[test]
    fn a_schedule_without_days_or_with_a_window_that_cant_end_never_runs() {
        let none = Schedule { days: Vec::new(), ..window(&Day::ALL, 1, "08:00", "17:00") };
        assert_eq!(none.problem(), Some("Pick a day for it to run on."));
        assert_eq!(none.next(&at("2026-10-19T00:00:00+00:00")), None);
        assert!(
            none.times(&at("2026-10-19T00:00:00+00:00"), &at("2026-10-26T00:00:00+00:00")).is_empty(),
            "no times in a week"
        );
        let closed = window(&Day::ALL, 1, "08:00", "08:00");
        assert_eq!(closed.problem(), Some("The window ends where it starts: pick another end."));
        assert_eq!(closed.next(&at("2026-10-19T00:00:00+00:00")), None);
        assert!(window(&Day::ALL, 1, "08:00", "five").problem().is_some());
        assert!(window(&Day::ALL, 1, "08:00", "17:00").is_valid());
        // Once a day, a window means nothing.
        let once = Schedule { every: None, ..window(&Day::ALL[..5], 1, "09:00", "09:00") };
        assert!(once.is_valid());
        assert_eq!(once.describe(), "Weekdays at 09:00");
    }

    #[test]
    fn keeps_a_window_where_an_older_akyba_cant_mistake_it() {
        let hourly = window(&Day::ALL[..5], 1, "08:00", "17:00");
        let json = serde_json::to_string(&hourly).expect("written");
        assert_eq!(json, r#"{"days":["mon","tue","wed","thu","fri"],"every":1,"between":["08:00","17:00"]}"#);
        // Without `at`, which every Akyba before windows needs, so none of them runs it all day.
        assert!(!json.contains(r#""at""#));
        assert_eq!(serde_json::from_str::<Schedule>(&json).expect("read"), hourly);
        assert_eq!(hourly.describe(), "Weekdays, every hour from 08:00 to 17:00");
        assert_eq!(window(&Day::ALL, 3, "06:00", "18:00").describe(), "Every 3 hours from 06:00 to 18:00");
        // Once a day, a window isn't kept.
        let once = Schedule { every: None, ..hourly };
        assert_eq!(
            serde_json::to_string(&once).expect("written"),
            r#"{"days":["mon","tue","wed","thu","fri"],"at":"08:00"}"#
        );
    }

    #[test]
    fn starts_the_last_run_of_a_window_and_nothing_after_it() {
        let mut book = Book::default();
        book.routines.push(routine("sweep", window(&Day::ALL[..5], 1, "08:00", "17:00")));
        assert_eq!(book.check(&at("2026-10-19T16:50:00+00:00")), Vec::new());
        // 17:00 is the window's last run.
        let due = book.check(&at("2026-10-19T17:05:00+00:00"));
        assert_eq!(due, [("sweep".to_owned(), at("2026-10-19T17:00:00+00:00").timestamp())]);
        // Through the evening and the night, nothing is due and nothing is missed.
        assert_eq!(book.check(&at("2026-10-20T07:55:00+00:00")), Vec::new());
        assert!(book.runs.is_empty(), "no run is waiting overnight");
        let due = book.check(&at("2026-10-20T08:01:00+00:00"));
        assert_eq!(due, [("sweep".to_owned(), at("2026-10-20T08:00:00+00:00").timestamp())]);
    }

    #[test]
    fn finds_daily_weekday_and_hourly_times() {
        let daily = Schedule::daily("09:00");
        // Friday 8:00 to Monday 10:00, an hour ahead of UTC.
        let (friday, monday) = (at("2026-10-16T08:00:00+01:00"), at("2026-10-19T10:00:00+01:00"));
        assert_eq!(daily.times(&friday, &monday).len(), 4);
        let weekdays = days(&Day::ALL[..5], "9:00", None);
        let times = weekdays.times(&friday, &monday);
        assert_eq!(
            times.iter().map(DateTime::to_rfc3339).collect::<Vec<_>>(),
            ["2026-10-16T09:00:00+01:00", "2026-10-19T09:00:00+01:00"]
        );
        let every = days(&Day::ALL, "00:00", Some(6));
        let times = every.times(&at("2026-10-16T05:00:00+01:00"), &at("2026-10-16T13:00:00+01:00"));
        assert_eq!(
            times.iter().map(DateTime::to_rfc3339).collect::<Vec<_>>(),
            ["2026-10-16T06:00:00+01:00", "2026-10-16T12:00:00+01:00"]
        );
        assert_eq!(weekdays.next(&at("2026-10-17T12:00:00+01:00")), Some(at("2026-10-19T09:00:00+01:00")));
        assert_eq!(weekdays.describe(), "Weekdays at 9:00");
        assert!(!Schedule::daily("nine").is_valid());
        assert!(!days(&Day::ALL, "00:00", Some(0)).is_valid());
        assert!(!days(&[], "09:00", None).is_valid());
    }

    #[test]
    fn runs_every_few_hours_on_its_days_from_its_time_until_midnight() {
        // Monday and Wednesday, every 3 hours from 17:00: 17, 20 and 23 on each.
        let schedule = days(&[Day::Mon, Day::Wed], "17:00", Some(3));
        let times = schedule.times(&at("2026-10-19T00:00:00+00:00"), &at("2026-10-22T00:00:00+00:00"));
        assert_eq!(
            times.iter().map(DateTime::to_rfc3339).collect::<Vec<_>>(),
            [
                "2026-10-19T17:00:00+00:00",
                "2026-10-19T20:00:00+00:00",
                "2026-10-19T23:00:00+00:00",
                "2026-10-21T17:00:00+00:00",
                "2026-10-21T20:00:00+00:00",
                "2026-10-21T23:00:00+00:00",
            ]
        );
    }

    #[test]
    fn says_its_days_and_times_in_words() {
        assert_eq!(Schedule::daily("09:00").describe(), "Every day at 09:00");
        assert_eq!(days(&Day::ALL[..5], "09:00", None).describe(), "Weekdays at 09:00");
        assert_eq!(days(&Day::ALL[5..], "10:00", None).describe(), "Weekends at 10:00");
        assert_eq!(days(&[Day::Mon, Day::Thu], "18:00", None).describe(), "Mon, Thu at 18:00");
        assert_eq!(days(&Day::ALL, "00:00", Some(2)).describe(), "Every 2 hours");
        assert_eq!(days(&Day::ALL, "08:00", Some(1)).describe(), "Every hour from 08:00");
        assert_eq!(days(&Day::ALL[..5], "08:00", Some(6)).describe(), "Weekdays, every 6 hours from 08:00");
    }

    #[test]
    fn reads_the_first_shape_of_a_schedule() {
        let read = |json: &str| serde_json::from_str::<Schedule>(json).expect("a schedule");
        assert_eq!(read(r#"{"kind":"daily","at":"09:00"}"#), Schedule::daily("09:00"));
        assert_eq!(read(r#"{"kind":"daily","at":"09:00","weekdays":true}"#), days(&Day::ALL[..5], "09:00", None));
        assert_eq!(read(r#"{"kind":"every","hours":4}"#), days(&Day::ALL, "00:00", Some(4)));
        let now = days(&[Day::Sat], "10:30", Some(2));
        let json = serde_json::to_string(&now).expect("written");
        assert_eq!(json, r#"{"days":["sat"],"at":"10:30","every":2}"#);
        assert_eq!(read(&json), now);
        assert!(!serde_json::to_string(&Schedule::daily("09:00")).expect("written").contains("every"));
    }

    #[test]
    fn starts_what_is_due_and_writes_down_what_was_missed() {
        let mut book = Book::default();
        book.routines.push(routine("deps", Schedule::daily("09:00")));
        book.routines.push(Routine { on: false, ..routine("paused", days(&Day::ALL, "00:00", Some(1))) });
        // The first look only starts the clock.
        assert_eq!(book.check(&at("2026-10-16T08:00:00+00:00")), Vec::new());
        // Closed over the weekend, opened on Monday at 9:05: Saturday and Sunday were missed.
        let due = book.check(&at("2026-10-19T09:05:00+00:00"));
        assert_eq!(due, [("deps".to_owned(), at("2026-10-19T09:00:00+00:00").timestamp())]);
        let missed: Vec<i64> = book.runs.iter().filter(|run| run.ran.is_none()).map(|run| run.due).collect();
        assert_eq!(missed.len(), 3);
        // Opened again at noon on Tuesday: too late to start Tuesday's.
        assert_eq!(book.check(&at("2026-10-20T12:00:00+00:00")), Vec::new());
        assert_eq!(book.runs.len(), 4);
        book.started("deps", due[0].1, due[0].1 + 5);
        book.tie_session("deps", due[0].1, "0b6f7c2e-1a2b-4c3d-9e8f-001122334455");
        assert_eq!(
            book.runs.last().and_then(|run| run.session.as_deref()),
            Some("0b6f7c2e-1a2b-4c3d-9e8f-001122334455")
        );
    }

    #[test]
    fn a_run_goes_as_its_pane_says_and_closes_with_it() {
        use crate::agents::state::AgentState;
        let mut book = Book::default();
        book.routines.push(routine("deps", Schedule::daily("09:00")));
        book.started("deps", 900, 905);
        let state = |book: &Book| book.runs.last().map(Run::state);
        assert_eq!(state(&book), Some(RunState::Running));
        // Each agent's pane says the same states, so this holds for all three.
        assert!(book.note_outcome("deps", 900, Outcome::NeedsYou, 960));
        assert_eq!(state(&book), Some(RunState::NeedsYou));
        assert!(!book.note_outcome("deps", 900, Outcome::NeedsYou, 990));
        assert_eq!(book.runs.last().and_then(|run| run.changed), Some(960));
        assert_eq!(Outcome::of(AgentState::YourTurn), Some(Outcome::Finished));
        assert_eq!(Outcome::of(AgentState::Idle), None);
        assert!(book.note_outcome("deps", 900, Outcome::Finished, 1000));
        // Closing a finished run's pane leaves it finished; one at work is closed.
        book.closed("deps", 900, 1100);
        assert_eq!(state(&book), Some(RunState::Finished));
        book.started("deps", 2000, 2001);
        book.closed("deps", 2000, 2100);
        assert_eq!(state(&book), Some(RunState::Closed));
        // A missed run has no outcome to note.
        book.runs.push(Run::missed("deps", 3000));
        assert!(!book.note_outcome("deps", 3000, Outcome::Running, 3001));
        // A run from before outcomes were kept reads as one that ran.
        let old: Run = serde_json::from_str(r#"{"routine":"deps","due":1,"ran":2}"#).expect("a run");
        assert_eq!(old.state(), RunState::Ran);
        // Left at work when Akyba quit: closed when it starts again.
        book.started("deps", 4000, 4001);
        assert!(book.has_open_runs());
        book.close_open_runs(5000);
        assert!(!book.has_open_runs());
        assert_eq!(state(&book), Some(RunState::Closed));
        // Left waiting for you when Akyba quit: still waiting when it starts again, so the title
        // bar's button stays orange rather than showing an older finished run.
        book.started("deps", 6000, 6001);
        assert!(book.note_outcome("deps", 6000, Outcome::NeedsYou, 6002));
        book.close_open_runs(7000);
        assert_eq!(state(&book), Some(RunState::NeedsYou));
        assert_eq!(book.news().map(|news| news.state), Some(RunState::NeedsYou));
    }

    #[test]
    fn the_button_shows_what_matters_most_since_automations_was_opened() {
        let mut book = Book::default();
        book.routines
            .push(Routine { name: "Dependency update".to_owned(), ..routine("deps", Schedule::daily("09:00")) });
        book.routines.push(Routine { name: "Test sweep".to_owned(), ..routine("tests", Schedule::daily("10:00")) });
        assert_eq!(book.news(), None);
        book.started("deps", 900, 900);
        book.note_outcome("deps", 900, Outcome::Finished, 1000);
        let news = book.news().expect("news");
        assert_eq!(
            (news.name.as_str(), news.state, news.when, news.others),
            ("Dependency update", RunState::Finished, 1000, 0)
        );
        assert_eq!(news.words(|at| format!("@{at}")), "Dependency update finished at @1000");
        // One at work matters more than one that finished.
        book.started("tests", 1100, 1100);
        let news = book.news().expect("news");
        assert_eq!((news.name.as_str(), news.state, news.others), ("Test sweep", RunState::Running, 1));
        assert_eq!(news.words(|at| format!("@{at}")), "Test sweep is running, since @1100, and 1 more");
        // One that failed, more than either.
        book.note_outcome("deps", 900, Outcome::Failed, 1200);
        assert_eq!(book.news().map(|news| news.state), Some(RunState::Failed));
        // Opening Automations clears it; what happens after shows again.
        book.seen = 1300;
        assert_eq!(book.news(), None);
        book.note_outcome("tests", 1100, Outcome::NeedsYou, 1400);
        assert_eq!(book.news().map(|news| (news.state, news.others)), Some((RunState::NeedsYou, 0)));
        // A missed run waits for you too, to run by hand; a closed one isn't news.
        book.seen = 1500;
        book.runs.push(Run::missed("deps", 1600));
        assert_eq!(
            book.news().map(|news| news.words(|at| format!("@{at}"))).as_deref(),
            Some("Dependency update missed its run at @1600: Akyba wasn't open")
        );
        book.seen = 1700;
        book.started("tests", 1800, 1800);
        book.closed("tests", 1800, 1900);
        assert_eq!(book.news(), None);
        assert_eq!(RunState::Missed.mark(), crate::agents::state::AgentState::NeedsYou);
        assert_eq!(RunState::Finished.mark(), crate::agents::state::AgentState::YourTurn);
    }

    #[test]
    fn a_short_label_says_the_day_only_when_it_isnt_today() {
        let now = at("2026-10-21T15:00:00+02:00");
        assert_eq!(short_label(&at("2026-10-21T09:00:00+02:00"), &now), "09:00");
        assert_eq!(short_label(&at("2026-10-19T09:00:00+02:00"), &now), "Mon 09:00");
        assert_eq!(short_label(&at("2026-10-12T09:00:00+02:00"), &now), "Mon 12 Oct");
    }

    #[test]
    fn keeps_the_book_in_a_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("routines.json");
        let mut book = Book::default();
        book.routines.push(routine("deps", days(&Day::ALL, "00:00", Some(4))));
        book.started("deps", 100, 105);
        book.save(&file).expect("saved");
        assert_eq!(Book::load(&file), book);
        assert_eq!(Book::load(&dir.path().join("none.json")), Book::default());
    }

    #[test]
    fn a_fresh_worktree_is_named_after_the_run() {
        let due = chrono::Local.with_ymd_and_hms(2026, 12, 14, 9, 0, 0).single().expect("a time").timestamp();
        assert_eq!(fresh_work("Morning check", due), "Morning check 20261214-0900");
        assert_eq!(crate::git::branch_for(&fresh_work("Morning check", due)), "morning-check-20261214-0900");
    }

    #[test]
    fn a_fresh_worktree_goes_only_when_the_run_left_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let repo = dir.path().join("acme-web");
        std::fs::create_dir(&repo).expect("a folder");
        let sh = |at: &Path, args: &[&str]| {
            assert!(crate::git::command(at).args(args).status().is_ok_and(|status| status.success()), "git {args:?}");
        };
        sh(&repo, &["init", "--quiet", "--initial-branch=main"]);
        sh(&repo, &["config", "user.email", "test@akyba.local"]);
        sh(&repo, &["config", "user.name", "Akyba tests"]);
        std::fs::write(repo.join("a.ts"), "1\n").expect("written");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "--quiet", "-m", "first"]);
        let base = crate::git::head(&repo).expect("a commit");
        let (quiet, _) = crate::git::work_worktree(&repo, "Nightly 20261214-0100").expect("made");
        assert_eq!(tidy_fresh_worktree(&quiet, &base), Ok(Tidied::Removed));
        assert!(!quiet.exists());
        let (busy, _) = crate::git::work_worktree(&repo, "Nightly 20261214-0200").expect("made");
        std::fs::write(busy.join("a.ts"), "2\n").expect("written");
        assert!(matches!(tidy_fresh_worktree(&busy, &base), Ok(Tidied::Kept(_))));
        sh(&busy, &["commit", "--quiet", "-am", "the run's work"]);
        assert_eq!(tidy_fresh_worktree(&busy, &base), Ok(Tidied::Kept("it has a new commit".to_owned())));
        assert!(busy.exists());
    }
}
