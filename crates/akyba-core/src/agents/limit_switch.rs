//! What becomes of a pane whose agent was stopped at work by its account's limit: whether it carries
//! on by itself in another account of the same agent, which one, and how the person is told. Only
//! the deciding; `akyba`'s workspace does it.
//!
//! What has to hold: it goes on only from a plan's own limit, confirmed by a reading taken after the
//! agent stopped, so a passing rate limit, an outage or a budget moves nothing. It goes only where
//! the same session resumes, on another login known to have room. An account that stopped isn't
//! tried again before its limit resets, so a pane visits each account at most once. And nothing the
//! agent asked, or the person was writing, is answered or lost on the way.

use std::time::Duration;

use crate::agents::Agent;
use crate::agents::limits::{self, Hit, NEAR_AT, Standing};

/// How long a reading of the plans is waited for after an agent stopped. They take a few seconds.
const READ_WITHIN: i64 = 60;
/// How old the reading of an account to go to may be, once that wait is over.
const READ_LATELY: i64 = 15 * 60;
/// How much of a limit a reading shows used when it was really reached: the last one an agent was
/// handed can be from just before.
const REACHED: f64 = 95.;
/// How long what the agent still runs in the background is waited for: its subagents stop at the
/// same limit within moments, and what's left after that (a server) may never end.
const BACKGROUND_WITHIN: i64 = 2 * 60;
/// How long an account that stopped is left alone when nobody says when its limit resets.
const UNKNOWN_RESET: i64 = 5 * 3600;

/// How long the panes that move together are gathered for, to be told of at once.
pub const GATHERED_FOR: Duration = Duration::from_secs(8);

/// The first message on the other account. Claude Code's own wait for a limit goes on the same way:
/// it has the agent pick the task up, and doesn't send the last message again.
pub const GO_ON: &str = "The last turn was cut off by a usage limit. This is the same session, now on another account. Go \
                         on from where it stopped, but check first what is already done, so nothing is done twice. \
                         Background commands have stopped.";

/// An agent that stopped at a limit, in a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub agent: Agent,
    pub account: String,
    pub hit: Hit,
    /// When, in Unix seconds.
    pub at: i64,
    /// Its session is known, so it can be resumed.
    pub session: bool,
    /// What's in the way of quitting the agent now.
    pub open: Option<Open>,
}

