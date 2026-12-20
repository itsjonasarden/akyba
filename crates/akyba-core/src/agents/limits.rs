//! An account's plan limits, as the panes speak of them: reading off an agent's screen that it
//! stopped at one, saying which and when it starts again, when one is close enough to mention, and
//! who can carry on instead: the same agent's other accounts first, then the Mac's other agents.
//! Nothing here acts: a pane offers, and the person picks. `limit_switch` is for what goes on by itself.

use chrono::{DateTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::agents::Agent;
use crate::agents::usage::Limit;
use crate::machines::identity::Identity;

/// Where an account nearing a limit is worth a word: once nearly used, once almost gone.
pub const NEAR_AT: [u8; 2] = [90, 95];

/// A limit an agent says it stopped at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Which, as a person says it ("weekly limit"), or "usage limit" when the agent doesn't say.
    pub limit: String,
    /// When it starts again, in the agent's words after "It resets" ("Dec 18 at 2am").
    pub resets: Option<String>,
    /// It's the plan's own. A spending cap or a budget somebody set (an "org's monthly" one) isn't,
    /// and other work on another account would get around it.
    pub plan: bool,
}

/// How far up the limit's line is looked for, in lines with something on them: Claude Code's menu
/// under it, each answer wrapped in a narrow pane, then its footer and a status line. Further up
/// is old news.
const LIMIT_LINES: usize = 14;
/// A line a narrow pane wrapped, put together from this many at most.
const WRAPPED: usize = 3;

/// What an agent says when its account has run out, read off the foot of its screen: Claude Code's
/// "You've hit your weekly limit · resets Dec 18 at 2am" or "5-hour limit reached", Codex's "You've
/// hit your usage limit. … Try again at 3:10 PM.", Antigravity's "You've reached your quota limit.
/// Resets …". Only a line that begins so (or a task that "failed: You've hit…"): prose about limits,
/// or a prompt quoting one, isn't it.
#[must_use]
pub fn on_screen(screen: &[String]) -> Option<Hit> {
    let used: Vec<usize> = (0..screen.len()).filter(|at| !screen[*at].trim().is_empty()).collect();
    used[used.len().saturating_sub(LIMIT_LINES)..].iter().rev().find_map(|at| {
        let lines = screen[*at..].iter().take(WRAPPED).take_while(|line| !line.trim().is_empty());
        let text = lines.map(|line| line.trim_matches(is_frame)).collect::<Vec<_>>().join("\n").replace('’', "'");
        hit(&text)
    })
}

/// Whether Claude Code's menu for a limit it reached is open ("What do you want to do? 1. Stop and
/// wait for limit to reset"): it waits for an answer, whatever it last reported it was doing.
#[must_use]
pub fn menu_on_screen(screen: &[String]) -> bool {
    crate::agents::choices::bottom(screen, LIMIT_LINES)
        .iter()
        .any(|line| line.to_lowercase().contains("stop and wait for limit to reset"))
}

fn is_frame(c: char) -> bool {
    c.is_whitespace() || matches!(c, '│' | '┃' | '|' | '╭' | '╮' | '╰' | '╯' | '─')
}

/// The limit a line starting at `text` says was reached, its wrapped rest after line breaks.
fn hit(text: &str) -> Option<Hit> {
    let start = text.find(|c: char| c.is_ascii_alphanumeric())?;
    // A mark may stand before it (⎿, ●, ■); a prompt's cursor, a quote or a list's dash may not.
    if !text[..start]
        .chars()
        .all(|c| c.is_whitespace() || c == '!' || (!c.is_ascii() && !matches!(c, '❯' | '›' | '“' | '‘')))
    {
        return None;
    }
    let said = &text[start..];
    let failed = said.match_indices(": ").map(|(at, _)| at).find(|at| {
        let before = said[..*at].to_lowercase();
        before.ends_with("failed") || before.ends_with("error")
    });
    sentence(said).or_else(|| failed.and_then(|at| sentence(&said[at + 2..])))
}

fn sentence(said: &str) -> Option<Hit> {
    let opening = ["You've hit your ", "You've reached your "].into_iter().find(|opening| starts(said, opening));
    let (words, rest) = if let Some(opening) = opening {
        let (words, rest) = before_word(&said[opening.len()..], "limit", 4)?;
        (words, rest)
    } else {
        let (words, rest) = before_word(said, "limit", 3)?;
        let rest = rest.strip_prefix([' ', '\n']).filter(|rest| starts(rest, "reached"))?.get("reached".len()..)?;
        if words.is_empty() || !words.iter().all(|word| KINDS.contains(&word.to_lowercase().as_str())) {
            return None;
        }
        (words, rest)
    };
    let ending = ends_there(rest)?;
    let plan = !words
        .iter()
        .map(|word| word.to_lowercase())
        .any(|word| matches!(word.as_str(), "spend" | "monthly" | "individual") || word.ends_with("'s"));
    Some(Hit { limit: named(&words, &ending)?, resets: resets_said(rest), plan })
}

