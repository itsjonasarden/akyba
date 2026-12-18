//! Scheduled agents: routines Akyba starts on its own, an agent with a prompt in a folder, once a
//! day or every few hours. Akyba can only start what's due while it's open, so the book keeps every
//! run, and the ones whose time passed while it was closed (or the Mac slept) show as missed, to run
//! by hand. Kept in `routines.json` beside Akyba's settings. People call them automations; the
//! code keeps its first name, and so does the file, so nothing has to move.
//!
//! One can run in a fresh worktree each time: made for the run, named after it and its time, and
//! removed once its pane closes, unless the run left work there (commits or anything uncommitted).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike as _, Duration, NaiveTime, TimeZone, Weekday};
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

/// When a routine runs: on its days, at a time, or every few hours from that time until midnight.
/// Kept as `{"days": ["mon", …], "at": "09:00", "every": 2}` (`every` left out for once a day); the
/// first shape (`{"kind": "daily", "at", "weekdays"}`, `{"kind": "every", "hours"}`) still reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredSchedule")]
pub struct Schedule {
    /// The days it runs on, Monday first.
    pub days: Vec<Day>,
    /// Its time (`09:00`), or its first time of the day when it runs every few hours.
    pub at: String,
    /// Every this many hours from `at` until midnight; `None` runs once a day, at `at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u32>,
}

/// A schedule as `routines.json` may hold it: as now, or in its first shape.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredSchedule {
    Now {
        days: Vec<Day>,
        at: String,
        #[serde(default)]
        every: Option<u32>,
    },
    First(FirstSchedule),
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
            StoredSchedule::Now { days, at, every } => Self { days, at, every },
            StoredSchedule::First(FirstSchedule::Daily { at, weekdays }) => {
                Self { days: if weekdays { Day::ALL[..5].to_vec() } else { Day::ALL.to_vec() }, at, every: None }
            }
            // Counted from midnight, as it was.
            StoredSchedule::First(FirstSchedule::Every { hours }) => {
                Self { days: Day::ALL.to_vec(), at: "00:00".to_owned(), every: Some(hours) }
            }
        }
    }
}

impl Schedule {
    /// Once a day at `at`, every day.
    #[must_use]
    pub fn daily(at: &str) -> Self {
        Self { days: Day::ALL.to_vec(), at: at.to_owned(), every: None }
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
    /// "Every 2 hours", "Weekdays, every hour from 08:00".
    #[must_use]
    pub fn describe(&self) -> String {
        let days = self.days_in_words();
        match self.every {
            None => format!("{days} at {}", self.at),
            Some(hours) => {
                let every = if hours == 1 { "every hour".to_owned() } else { format!("every {hours} hours") };
                let from = parse_time(&self.at)
                    .filter(|time| *time != NaiveTime::MIN)
                    .map(|_| format!(" from {}", self.at))
                    .unwrap_or_default();
                if days == "Every day" {
                    let mut words = every;
                    words[..1].make_ascii_uppercase();
                    format!("{words}{from}")
                } else {
                    format!("{days}, {every}{from}")
                }
            }
        }
    }

    /// Whether it can ever run: a day, a time that reads, and every 1 to 24 hours.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.days.is_empty()
            && parse_time(&self.at).is_some()
            && self.every.is_none_or(|hours| (1..=24).contains(&hours))
    }

    /// Its times on one of its days: `at`, or every few hours from `at` until midnight.
    fn clock(&self) -> Vec<NaiveTime> {
        let Some(first) = parse_time(&self.at) else { return Vec::new() };
        match self.every {
            None => vec![first],
            Some(hours) if (1..=24).contains(&hours) => {
                let step = Duration::hours(i64::from(hours));
                std::iter::successors(Some(first), |time| {
                    let (next, wrapped) = time.overflowing_add_signed(step);
                    (wrapped == 0).then_some(next)
                })
                .collect()
            }
            Some(_) => Vec::new(),
        }
    }

    /// Its times after `after`, up to and including `until`, in order.
    #[must_use]
    pub fn times<Tz: TimeZone>(&self, after: &DateTime<Tz>, until: &DateTime<Tz>) -> Vec<DateTime<Tz>> {
        let zone = after.timezone();
        let clock = self.clock();
        let mut times = Vec::new();
        let mut day = after.date_naive();
        while day <= until.date_naive() {
            if self.days.contains(&Day::of(day.weekday())) {
                for time in &clock {
                    // A time the clocks skip (the spring change) is left out that day.
                    if let Some(at) = zone.from_local_datetime(&day.and_time(*time)).earliest()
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
                    self.runs.push(Run { routine: routine.id.clone(), due, ran: None, session: None, worktree: None });
                }
            }
        }
        self.trim();
        start
    }

    /// Writes down that a routine started, for its time `due`, at `now`.
    pub fn started(&mut self, routine: &str, due: i64, now: i64) {
        self.runs.push(Run { routine: routine.to_owned(), due, ran: Some(now), session: None, worktree: None });
        self.trim();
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
        }
    }

    fn days(days: &[Day], at: &str, every: Option<u32>) -> Schedule {
        Schedule { days: days.to_vec(), at: at.to_owned(), every }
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