/// What leaving now would answer, lose or cut short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    /// A permission or a question, which is the person's to answer.
    Question,
    /// Words typed in the agent's prompt and not sent.
    Draft,
    /// Subagents or commands still running.
    Background,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Not yet: the plans are being read, or something runs or is open. Asked again soon.
    Wait(Wait),
    /// It stays where it is, and its pane offers what it always did.
    Stay(Stay),
    /// It carries on in this account (its id, its name).
    Go { account: String, name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Reading,
    For(Open),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stay {
    /// Switched off in Settings.
    Off,
    /// What stopped it isn't its plan's limit.
    NotALimit,
    /// There's no session to resume, or not one another account can.
    CantResume,
    /// No other account has room now. One may later.
    NoOne,
}

/// The accounts that stopped at a limit, each until it resets.
#[derive(Debug, Clone, Default)]
pub struct Spent(Vec<(String, i64)>);

impl Spent {
    /// `standing`'s account stopped: it isn't gone to again until its used-up limits reset.
    pub fn stopped(&mut self, standing: &Standing, now: i64) {
        self.0.retain(|(_, until)| *until > now);
        let reset = standing
            .limits
            .iter()
            .flatten()
            .filter(|limit| limit.percent >= REACHED)
            .filter_map(|limit| limit.resets_at)
            .filter(|at| *at > now)
            .max();
        self.0.push((whose(standing), reset.unwrap_or(now + UNKNOWN_RESET)));
    }

    fn holds(&self, standing: &Standing, now: i64) -> bool {
        let whose = whose(standing);
        self.0.iter().any(|(spent, until)| *spent == whose && *until > now)
    }
}

/// Whose a limit is: the login's, so two accounts with one login stop together.
fn whose(standing: &Standing) -> String {
    limits::whose(standing)
}

/// What becomes of an agent that stopped, from what's known of every account now.
#[must_use]
pub fn decide(on: bool, stop: &Stop, all: &[Standing], spent: &Spent, now: i64) -> Decision {
    if !on {
        return Decision::Stay(Stay::Off);
    }
    if !stop.hit.plan {
        return Decision::Stay(Stay::NotALimit);
    }
    let from = all.iter().find(|one| one.agent == stop.agent && one.account == stop.account);
    let Some((from, login)) =
        from.filter(|from| stop.session && from.shares_sessions).and_then(|from| Some((from, from.login.as_ref()?)))
    else {
        return Decision::Stay(Stay::CantResume);
    };
    // Its own login: one whose login isn't known may be the same plan.
    let others: Vec<&Standing> = all
        .iter()
        .filter(|one| one.agent == stop.agent && one.account != stop.account && one.ready && one.shares_sessions)
        .filter(|one| one.login.as_ref().is_some_and(|other| !other.same_login(login)) && !spent.holds(one, now))
        .collect();
    if others.is_empty() {
        return Decision::Stay(Stay::NoOne);
    }
    let reading = now - stop.at < READ_WITHIN;
    let since = |one: &Standing| one.read_at.is_some_and(|at| at >= stop.at);
    if reading && !(since(from) && others.iter().all(|one| since(one))) {
        return Decision::Wait(Wait::Reading);
    }
    if !reached(stop, from, since(from), now) {
        return Decision::Stay(Stay::NotALimit);
    }
    let roomy = others
        .into_iter()
        .filter(|one| one.read_at.is_some_and(|at| now - at < READ_LATELY))
        .filter_map(|one| Some((one, limits::most_used(one.limits.as_deref()?, now))))
        .filter(|(_, used)| *used < f64::from(NEAR_AT[0]))
        // The first of equals: the order Settings lists them in.
        .min_by(|(_, one), (_, other)| one.total_cmp(other));
    let Some((to, _)) = roomy else { return Decision::Stay(Stay::NoOne) };
    match stop.open {
        Some(Open::Background) if now - stop.at >= BACKGROUND_WITHIN => {}
        Some(open) => return Decision::Wait(Wait::For(open)),
        None => {}
    }
    Decision::Go { account: to.account.clone(), name: to.name.clone() }
}

/// Whether the account really is at its limit. A reading taken since decides; without one, only an
/// agent that named the time its limit resets is believed.
fn reached(stop: &Stop, from: &Standing, read_since: bool, now: i64) -> bool {
    match from.limits.as_deref() {
        Some(limits) if read_since => limits::most_used(limits, now) >= REACHED,
        _ => stop.hit.resets.as_ref().is_some_and(|said| said.contains(|c: char| c.is_ascii_digit())),
    }
}

/// The limit a failed turn's hook says it stopped at (Claude Code's `StopFailure`): its kind of
/// error and the words it shows. Only its rate limits can be one.
#[must_use]
pub fn from_failure(error: &str, words: &str) -> Option<Hit> {
    (error == "rate_limit").then(|| limits::on_screen(&[words.replace('\n', " ")])).flatten()
}

/// Whether an agent's prompt holds words that weren't sent, from what's written to its terminal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Draft(bool);

impl Draft {
    #[must_use]
    pub fn is_there(self) -> bool {
        self.0
    }

    /// Return sends the words and Control-C or Control-U clears them; keys that only move (and what
    /// the terminal itself answers) begin with Escape and change nothing.
    pub fn written(&mut self, written: &[u8]) {
        const PASTED: &[u8] = b"\x1b[200~";
        self.0 = match written {
            [0x03 | 0x15] => false,
            _ if written.starts_with(PASTED) => true,
            [] | [0x1b, ..] => self.0,
            [.., b'\r'] => false,
            [first, ..] => self.0 || *first >= b' ' && *first != 0x7f,
        };
    }
}

/// Whether the program in front of a pane may be quit for its agent to go on elsewhere: not one that
/// only leads to where the agent runs, which would stay there, nor a shell.
#[must_use]
pub fn may_quit(program: &str) -> bool {
    const LEADS_ELSEWHERE: [&str; 7] = ["ssh", "mosh-client", "tmux", "screen", "zellij", "docker", "podman"];
    const SHELLS: [&str; 5] = ["zsh", "bash", "fish", "sh", "login"];
    let name = program.trim_start_matches('-');
    !LEADS_ELSEWHERE.contains(&name) && !SHELLS.contains(&name)
}

/// What a pane says while it can't be moved yet: the plans are being read, or `background` work ends.
#[must_use]
pub fn looking(from: &str, limit: &str, background: bool) -> String {
    let what = if background {
        "It goes on in another account when its background work ends."
    } else {
        "Looking for another account…"
    };
    format!("{from} hit its {limit}. {what}")
}

/// A pane that moved to another account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The account that ran out, by name.
    pub from: String,
    /// Its limit, in words ("weekly limit").
    pub limit: String,
    /// The account it goes on in, by name.
    pub to: String,
    /// How much of the limit was used, when it moved before reaching it (picked in the status bar's
    /// card); none when the limit stopped it.
    pub used: Option<u8>,
}