/// What "… limit reached" says is an account's: "Context limit reached" isn't.
const KINDS: [&str; 12] = [
    "5-hour",
    "session",
    "daily",
    "weekly",
    "monthly",
    "usage",
    "quota",
    "third-party",
    "opus",
    "sonnet",
    "haiku",
    "fable",
];

fn starts(text: &str, with: &str) -> bool {
    text.get(..with.len()).is_some_and(|start| start.eq_ignore_ascii_case(with))
}

/// The words of `text` before `word`, at most `most`, and what follows it.
fn before_word<'a>(text: &'a str, word: &str, most: usize) -> Option<(Vec<&'a str>, &'a str)> {
    let mut words = Vec::new();
    let mut at = 0;
    for piece in text.split([' ', '\n']) {
        let bare = piece.trim_end_matches(|c: char| !c.is_alphanumeric());
        if bare.eq_ignore_ascii_case(word) {
            return Some((words, &text[at + bare.len()..]));
        }
        if !piece.is_empty() {
            // Punctuation before the word ends the phrase: it's another sentence's "limit".
            if words.len() == most || bare.len() != piece.len() {
                return None;
            }
            words.push(piece);
        }
        at += piece.len() + 1;
    }
    None
}

/// What follows a limit's name: nothing, or what it's for (a model, "this week").
enum Ending {
    Plain,
    For(String),
}

/// Whether the phrase ends after its "limit", as a message does and prose doesn't: at the line's
/// end, a full stop or a dot between parts, "for" a model or "this week".
fn ends_there(rest: &str) -> Option<Ending> {
    if let Some(named) = rest.strip_prefix(" for ") {
        let end = named.find(['\n', '·', '∙']).unwrap_or(named.len());
        let named = named[..end].split(". ").next().unwrap_or_default().trim().trim_end_matches('.');
        return (named.split_whitespace().count() <= 3).then(|| Ending::For(named.to_owned()));
    }
    let rest = rest.trim_start_matches(' ');
    (rest.is_empty() || rest.starts_with(['\n', '.', '·', '∙', '•', '('])).then_some(Ending::Plain)
}

/// The limit's name from its own words ("weekly", "session", "Opus", "org's monthly usage"), or
/// `None` for one that isn't the account's (fast mode's).
fn named(words: &[&str], ending: &Ending) -> Option<String> {
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    if lower.iter().any(|word| word == "fast") {
        return None;
    }
    let mut kept: Vec<String> = words
        .iter()
        .zip(&lower)
        .filter(|(_, lower)| !matches!(lower.as_str(), "usage" | "quota" | "third-party") && !lower.ends_with("'s"))
        .map(|(word, lower)| match lower.as_str() {
            "session" => "5-hour".to_owned(),
            "5-hour" | "daily" | "weekly" | "monthly" | "spend" => lower.clone(),
            _ => (*word).to_owned(),
        })
        .collect();
    let kind = if lower.iter().any(|word| word == "quota") { "quota limit" } else { "usage limit" };
    match ending {
        Ending::For(week) if week == "this week" => kept.insert(0, "weekly".to_owned()),
        Ending::For(model) => return Some(format!("{kind} for {model}")),
        Ending::Plain => {}
    }
    Some(if kept.is_empty() { kind.to_owned() } else { format!("{} limit", kept.join(" ")) })
}

/// When the limit starts again, after "resets" or "try again", for "It resets …": the words that
/// tell a time, up to the first that doesn't (a timezone in brackets, the next sentence).
fn resets_said(rest: &str) -> Option<String> {
    let lower = rest.to_lowercase();
    let at = ["resets ", "resets\n", "try again ", "try again\n"]
        .iter()
        .filter_map(|said| lower.find(said).map(|at| at + said.len()))
        .min()?;
    let mut words: Vec<&str> = Vec::new();
    for word in rest.get(at..)?.split_whitespace() {
        let bare = word.trim_end_matches(['.', ',']);
        if !tells_time(&bare.to_lowercase()) {
            break;
        }
        words.push(if word.ends_with('.') { bare } else { word });
        if word.ends_with('.') {
            break;
        }
    }
    // "at" or "on" left hanging says nothing.
    while words.last().is_some_and(|word| matches!(word.to_lowercase().as_str(), "at" | "in" | "on")) {
        words.pop();
    }
    let first = words.first()?;
    let said = words.join(" ").trim_end_matches(',').to_owned();
    Some(if !first.starts_with(|c: char| c.is_ascii_digit()) {
        said
    } else if said.contains(':') || said.to_lowercase().ends_with("am") || said.to_lowercase().ends_with("pm") {
        format!("at {said}")
    } else {
        format!("in {said}")
    })
}

fn tells_time(word: &str) -> bool {
    const WORDS: [&str; 10] = ["at", "in", "on", "today", "tomorrow", "am", "pm", "and", "later", "noon"];
    const UNITS: [&str; 16] =
        ["", "am", "pm", "h", "m", "s", "d", "st", "nd", "rd", "th", "hour", "hours", "days", "min", "minutes"];
    const NAMES: [&str; 19] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec", "mon", "tue", "wed", "thu",
        "fri", "sat", "sun",
    ];
    let number = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':');
    WORDS.contains(&word)
        || UNITS.contains(&number) && !word.is_empty()
        || matches!(word, "day" | "minute" | "week" | "weeks")
        || (word.len() >= 3 && word.chars().all(|c| c.is_ascii_lowercase()) && {
            let full = ["january", "february", "march", "april", "june", "july", "august", "september", "october"];
            let rest =
                ["november", "december", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
            NAMES.contains(&word) || full.contains(&word) || rest.contains(&word)
        })
}

/// A limit's name as a person says it, from the usage's label: "Session" is the 5-hour limit,
/// "Week" the weekly one, a model's own week ("Fable", "Mini · Week", "Week · Gemini") its weekly
/// limit, and another window by its length ("Day", "3 days", "12 h").
#[must_use]
pub fn words(label: &str) -> String {
    let window = |part: &str| {
        Some(match part {
            "Session" => "5-hour".to_owned(),
            "Day" => "daily".to_owned(),
            "Week" => "weekly".to_owned(),
            "Month" => "monthly".to_owned(),
            _ => {
                let (count, unit) = part.split_once(' ').filter(|(count, _)| count.parse::<u32>().is_ok())?;
                format!("{count}-{}", if unit == "h" { "hour" } else { "day" })
            }
        })
    };
    let parts: Vec<&str> = label.split(" · ").collect();
    if parts == ["Limit"] {
        return "usage limit".to_owned();
    }
    match parts.iter().position(|part| window(part).is_some()) {
        Some(at) => {
            let length = window(parts[at]).unwrap_or_default();
            let model: Vec<&str> =
                parts.iter().enumerate().filter(|(index, _)| *index != at).map(|(_, part)| *part).collect();
            if model.is_empty() { format!("{length} limit") } else { format!("{length} {} limit", model.join(" ")) }
        }
        None => format!("weekly {label} limit"),
    }
}

/// When a window starts again, on this Mac's clock, for "It resets …": "today at 14:00",
/// "Friday at 02:00", "18 Dec at 02:00".
#[must_use]
pub fn resets_words(at: i64, now: i64) -> Option<String> {
    resets_words_in(&chrono::Local, at, now)
}

fn resets_words_in<Tz: TimeZone>(clock: &Tz, at: i64, now: i64) -> Option<String>
where
    Tz::Offset: std::fmt::Display,
{
    let local = |seconds| DateTime::from_timestamp(seconds, 0).map(|time| time.with_timezone(clock));
    let (at, now) = (local(at)?, local(now)?);
    let day = match (at.date_naive() - now.date_naive()).num_days() {
        0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        2..=6 => at.format("%A").to_string(),
        _ => at.format("%-d %b").to_string(),
    };
    Some(format!("{day} at {}", at.format("%H:%M")))
}

/// The limits whose window still runs: what was read of one that has started again since is old.
fn running(limits: &[Limit], now: i64) -> impl Iterator<Item = &Limit> {
    limits.iter().filter(move |limit| limit.resets_at.is_none_or(|at| at > now))
}

/// The limit that's used up, the one that holds longest when there are several.
#[must_use]
pub fn used_up(limits: &[Limit], now: i64) -> Option<&Limit> {
    running(limits, now).filter(|limit| limit.percent >= 100.).max_by_key(|limit| limit.resets_at)
}

/// How much of its fullest limit an account has used, 0–100.
pub(crate) fn most_used(limits: &[Limit], now: i64) -> f64 {
    running(limits, now).map(|limit| limit.percent).fold(0., f64::max)
}

/// The limit nearest its end among those past 90%, and the mark it passed (90 or 95), leaving out
/// any put away at that mark (`whose` account it is, in `put_away`). None once one is used up:
/// that's said instead.
#[must_use]
pub fn near<'a>(limits: &'a [Limit], whose: &str, put_away: &Marks, now: i64) -> Option<(&'a Limit, u8)> {
    if used_up(limits, now).is_some() {
        return None;
    }
    running(limits, now)
        .filter_map(|limit| Some((limit, mark(limit.percent)?)))
        .filter(|(limit, mark)| put_away.of(whose, limit) < *mark)
        .max_by(|(a, _), (b, _)| a.percent.total_cmp(&b.percent))
}

/// A share as it's said: whole, and never rounded up to a mark it hasn't passed.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0–100 first")]
pub fn whole(percent: f64) -> u8 {
    percent.clamp(0., 100.).floor() as u8
}

/// The last mark a share passed.
#[must_use]
pub fn mark(percent: f64) -> Option<u8> {
    NEAR_AT.iter().rev().copied().find(|at| percent >= f64::from(*at))
}

/// The marks already dealt with, by account and limit, each for its window alone: an offer put away
/// at 90% stays away in every pane on that account until 95%, and then until the window starts again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks(Vec<Marked>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Marked {
    whose: String,
    limit: String,
    resets_at: Option<i64>,
    mark: u8,
}

impl Marks {
    /// Two readings of one window may give its end some seconds apart; two windows are hours apart.
    const SAME_WINDOW: u64 = 3600;