impl Moved {
    /// What its pane says, on the way and then until it's been seen.
    #[must_use]
    pub fn says(&self, there: bool) -> String {
        let Self { from, limit, to, used } = self;
        let what = match used {
            Some(used) => format!("{from} is at {used}% of its {limit}"),
            None => format!("{from} hit its {limit}"),
        };
        if there { format!("{what}. Continued in {to}.") } else { format!("{what}. Continuing in {to}…") }
    }

    /// The same for a phone, in the two fields it puts together itself: "Main" and "weekly limit.
    /// Continued in Work", which it reads out as "Main hit its weekly limit. Continued in Work."
    #[must_use]
    pub fn for_phone(&self) -> (String, String) {
        (self.from.clone(), format!("{}. Continued in {}", self.limit, self.to))
    }
}

/// The one notification for the panes that moved together, each with its name: its title and words.
#[must_use]
pub fn told(moved: &[(String, Moved)]) -> Option<(String, String)> {
    let (pane, first) = moved.first()?;
    let alike = moved.iter().all(|(_, one)| (&one.from, &one.limit) == (&first.from, &first.limit));
    let title = if alike {
        format!("{} hit its {}", first.from, first.limit)
    } else {
        "Several accounts hit their limits".to_owned()
    };
    if moved.len() == 1 {
        return Some((title, format!("{pane} continues in {}.", first.to)));
    }
    let mut places: Vec<(&str, usize)> = Vec::new();
    for (_, one) in moved {
        match places.iter_mut().find(|(to, _)| *to == one.to) {
            Some((_, count)) => *count += 1,
            None => places.push((&one.to, 1)),
        }
    }
    let words: Vec<String> = places
        .iter()
        .enumerate()
        .map(|(index, (to, count))| match (index, count) {
            (0, 1) => format!("1 agent continues in {to}"),
            (0, _) => format!("{count} agents continue in {to}"),
            _ => format!("{count} in {to}"),
        })
        .collect();
    Some((title, format!("{}.", words.join(", "))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::accounts::MAIN;
    use crate::agents::usage::Limit;
    use crate::machines::identity::Identity;

    const NOW: i64 = 1_797_000_000;
    const DAY: i64 = 86_400;

    fn limit(label: &str, percent: f64) -> Limit {
        Limit { label: label.to_owned(), percent, resets_at: Some(NOW + DAY) }
    }

    /// An account with a login of its own, read just now.
    fn account(id: &str, name: &str, week: f64) -> Standing {
        Standing {
            agent: Agent::Claude,
            account: id.to_owned(),
            name: name.to_owned(),
            default: id == MAIN,
            ready: true,
            shares_sessions: true,
            limits: Some(vec![limit("Session", 10.), limit("Week", week)]),
            login: Identity::new(None, Some(format!("{id}@example.com"))),
            read_at: Some(NOW),
        }
    }

    fn hit(words: &str) -> Hit {
        limits::on_screen(&[words.to_owned()]).expect("a limit")
    }

    fn stop(account: &str) -> Stop {
        Stop {
            agent: Agent::Claude,
            account: account.to_owned(),
            hit: hit("You've hit your weekly limit · resets Dec 18 at 2am"),
            at: NOW - 3,
            session: true,
            open: None,
        }
    }

    fn go(account: &str, name: &str) -> Decision {
        Decision::Go { account: account.to_owned(), name: name.to_owned() }
    }

    fn at(stop: &Stop, all: &[Standing], now: i64) -> Decision {
        decide(true, stop, all, &Spent::default(), now)
    }

    #[test]
    fn goes_to_the_account_with_the_most_room() {
        let all = [account(MAIN, "Main", 100.), account("a1", "Work", 60.), account("b2", "Side", 20.)];
        assert_eq!(at(&stop(MAIN), &all, NOW), go("b2", "Side"));
        let equal = [account(MAIN, "Main", 100.), account("a1", "Work", 20.), account("b2", "Side", 20.)];
        assert_eq!(at(&stop(MAIN), &equal, NOW), go("a1", "Work"), "as Settings lists them");
        assert_eq!(decide(false, &stop(MAIN), &all, &Spent::default(), NOW), Decision::Stay(Stay::Off));
    }

    #[test]
    fn one_at_90_or_with_nothing_known_isnt_gone_to() {
        let near = [account(MAIN, "Main", 100.), account("a1", "Work", 90.)];
        assert_eq!(at(&stop(MAIN), &near, NOW), Decision::Stay(Stay::NoOne));
        let mut unknown = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        unknown[1].limits = None;
        assert_eq!(at(&stop(MAIN), &unknown, NOW), Decision::Stay(Stay::NoOne), "an API key has no plan to see");
        unknown[1] = Standing { ready: false, ..account("a1", "Work", 10.) };
        assert_eq!(at(&stop(MAIN), &unknown, NOW), Decision::Stay(Stay::NoOne), "logged out");
        let codex = Standing { agent: Agent::Codex, ..account("a1", "Codex", 10.) };
        assert_eq!(
            at(&stop(MAIN), &[account(MAIN, "Main", 100.), codex], NOW),
            Decision::Stay(Stay::NoOne),
            "another agent is a new conversation: that stays a question"
        );
    }

    #[test]
    fn two_accounts_with_one_login_are_one_plan() {
        let mut all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        let main = all[0].login.clone();
        all[1].login = main;
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Stay(Stay::NoOne));
        all[1].login = None;
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Stay(Stay::NoOne), "not known to be another");
        // Two others that share a login: when one stops, so has the other.
        let mut three = [account(MAIN, "Main", 10.), account("a1", "Work", 100.), account("b2", "Side", 10.)];
        let work = three[1].login.clone();
        three[2].login = work;
        let mut spent = Spent::default();
        spent.stopped(&three[1], NOW);
        three[0].limits = Some(vec![limit("Week", 100.)]);
        assert_eq!(decide(true, &stop(MAIN), &three, &spent, NOW), Decision::Stay(Stay::NoOne));
    }

    #[test]
    fn only_where_the_session_resumes() {
        let mut all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        assert_eq!(at(&Stop { session: false, ..stop(MAIN) }, &all, NOW), Decision::Stay(Stay::CantResume));
        all[1].shares_sessions = false;
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Stay(Stay::NoOne));
        all[0].shares_sessions = false;
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Stay(Stay::CantResume));
        let antigravity = Standing { agent: Agent::Antigravity, ..account(MAIN, "Main", 100.) };
        let stopped = Stop { agent: Agent::Antigravity, ..stop(MAIN) };
        assert_eq!(at(&stopped, &[antigravity], NOW), Decision::Stay(Stay::NoOne), "it has one account");
    }

    #[test]
    fn waits_for_a_reading_taken_since_it_stopped() {
        let mut all = [account(MAIN, "Main", 82.), account("a1", "Work", 10.)];
        all[0].read_at = Some(NOW - 300);
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Wait(Wait::Reading), "82% is from before");
        all[0] = account(MAIN, "Main", 100.);
        all[1].read_at = Some(NOW - 300);
        assert_eq!(at(&stop(MAIN), &all, NOW), Decision::Wait(Wait::Reading), "Work may have filled up since");
        assert_eq!(
            at(&stop(MAIN), &all, NOW + READ_WITHIN),
            go("a1", "Work"),
            "it didn't answer; five minutes is recent"
        );
        all[1].read_at = Some(NOW - 3600);
        assert_eq!(at(&stop(MAIN), &all, NOW + READ_WITHIN), Decision::Stay(Stay::NoOne), "an hour isn't");
    }

    #[test]
    fn without_a_reading_only_an_agent_that_says_when_it_resets_is_believed() {
        let mut all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        (all[0].limits, all[0].read_at) = (None, None);
        assert_eq!(at(&stop(MAIN), &all, NOW + READ_WITHIN), go("a1", "Work"));
        let vague = Stop { hit: hit("■ You’ve hit your usage limit. Try again later."), ..stop(MAIN) };
        assert_eq!(at(&vague, &all, NOW + READ_WITHIN), Decision::Stay(Stay::NotALimit));
    }

    #[test]
    fn what_only_looks_like_a_limit_moves_nothing() {
        // Claude Code's words for what passes by itself, and for what isn't a plan's.
        for (error, words) in [
            ("rate_limit", "API Error: Rate limit reached"),
            ("rate_limit", "API Error: Server is temporarily limiting requests (not your usage limit)"),
            ("rate_limit", "API Error: Request rejected (429) · this may be a temporary capacity issue."),
            ("server_error", "API Error: Repeated 529 Overloaded errors"),
            ("billing_error", "Credit balance is too low"),
            ("rate_limit", "spend limit reached · resets Dec 1"),
            ("rate_limit", "API Error: Usage credits required for 1M context"),
            ("server_error", "You've hit your weekly limit · resets 2am"),
        ] {
            assert_eq!(from_failure(error, words), None, "{words}");
        }
        // A budget somebody set is a limit to speak of, not one to get around.
        let all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        for words in [
            "You've hit your monthly spend limit · your session limit resets 3:45pm",
            "You've hit your org's monthly spend limit",
            "You've hit your individual usage limit · ask your admin for a higher limit",
        ] {
            let stopped = Stop { hit: hit(words), ..stop(MAIN) };
            assert_eq!(at(&stopped, &all, NOW), Decision::Stay(Stay::NotALimit), "{words}");
        }
        // It says so, but its plan has room: something else is wrong.
        let roomy = [account(MAIN, "Main", 40.), account("a1", "Work", 10.)];
        assert_eq!(at(&stop(MAIN), &roomy, NOW), Decision::Stay(Stay::NotALimit));
        assert!(
            from_failure("rate_limit", "You've hit your session limit · resets 3:45pm").is_some_and(|hit| hit.plan)
        );
    }

    #[test]
    fn panes_that_stop_together_go_together_and_never_round_in_a_circle() {
        let mut all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.), account("b2", "Side", 30.)];
        let mut spent = Spent::default();
        // Three panes in the same second: the first's going changes nothing for the others.
        for _ in 0..3 {
            assert_eq!(decide(true, &stop(MAIN), &all, &spent, NOW), go("a1", "Work"));
            spent.stopped(&all[0], NOW);
        }
        // Work runs out right after; Main's reading is wrong now, and it isn't gone back to.
        all[0].limits = Some(vec![limit("Week", 5.)]);
        all[1].limits = Some(vec![limit("Week", 100.)]);
        assert_eq!(decide(true, &stop("a1"), &all, &spent, NOW), go("b2", "Side"));
        spent.stopped(&all[1], NOW);
        all[2].limits = Some(vec![limit("Week", 100.)]);
        assert_eq!(decide(true, &stop("b2"), &all, &spent, NOW), Decision::Stay(Stay::NoOne), "every one was tried");
        spent.stopped(&all[2], NOW);
        // Main's week starts again: it's one to go to.
        let later = NOW + DAY + 1;
        let fresh = |id: &str, name: &str, week: f64| Standing {
            limits: Some(vec![Limit { resets_at: Some(later + DAY), ..limit("Week", week) }]),
            read_at: Some(later),
            ..account(id, name, 0.)
        };
        let next = [fresh(MAIN, "Main", 0.), fresh("b2", "Side", 100.)];
        assert_eq!(decide(true, &Stop { at: later, ..stop("b2") }, &next, &spent, later), go(MAIN, "Main"));
    }

    #[test]
    fn an_account_nobody_says_the_reset_of_is_left_alone_for_hours() {
        let mut main = account(MAIN, "Main", 10.);
        main.limits = None;
        let mut spent = Spent::default();
        spent.stopped(&main, NOW);
        assert!(spent.holds(&main, NOW + UNKNOWN_RESET - 1));
        assert!(!spent.holds(&main, NOW + UNKNOWN_RESET));
    }

    #[test]
    fn nothing_open_is_answered_or_lost() {
        let all = [account(MAIN, "Main", 100.), account("a1", "Work", 10.)];
        let with = |open| Stop { open: Some(open), ..stop(MAIN) };
        for open in [Open::Question, Open::Draft] {
            assert_eq!(at(&with(open), &all, NOW), Decision::Wait(Wait::For(open)));
            let mut later = all.clone();
            for one in &mut later {
                one.read_at = Some(NOW + 600);
            }
            assert_eq!(at(&with(open), &later, NOW + 600), Decision::Wait(Wait::For(open)), "however long it takes");
        }
        assert_eq!(at(&with(Open::Background), &all, NOW), Decision::Wait(Wait::For(Open::Background)));
        assert_eq!(at(&with(Open::Background), &all, NOW + BACKGROUND_WITHIN), go("a1", "Work"), "a server never ends");
    }

    #[test]
    fn knows_words_left_in_the_prompt() {
        let typed = |keys: &[&[u8]]| {
            let mut draft = Draft::default();
            for key in keys {
                draft.written(key);
            }
            draft.is_there()
        };
        assert!(!typed(&[]));
        assert!(typed(&[b"f", b"i", b"x"]));
        assert!(!typed(&[b"f", b"i", b"x", b"\r"]), "sent");
        assert!(!typed(&[b"fix it\r"]), "as Akyba types a command");
        assert!(!typed(&[b"f", b"\x03"]) && !typed(&[b"f", b"\x15"]), "cleared");
        assert!(typed(&[b"\x1b[200~line one\rline two\r\x1b[201~"]), "pasted, not sent");
        assert!(!typed(&[b"\x1b[A", b"\x1b[<0;3;4M", b"\x1b[I", b"\t"]), "arrows, the mouse, focus");
        assert!(typed(&[b"f", b"\x1b\r"]), "a new line in it");
        assert!(typed(&["ě".as_bytes()]));
    }

    #[test]
    fn quits_agents_and_not_what_leads_to_them() {
        assert!(may_quit("claude") && may_quit("codex") && may_quit("node"));
        assert!(!may_quit("ssh") && !may_quit("tmux") && !may_quit("-zsh"));
    }

    #[test]
    fn one_notification_tells_of_them_all() {
        let moved = |pane: &str, from: &str, to: &str| {
            let moved =
                Moved { from: from.to_owned(), limit: "weekly limit".to_owned(), to: to.to_owned(), used: None };
            (pane.to_owned(), moved)
        };
        let said = |all: &[(String, Moved)]| told(all).expect("something moved");
        assert_eq!(
            said(&[moved("fix-login", "Main", "Work")]),
            ("Main hit its weekly limit".to_owned(), "fix-login continues in Work.".to_owned())
        );
        let three = [moved("a", "Main", "Work"), moved("b", "Main", "Work"), moved("c", "Main", "Side")];
        assert_eq!(said(&three[..2]).1, "2 agents continue in Work.");
        assert_eq!(said(&three).1, "2 agents continue in Work, 1 in Side.");
        assert_eq!(
            said(&[moved("a", "Main", "Work"), moved("b", "Team", "Own")]),
            ("Several accounts hit their limits".to_owned(), "1 agent continues in Work, 1 in Own.".to_owned())
        );
        assert_eq!(told(&[]), None);
        assert_eq!(looking("Main", "weekly limit", false), "Main hit its weekly limit. Looking for another account…");
        assert_eq!(
            looking("Main", "weekly limit", true),
            "Main hit its weekly limit. It goes on in another account when its background work ends."
        );
        let one = moved("a", "Main", "Work").1;
        assert_eq!(one.says(false), "Main hit its weekly limit. Continuing in Work…");
        assert_eq!(one.says(true), "Main hit its weekly limit. Continued in Work.");
        let (from, limit) = one.for_phone();
        assert_eq!(format!("{from} hit its {limit}."), one.says(true), "as the phone puts it together");
        let early = Moved { used: Some(91), ..one };
        assert_eq!(early.says(true), "Main is at 91% of its weekly limit. Continued in Work.");
    }
}