    fn at(&self, whose: &str, limit: &Limit) -> Option<usize> {
        self.0.iter().position(|marked| {
            marked.whose == whose
                && marked.limit == limit.label
                && match (marked.resets_at, limit.resets_at) {
                    (Some(a), Some(b)) => a.abs_diff(b) < Self::SAME_WINDOW,
                    (a, b) => a == b,
                }
        })
    }

    /// The highest mark dealt with for this limit's window, 0 when none.
    #[must_use]
    pub fn of(&self, whose: &str, limit: &Limit) -> u8 {
        self.at(whose, limit).map_or(0, |at| self.0[at].mark)
    }

    /// Deals with `mark` for this limit's window, and forgets windows that ended by `now`.
    pub fn set(&mut self, whose: &str, limit: &Limit, mark: u8, now: i64) {
        self.0.retain(|marked| marked.resets_at.is_none_or(|at| at > now));
        match self.at(whose, limit) {
            Some(at) => self.0[at].mark = self.0[at].mark.max(mark),
            None => self.0.push(Marked {
                whose: whose.to_owned(),
                limit: limit.label.clone(),
                resets_at: limit.resets_at,
                mark,
            }),
        }
    }
}

/// Whether two readings are of one plan's windows: what they both have starts again at the same
/// time, the 5-hour window apart, as two logins' may. A session still open on an old login hands on
/// that login's limits; its windows tell.
#[must_use]
pub fn same_windows(one: &[Limit], other: &[Limit]) -> bool {
    let mut common = one
        .iter()
        .filter(|limit| limit.label != "Session")
        .filter_map(|a| Some((a.resets_at?, other.iter().find(|b| b.label == a.label)?.resets_at?)))
        .peekable();
    common.peek().is_some() && common.all(|(a, b)| a.abs_diff(b) < Marks::SAME_WINDOW)
}

/// One account on this Mac, as a pane looking for somewhere to carry on sees it.
#[derive(Debug, Clone)]
pub struct Standing {
    pub agent: Agent,
    pub account: String,
    pub name: String,
    /// New panes of its agent start on it.
    pub default: bool,
    /// Its agent is installed and it's logged in, as far as is known.
    pub ready: bool,
    /// It keeps its sessions with its agent's main account, so one started there resumes here.
    pub shares_sessions: bool,
    /// Its plan's limits, when they're known.
    pub limits: Option<Vec<Limit>>,
    /// Who it's logged in as, when that's known.
    pub login: Option<Identity>,
    /// When its limits were read, in Unix seconds.
    pub read_at: Option<i64>,
}

/// Why a pane looks for somewhere else to carry on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Its account ran out.
    Reached,
    /// Its account is nearly out: worth moving only to one known to have more left.
    Near,
}

/// Somewhere a pane's work can carry on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What picks it: the account's id, or `codex/main` for another agent's.
    pub id: String,
    pub agent: Agent,
    pub account: String,
    /// The account's name, or the other agent's.
    pub name: String,
    /// It's another account of the same agent.
    pub same_agent: bool,
    /// The same conversation goes on; otherwise a new one starts, and reads what changed.
    pub resumes: bool,
}

/// Who can carry on for `agent` on `account`: its other accounts that are ready and not used up
/// (below 90% themselves when the move is only for being near), in the order Settings lists them,
/// never one with the same login, then each other agent that's ready and below 90%, on its default account or else its first that
/// has room. `session`: the pane's session is known, so it can be resumed.
#[must_use]
pub fn who_can(agent: Agent, account: &str, session: bool, all: &[Standing], why: Why, now: i64) -> Vec<Choice> {
    let nearly = f64::from(NEAR_AT[0]);
    let has_room = |standing: &&Standing| {
        standing.ready && standing.limits.as_ref().map_or(why == Why::Reached, |limits| most_used(limits, now) < nearly)
    };
    let stopped = all.iter().find(|one| one.agent == agent && one.account == account);
    let shares = stopped.is_some_and(|one| one.shares_sessions);
    // An account with the same login has the same plan, so it ran out too.
    let same_login = |one: &Standing| {
        stopped
            .and_then(|stopped| stopped.login.as_ref())
            .zip(one.login.as_ref())
            .is_some_and(|(stopped, other)| stopped.same_login(other))
    };
    let mut choices: Vec<Choice> = all
        .iter()
        .filter(|one| one.agent == agent && one.account != account && !same_login(one))
        .filter(|one| match why {
            Why::Reached => one.ready && one.limits.as_ref().is_none_or(|limits| used_up(limits, now).is_none()),
            Why::Near => has_room(one),
        })
        .map(|one| Choice {
            id: one.account.clone(),
            agent,
            account: one.account.clone(),
            name: one.name.clone(),
            same_agent: true,
            resumes: session && shares && one.shares_sessions,
        })
        .collect();
    choices.extend(Agent::ALL.into_iter().filter(|other| *other != agent).filter_map(|other| {
        let mut roomy: Vec<&Standing> = all.iter().filter(|one| one.agent == other).filter(has_room).collect();
        roomy.sort_by_key(|one| !one.default);
        let one = roomy.first()?;
        let name = if one.default { other.name().to_owned() } else { format!("{} ({})", other.name(), one.name) };
        Some(Choice {
            id: format!("{}/{}", other.program(), one.account),
            agent: other,
            account: one.account.clone(),
            name,
            same_agent: false,
            resumes: false,
        })
    }));
    choices
}

/// Whose a limit is: its login's, so two accounts with one login are spoken of once and put away
/// together; the account's while its login isn't known. The panes' offers use the same key.
#[must_use]
pub fn whose(standing: &Standing) -> String {
    let login = standing.login.as_ref().map(Identity::key);
    format!("{}/{}", standing.agent.program(), login.as_deref().unwrap_or(&standing.account))
}

/// An account past 90% of a limit, or past 95%, as the status bar tells of it: once at each mark in
/// each window, until it's dealt with (carried on elsewhere, or put away).
#[derive(Debug, Clone, PartialEq)]
pub struct Nearing {
    pub agent: Agent,
    pub account: String,
    /// Its name, as Settings lists it.
    pub name: String,
    /// Whose the limit is (`whose`), to put it away by.
    pub whose: String,
    pub limit: Limit,
    /// The mark it passed: 90 or 95.
    pub mark: u8,
    /// Where its agents can go on: its agent's other accounts with room, in the order Settings lists
    /// them. Another agent can't take a running session over, so none is offered here.
    pub to: Vec<Choice>,
}

/// The account to tell of now: of those past a mark nobody has dealt with, the one nearest its end.
/// Two accounts with one login are one plan, told of once.
#[must_use]
pub fn nearing(all: &[Standing], put_away: &Marks, now: i64) -> Option<Nearing> {
    let mut seen: Vec<String> = Vec::new();
    all.iter()
        .filter(|one| {
            let whose = whose(one);
            let first = !seen.contains(&whose);
            seen.push(whose);
            first
        })
        .filter_map(|one| {
            let (limit, mark) = near(one.limits.as_deref()?, &whose(one), put_away, now)?;
            Some((one, limit, mark))
        })
        .max_by(|(_, a, _), (_, b, _)| a.percent.total_cmp(&b.percent))
        .map(|(one, limit, mark)| Nearing {
            agent: one.agent,
            account: one.account.clone(),
            name: one.name.clone(),
            whose: whose(one),
            limit: limit.clone(),
            mark,
            to: who_can(one.agent, &one.account, true, all, Why::Near, now)
                .into_iter()
                .filter(|choice| choice.same_agent)
                .collect(),
        })
}

/// What the status bar's card says of a limit that's near: "Main is at 91% of its week".
#[must_use]
pub fn nearing_title(name: &str, limit: &Limit) -> String {
    let which = if limit.label == "Week" { "week".to_owned() } else { words(&limit.label) };
    format!("{name} is at {}% of its {which}", whole(limit.percent))
}

/// What a pane says over its offer: "Main has used 90% of its weekly limit. It resets Friday at
/// 02:00.", or once it's reached "Main hit its weekly limit. …".
#[must_use]
pub fn said(from: &str, limit: &str, used: Option<u8>, resets: Option<&str>) -> String {
    let what = match used {
        Some(used) => format!("{from} has used {used}% of its {limit}."),
        None => format!("{from} hit its {limit}."),
    };
    match resets {
        // The time keeps to its words: a narrow pane wraps before "Friday at 02:00", never inside it,
        // so "02:00." can't end up on a line of its own.
        Some(resets) => format!("{what} It resets {}.", resets.replace(' ', "\u{a0}")),
        None => what,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::accounts::MAIN;

    const NOW: i64 = 1_792_410_000;

    fn screen(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn read(text: &str) -> Option<(String, Option<String>)> {
        on_screen(&screen(text)).map(|hit| (hit.limit, hit.resets))
    }

    #[expect(clippy::unnecessary_wraps, reason = "what `read` gives, to compare with")]
    fn some(limit: &str, resets: Option<&str>) -> Option<(String, Option<String>)> {
        Some((limit.to_owned(), resets.map(str::to_owned)))
    }

    /// Claude Code 2.1's whole screen at its weekly limit, in a pane taller than it.
    const MENU: &str = "\
⏺ The totals round to cents now.

> Now the tests

⏺ Agent \"Write the tests\" failed

  ⎿  You've hit your weekly limit · resets Dec 18 at 2am (Europe/Prague)

────────────────────────────────────────
  What do you want to do?

  ❯ 1. Stop and wait for limit to reset
    2. Wait here, then continue automatically at Dec 18 at 2am
    3. Switch to usage credits

  Enter to confirm · Esc to cancel








";

    #[test]
    fn reads_claude_codes_limit_over_its_menu() {
        assert_eq!(read(MENU), some("weekly limit", Some("Dec 18 at 2am")));
        assert!(menu_on_screen(&screen(MENU)));
        let narrow = "\
  ⎿  You've hit your weekly
     limit · resets Dec 18 at
     2am (Europe/Prague)

  What do you want to do?

  ❯ 1. Stop and wait for limit
       to reset
    2. Wait here, then continue
       automatically at Dec 18 at
       2am
    3. Switch to usage credits

  Enter to confirm · Esc to
  cancel
  acme-web · main
";
        assert_eq!(read(narrow), some("weekly limit", Some("Dec 18 at 2am")), "wrapped, and pushed up");
    }

    #[test]
    fn reads_each_limit_claude_code_names() {
        assert_eq!(read("⎿  5-hour limit reached ∙ resets 3pm"), some("5-hour limit", Some("at 3pm")));
        assert_eq!(read("Weekly limit reached ∙ resets Mon 9am"), some("weekly limit", Some("Mon 9am")));
        assert_eq!(read("You've hit your limit · resets Dec 18"), some("usage limit", Some("Dec 18")));
        assert_eq!(read("You've hit your session limit · resets 3pm"), some("5-hour limit", Some("at 3pm")));
        assert_eq!(read("You've hit your 5-hour limit"), some("5-hour limit", None));
        assert_eq!(
            read("You've hit your Opus limit · resets Dec 18 at 2am"),
            some("Opus limit", Some("Dec 18 at 2am"))
        );
        assert_eq!(read("You've hit your org's monthly usage limit"), some("monthly limit", None));
        assert_eq!(
            read("You've hit your monthly spend limit · resets Jan 1"),
            some("monthly spend limit", Some("Jan 1"))
        );
        assert_eq!(
            read("You've reached your Fable limit for this week. Switch models?"),
            some("weekly Fable limit", None)
        );
        assert_eq!(read("Usage limit reached · continues automatically when it resets"), some("usage limit", None));
        assert_eq!(
            read("⏺ Agent \"Write the tests\" failed: You've hit your weekly limit · resets Dec 18 at 2am"),
            some("weekly limit", Some("Dec 18 at 2am")),
            "a background agent's"
        );
    }

    /// Codex 0.177's strings, its apostrophe a curly one.
    #[test]
    fn reads_codexs_limit() {
        assert_eq!(
            read(
                "■ You’ve hit your usage limit. Upgrade to Plus to continue using Codex \
                 (https://chatgpt.com/explore/plus), or try again at 3:10 PM."
            ),
            some("usage limit", Some("at 3:10 PM"))
        );
        assert_eq!(
            read("■ You’ve hit your usage limit. Try again at 3:10 PM."),
            some("usage limit", Some("at 3:10 PM"))
        );
        assert_eq!(
            read("■ You've hit your usage limit. Upgrade to Pro, or try again in 2 days."),
            some("usage limit", Some("in 2 days"))
        );
        assert_eq!(
            read(
                "■ You’ve hit your usage limit. Visit https://chatgpt.com/settings/usage to purchase more credits\n\
                 or try again at Dec 18th, 2026 2:00 AM."
            ),
            some("usage limit", Some("at Dec 18th, 2026 2:00 AM"))
        );
        assert_eq!(
            read("■ You’ve hit your usage limit. To get more access now, send a request to your admin"),
            some("usage limit", None)
        );
        assert_eq!(
            read("■ You’ve hit your usage limit for Mini. Switch to another model now, or try again at 3:10 PM."),
            some("usage limit for Mini", Some("at 3:10 PM"))
        );
    }

    /// The Antigravity CLI's strings; what it puts for the name and the time isn't in them.
    #[test]
    fn reads_antigravitys_limit() {
        assert_eq!(read("You've reached your quota limit."), some("quota limit", None));
        assert_eq!(read("You've reached your quota limit. Resets 3h 12m."), some("quota limit", Some("in 3h 12m")));
        assert_eq!(read("You've reached your weekly quota limit."), some("weekly limit", None));
        assert_eq!(
            read("You've reached your weekly quota limit. Resets in 2 days."),
            some("weekly limit", Some("in 2 days"))
        );
        assert_eq!(read("Quota limit reached"), some("quota limit", None));
        assert_eq!(read("5-hour usage limit reached"), some("5-hour limit", None));
    }

    #[test]
    fn prose_about_limits_isnt_one_reached() {
        for line in [
            "Fix the login",
            "The banner shows once you've hit your weekly limit.",
            "You've hit your weekly limit handling twice in this file",
            "You've hit your weekly limit, so the pane offers another account",
            "> You've hit your weekly limit",
            "❯ You've hit your weekly limit",
            "- \"You've hit your weekly limit\" is missed",
            "Context limit reached · /compact or /clear to continue",
            "Agent depth limit reached. Solve the task yourself.",
            "You've hit your fast limit",
            "You've hit your stride. The limit is next.",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
        let mut old = "5-hour limit reached\n".to_owned();
        old.push_str(&"⏺ Going on with the work.\n".repeat(LIMIT_LINES));
        assert_eq!(read(&old), None, "scrolled up is old news");
    }

    #[test]
    fn names_each_window() {
        for (label, said) in [
            ("Session", "5-hour limit"),
            ("Week", "weekly limit"),
            ("Fable", "weekly Fable limit"),
            ("Mini · Week", "weekly Mini limit"),
            ("Week · Gemini", "weekly Gemini limit"),
            ("Day", "daily limit"),
            ("Month", "monthly limit"),
            ("3 days", "3-day limit"),
            ("12 h", "12-hour limit"),
            ("Limit", "usage limit"),
        ] {
            assert_eq!(words(label), said);
        }
    }

    #[test]
    fn says_when_it_resets() {
        let at = |day: u32, hour: u32| {
            chrono::Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).single().expect("a time").timestamp()
        };
        let said = |to: i64| resets_words_in(&chrono::Utc, to, at(15, 10)).expect("a time");
        assert_eq!(said(at(15, 14)), "today at 14:00");
        assert_eq!(said(at(16, 2)), "tomorrow at 02:00");
        assert_eq!(said(at(18, 2)), "Friday at 02:00");
        assert_eq!(said(at(22, 2)), "22 Dec at 02:00");
        assert_eq!(
            super::said("Main", "weekly limit", Some(90), Some("Friday at 02:00")),
            "Main has used 90% of its weekly limit. It resets Friday\u{a0}at\u{a0}02:00."
        );
        assert_eq!(super::said("Main", "weekly limit", None, None), "Main hit its weekly limit.");
    }

    fn limit(label: &str, percent: f64) -> Limit {
        Limit { label: label.to_owned(), percent, resets_at: Some(NOW + 86_400) }
    }

    fn standing(agent: Agent, account: &str, name: &str, week: f64) -> Standing {
        Standing {
            agent,
            account: account.to_owned(),
            name: name.to_owned(),
            default: account == MAIN,
            ready: true,
            shares_sessions: true,
            limits: Some(vec![limit("Session", 10.), limit("Week", week)]),
            login: None,
            read_at: None,
        }
    }

    fn names(choices: &[Choice]) -> Vec<&str> {
        choices.iter().map(|choice| choice.name.as_str()).collect()
    }

    #[test]
    fn claude_carries_on_in_its_second_account_first() {
        let all = [
            standing(Agent::Claude, MAIN, "Main", 100.),
            standing(Agent::Claude, "a1", "Work", 92.),
            standing(Agent::Codex, MAIN, "Main", 20.),
        ];
        let reached = who_can(Agent::Claude, MAIN, true, &all, Why::Reached, NOW);
        assert_eq!(names(&reached), ["Work", "Codex"]);
        assert!(reached[0].same_agent && reached[0].resumes && !reached[1].same_agent && !reached[1].resumes);
        assert_eq!((reached[0].id.as_str(), reached[1].id.as_str()), ("a1", "codex/main"));
        let near = who_can(Agent::Claude, MAIN, true, &all, Why::Near, NOW);
        assert_eq!(names(&near), ["Codex"], "Work is near its own limit: no use moving there early");
        assert!(!who_can(Agent::Claude, MAIN, false, &all, Why::Reached, NOW)[0].resumes, "no session to resume");
    }

    #[test]
    fn an_account_with_the_same_login_is_no_way_on() {
        let login = |email: &str| Identity::new(None, Some(email.to_owned()));
        let mut all = [
            standing(Agent::Claude, MAIN, "Main", 100.),
            // Not read since: the same plan, whatever it says.
            standing(Agent::Claude, "a1", "Work", 10.),
            standing(Agent::Claude, "b2", "Side", 10.),
        ];
        all[0].login = login("main@example.com");
        all[1].login = login("main@example.com");
        all[2].login = login("side@example.com");
        for why in [Why::Reached, Why::Near] {
            assert_eq!(names(&who_can(Agent::Claude, MAIN, true, &all, why, NOW)), ["Side"]);
        }
    }

    #[test]
    fn tells_an_old_logins_limits_by_their_windows() {
        let old = vec![limit("Session", 10.), limit("Week", 100.)];
        let week = |resets_at| vec![Limit { resets_at: Some(resets_at), ..limit("Week", 100.) }];
        assert!(same_windows(&old, &week(NOW + 86_410)));
        assert!(!same_windows(&old, &week(NOW + 3 * 86_400)), "the new login's own");
        assert!(!same_windows(&old, &[limit("Session", 10.)]), "the 5-hour window alone doesn't tell");
    }

    #[test]
    fn codex_with_one_account_hands_over_to_another_agent() {
        let all = [
            standing(Agent::Claude, MAIN, "Main", 95.),
            standing(Agent::Claude, "a1", "Work", 30.),
            standing(Agent::Codex, MAIN, "Main", 100.),
        ];
        let choices = who_can(Agent::Codex, MAIN, true, &all, Why::Reached, NOW);
        assert_eq!(names(&choices), ["Claude Code (Work)"], "its default is nearly out, so the one with room");
        assert_eq!(choices[0].id, "claude/a1");
    }

    #[test]
    fn antigravity_alone_has_nowhere_to_go() {
        let all = [standing(Agent::Antigravity, MAIN, "Main", 100.)];
        assert_eq!(names(&who_can(Agent::Antigravity, MAIN, true, &all, Why::Reached, NOW)), [""; 0]);
    }

    #[test]
    fn antigravity_with_codex_used_up_skips_it() {
        let mut all = vec![
            standing(Agent::Antigravity, MAIN, "Main", 100.),
            standing(Agent::Codex, MAIN, "Main", 100.),
            standing(Agent::Claude, MAIN, "Main", 40.),
        ];
        let choices = |all: &[Standing]| who_can(Agent::Antigravity, MAIN, true, all, Why::Reached, NOW);
        assert_eq!(names(&choices(&all)), ["Claude Code"]);
        // Read before its window started again: what it says is over.
        all[1].limits = Some(vec![Limit { resets_at: Some(NOW - 60), ..limit("Week", 100.) }]);
        assert_eq!(names(&choices(&all)), ["Claude Code", "Codex"]);
    }

    #[test]
    fn nothing_is_left_when_all_are_out_or_logged_out() {
        let mut all = [
            standing(Agent::Claude, MAIN, "Main", 100.),
            standing(Agent::Claude, "a1", "Work", 100.),
            standing(Agent::Codex, MAIN, "Main", 10.),
        ];
        all[2].ready = false;
        assert_eq!(names(&who_can(Agent::Claude, MAIN, true, &all, Why::Reached, NOW)), [""; 0]);
        // One whose limits aren't known can take over from one that stopped, but isn't worth an early move.
        (all[2].ready, all[2].limits) = (true, None);
        assert_eq!(names(&who_can(Agent::Claude, MAIN, true, &all, Why::Reached, NOW)), ["Codex"]);
        assert_eq!(names(&who_can(Agent::Claude, MAIN, true, &all, Why::Near, NOW)), [""; 0]);
    }

    #[test]
    fn an_offer_put_away_at_90_comes_back_at_95_then_with_the_next_window() {
        let mut put_away = Marks::default();
        let at = |percent| vec![limit("Session", 20.), limit("Week", percent)];
        let found =
            |limits: &[Limit], put_away: &Marks| near(limits, "claude/main", put_away, NOW).map(|(_, mark)| mark);
        assert_eq!(found(&at(89.), &put_away), None);
        assert_eq!(found(&at(90.), &put_away), Some(90));
        put_away.set("claude/main", &at(91.)[1], 90, NOW);
        assert_eq!(found(&at(94.), &put_away), None, "in every pane on the account");
        assert_eq!(near(&at(94.), "claude/a1", &put_away, NOW).map(|(_, mark)| mark), Some(90), "another's is its own");
        assert_eq!(found(&at(95.), &put_away), Some(95));
        put_away.set("claude/main", &at(95.)[1], 95, NOW);
        assert_eq!(found(&at(99.), &put_away), None);
        let jittered = vec![Limit { resets_at: Some(NOW + 86_402), ..limit("Week", 99.) }];
        assert_eq!(found(&jittered, &put_away), None, "the same window, read a moment apart");
        let next = vec![Limit { resets_at: Some(NOW + 8 * 86_400), ..limit("Week", 90.) }];
        assert_eq!(found(&next, &put_away), Some(90), "the next window asks again");
        assert_eq!(found(&at(100.), &Marks::default()), None, "reached: that's said instead");
    }
    #[test]
    fn the_status_bar_tells_of_a_limit_near_its_end_once_at_each_mark() {
        let login = |email: &str| Identity::new(None, Some(email.to_owned()));
        let mut all = vec![
            standing(Agent::Claude, MAIN, "Main", 91.),
            standing(Agent::Claude, "a1", "Work", 0.),
            standing(Agent::Codex, MAIN, "Main", 10.),
        ];
        (all[0].login, all[1].login) = (login("main@example.com"), login("work@example.com"));
        let mut put_away = Marks::default();
        let told = nearing(&all, &put_away, NOW).expect("Main is past 90%");
        assert_eq!((told.account.as_str(), told.mark), (MAIN, 90));
        assert_eq!(nearing_title(&told.name, &told.limit), "Main is at 91% of its week");
        assert_eq!(names(&told.to), ["Work"], "its own agent's account with room; Codex can't take a session over");
        assert!(told.to[0].resumes, "the panes go on in the same conversations");
        put_away.set(&told.whose, &told.limit, told.mark, NOW);
        assert_eq!(nearing(&all, &put_away, NOW), None, "dealt with until 95%");
        all[0].limits = Some(vec![limit("Session", 10.), limit("Week", 96.)]);
        assert_eq!(nearing(&all, &put_away, NOW).map(|told| told.mark), Some(95));
        // Work holds Main's login after all: the same plan, nowhere to go, still told of.
        all[1].login = login("main@example.com");
        let alone = nearing(&all, &Marks::default(), NOW).expect("still near");
        assert_eq!((alone.account.as_str(), alone.to.len()), (MAIN, 0), "told of once, with nowhere to go");
        all[0].limits = Some(vec![limit("Week", 60.)]);
        all[1].login = login("work@example.com");
        assert_eq!(nearing(&all, &Marks::default(), NOW), None, "nothing near");
        assert_eq!(nearing_title("Work", &limit("Session", 95.)), "Work is at 95% of its 5-hour limit");
    }
}
