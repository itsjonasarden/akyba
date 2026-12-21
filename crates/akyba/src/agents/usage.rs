//! The plans' usage, read for the whole app and shown in every window's status bar:
//! Claude's (`/usage`: the session, the week, a model's week) and Codex's (every window its plan
//! has), each asked of its agent. Read every few minutes and soon after an agent finishes a turn;
//! each hidden when its agent has no plan limits to report or can't be asked.
//!
//! Claude's come first from what Claude Code hands Akyba's status line, which costs nothing:
//! asking Claude Code is a request to Anthropic's usage endpoint, which refuses one asked too often
//! (and Claude Code then doesn't ask again for some twenty minutes).

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use akyba_core::agents::Agent;
use akyba_core::agents::limits::{self, Marks};
use akyba_core::agents::usage::{self, Limit};
use akyba_core::phone::protocol::AccountRow;
use akyba_design::space;
use gpui_kit::{
    App, AppContext as _, Global, Hsla, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    div, px,
};

use crate::theme::TypeScale as _;
use crate::theme::len;
use akyba_design::text;
use akyba_design::tone;

/// How often the usage is read while nothing happens.
const EVERY: Duration = Duration::from_mins(5);
/// The least time between two reads, however many turns end.
const AT_MOST_EVERY: Duration = Duration::from_secs(60);
/// The least time between two questions to Claude Code, unless asked by hand.
const ASK_CLAUDE_EVERY: Duration = Duration::from_mins(10);
/// The least time between two readings for agents that stopped at a limit.
const ASK_AT_LIMIT_EVERY: Duration = Duration::from_secs(25);

#[derive(Default)]
pub struct Usage {
    /// Claude's plan.
    pub limits: Option<Vec<Limit>>,
    /// Codex's plan.
    pub codex: Option<Vec<Limit>>,
    /// Antigravity's plan.
    pub antigravity: Option<Vec<Limit>>,
    /// The plans of the accounts added in Akyba (Settings → Agents), by agent and account id: the
    /// main ones are above.
    pub accounts: std::collections::HashMap<(Agent, String), Option<Vec<Limit>>>,
    /// The limits of logins an account no longer has: a session still open on one may hand them
    /// on through its status line, and they're not the new login's.
    old: std::collections::HashMap<(Agent, String), Vec<Limit>>,
    /// Counts the logins that changed: a reading begun before one is of the old login.
    logins: u64,
    read_at: Option<Instant>,
    /// When each account's limits were read, in Unix seconds, as that reading began.
    read: std::collections::HashMap<(Agent, String), i64>,
    /// When the plans were last read for an agent that stopped at a limit.
    asked_at_limit: Option<Instant>,
    /// When Claude Code was last asked, rather than its status line read.
    asked_claude_at: Option<Instant>,
    reading: bool,
    /// The warnings given, each for its limit's current window.
    warned: Marks,
    /// The panes' offers put away before a limit was reached (Not now), kept across launches.
    put_away: Marks,
}

/// Where the offers put away are kept.
fn put_away_file() -> Option<std::path::PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("limits-put-away.json"))
}

/// The offers put away, for every pane.
pub fn put_away(cx: &App) -> Option<&Marks> {
    cx.try_global::<Usage>().map(|usage| &usage.put_away)
}

/// Puts the offer for `limit` away at `mark`, in every pane on `whose` account.
pub fn put_away_at(whose: &str, limit: &Limit, mark: u8, cx: &mut App) {
    if !cx.has_global::<Usage>() {
        return;
    }
    let usage = cx.global_mut::<Usage>();
    usage.put_away.set(whose, limit, mark, unix_now());
    let kept = serde_json::to_string(&usage.put_away);
    cx.background_spawn(async move {
        if let (Ok(kept), Some(file)) = (kept, put_away_file()) {
            let _ = std::fs::write(file, kept);
        }
    })
    .detach();
    cx.refresh_windows();
}

/// When `agent`'s account `id` was last read, in Unix seconds.
pub fn read_at(agent: Agent, id: &str, cx: &App) -> Option<i64> {
    cx.try_global::<Usage>()?.read.get(&(agent, id.to_owned())).copied()
}

/// Reads every plan anew for an agent that stopped at a limit at `since` (Unix seconds), of the
/// agents themselves: what a status line was handed is from before. Asked for as long as one waits
/// for the answer, so once for each stop, and again only after a while without one.
pub fn read_at_limit(since: i64, cx: &mut App) {
    let asked = cx.try_global::<Usage>().and_then(|usage| usage.asked_at_limit);
    let waits = |at: Instant| at.elapsed() < ASK_AT_LIMIT_EVERY.min(Duration::from_secs(since_seconds(since)));
    if asked.is_some_and(waits) || cx.try_global::<Usage>().is_none_or(|usage| usage.reading) {
        return;
    }
    cx.global_mut::<Usage>().asked_at_limit = Some(Instant::now());
    read(true, true, cx);
}

fn since_seconds(at: i64) -> u64 {
    u64::try_from(unix_now() - at).unwrap_or(0)
}

/// The 5-hour window's start, from the session limit's reset: what agents' own use is measured
/// against.
pub fn window_start(cx: &App) -> i64 {
    let resets = cx
        .try_global::<Usage>()
        .and_then(|usage| usage.limits.as_ref())
        .and_then(|limits| limits.iter().find(|limit| limit.label == "Session"))
        .and_then(|limit| limit.resets_at);
    resets.map_or_else(|| unix_now() - 5 * 3600, |resets| resets - 5 * 3600)
}

/// The session limit's use, 0–100, when the plan has one.
pub fn session_percent(cx: &App) -> Option<f64> {
    cx.try_global::<Usage>()?.limits.as_ref()?.iter().find(|limit| limit.label == "Session").map(|limit| limit.percent)
}

/// A notification when a limit passes 90% or 95% of its window, once each per window. With
/// several accounts, it says whose: "90% of your Codex Work weekly limit used"; and who could
/// carry on, when somebody can.
fn warn(settings: &crate::settings::Settings, cx: &mut App) {
    let now = unix_now();
    let standings = crate::agents::limits::standings(settings, cx);
    for standing in &standings {
        let agent = standing.agent;
        let agent_name = if agent == Agent::Claude { String::new() } else { format!("{} ", agent.name()) };
        let account = crate::agents::accounts::shown_name(agent, &standing.account, settings)
            .map(|name| format!("{name} "))
            .unwrap_or_default();
        let whose = crate::agents::limits::whose(agent, &standing.account, cx);
        let next = limits::who_can(agent, &standing.account, false, &standings, limits::Why::Near, now);
        let next = next.first().map(|next| format!(" You can continue in {}.", next.name)).unwrap_or_default();
        for limit in standing.limits.iter().flatten() {
            if limit.resets_at.is_some_and(|at| at <= now) {
                continue;
            }
            let Some(mark) = limits::mark(limit.percent) else { continue };
            let usage = cx.global_mut::<Usage>();
            if usage.warned.of(&whose, limit) >= mark {
                continue;
            }
            usage.warned.set(&whose, limit, mark, now);
            let which = limits::words(&limit.label);
            let resets = limit
                .resets_at
                .and_then(|at| limits::resets_words(at, now))
                .map(|at| format!(" It resets {at}."))
                .unwrap_or_default();
            let title = format!("{mark}% of your {agent_name}{account}{which} used");
            let body = format!("Agents slow down or stop when it runs out.{resets}{next}");
            crate::shell::notify::post(&format!("limit-{whose}-{}", limit.label), &title, &body, false);
        }
    }
}

impl Global for Usage {}

/// Starts reading the usage, once for the app. Automated runs show made-up numbers when asked
/// (`AKYBA_FAKE_USAGE`), and read the real ones only when asked to (`AKYBA_USAGE_LIVE`).
pub fn start(cx: &mut App) {
    let put_away = put_away_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|kept| serde_json::from_str(&kept).ok())
        .unwrap_or_default();
    cx.set_global(Usage { put_away, ..Usage::default() });
    if std::env::var_os("AKYBA_PLANS").is_some() {
        return refresh(true, cx);
    }
    let live = std::env::var_os("AKYBA_USAGE_LIVE").is_some();
    if (crate::spike::is_automated() && !live) || std::env::var_os("AKYBA_FAKE_USAGE").is_some() {
        if std::env::var_os("AKYBA_FAKE_USAGE").is_some() {
            cx.global_mut::<Usage>().limits = Some(made_up());
            if std::env::var_os("AKYBA_AGENTS").is_some_and(|agents| agents.to_string_lossy().contains("codex")) {
                let now = unix_now();
                cx.global_mut::<Usage>().codex =
                    Some(vec![Limit { label: "Week".to_owned(), percent: 23., resets_at: Some(now + 5 * 86_400) }]);
            }
            if std::env::var_os("AKYBA_AGENTS").is_some_and(|agents| agents.to_string_lossy().contains("agy")) {
                let now = unix_now();
                cx.global_mut::<Usage>().antigravity =
                    Some(vec![Limit { label: "Week".to_owned(), percent: 84., resets_at: Some(now + 6 * 86_400) }]);
            }
            // Accounts added in the spike's settings: the first nearly at its 5-hour limit.
            let now = unix_now();
            for (index, (agent, id, _)) in added_accounts().into_iter().enumerate() {
                let (session, week) = if index == 0 { (86., 72.) } else { (18., 9.) };
                let limits = match agent {
                    Agent::Claude => vec![
                        Limit { label: "Session".to_owned(), percent: session, resets_at: Some(now + 3600 + 1200) },
                        Limit { label: "Week".to_owned(), percent: week, resets_at: Some(now + 2 * 86_400) },
                    ],
                    _ => vec![Limit { label: "Week".to_owned(), percent: week, resets_at: Some(now + 3 * 86_400) }],
                };
                cx.global_mut::<Usage>().accounts.insert((agent, id), Some(limits));
            }
        }
        return;
    }
    cx.spawn(async move |cx| {
        // The login shell's PATH (where `claude` lives) is read as Akyba starts.
        cx.background_executor().timer(Duration::from_secs(3)).await;
        loop {
            cx.update(|cx| refresh(false, cx));
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// An added account, by its agent and id.
type Account = (Agent, String);

/// What an account's plan said, when it was asked this time: its limits, or `None` when it has none
/// to show, and when that was.
type Asked = Option<(Option<Vec<Limit>>, i64)>;

/// The accounts added for agents with plans to read, with their folders.
fn added_accounts() -> Vec<(Agent, String, std::path::PathBuf)> {
    let settings = crate::settings::load();
    settings
        .accounts
        .iter()
        .filter_map(|account| {
            let folder = crate::agents::accounts::folder(account.agent, &account.id, &settings)?;
            Some((account.agent, account.id.clone(), folder))
        })
        .collect()
}

/// Reads the usage again: `now` when asked by hand, else not within a minute of the last read.
pub fn refresh(now: bool, cx: &mut App) {
    read(now, false, cx);
}

/// As `refresh`; `directly` asks each agent, whatever a status line was handed a moment ago.
fn read(now: bool, directly: bool, cx: &mut App) {
    if let Some(plans) = std::env::var_os("AKYBA_PLANS").filter(|_| crate::spike::is_automated()) {
        return read_stand_in(&std::path::PathBuf::from(plans), cx);
    }
    let Some(usage) = cx.try_global::<Usage>() else { return };
    let recent = usage.read_at.is_some_and(|at| at.elapsed() < AT_MOST_EVERY);
    if usage.reading || (recent && !now) || std::env::var_os("AKYBA_FAKE_USAGE").is_some() {
        return;
    }
    let may_ask_claude = now || usage.asked_claude_at.is_none_or(|at| at.elapsed() >= ASK_CLAUDE_EVERY);
    let (old, logins, began) = (usage.old.clone(), usage.logins, unix_now());
    cx.global_mut::<Usage>().reading = true;
    let path = crate::editor::lsp::login_path();
    let added = added_accounts();
    cx.spawn(async move |cx| {
        let ((claude, asked, (codex, antigravity)), others) = cx
            .background_spawn(async move {
                // Only what Codex and Antigravity say now: a figure from an old session would be out
                // of date.
                let codex = (
                    akyba_core::agents::codex_usage::read(&path, None),
                    akyba_core::agents::antigravity_usage::read(&path),
                );
                let now = u64::try_from(began).unwrap_or(0);
                // What a status line was handed, unless by a session on a login the account left.
                let handed = |id: &str, folder: Option<&std::path::Path>| {
                    let old = old.get(&(Agent::Claude, id.to_owned()));
                    crate::agents::status_line::recent_plan_limits(folder, now)
                        .filter(|(handed, _)| old.is_none_or(|old| !limits::same_windows(old, handed)))
                        .map(|(limits, at)| (Some(limits), at))
                };
                // Each account is asked with its own folder, and Claude only as often as that: its
                // usage endpoint refuses questions asked too often. Not asked: what it said a few
                // minutes ago stands until the next question.
                let claude = |id: &str, folder: Option<&std::path::Path>| -> (Asked, bool) {
                    if directly {
                        let answer = usage::read(&path, folder).map(|limits| (Some(limits), began));
                        return (answer.or_else(|| handed(id, folder)), true);
                    }
                    match handed(id, folder) {
                        Some(handed) => (Some(handed), false),
                        None if may_ask_claude => (Some((usage::read(&path, folder), began)), true),
                        None => (None, false),
                    }
                };
                let (main, asked) = claude(akyba_core::agents::accounts::MAIN, None);
                let others: Vec<(Account, Asked)> = added
                    .into_iter()
                    .map(|(agent, id, folder)| {
                        let limits = match agent {
                            Agent::Claude => claude(&id, Some(&folder)).0,
                            Agent::Codex => Some((akyba_core::agents::codex_usage::read(&path, Some(&folder)), began)),
                            Agent::Antigravity => None,
                        };
                        ((agent, id), limits)
                    })
                    .collect();
                let main = (main, asked, codex);
                (main, others)
            })
            .await;
        cx.update(|cx| {
            let usage = cx.global_mut::<Usage>();
            usage.reading = false;
            if usage.logins != logins {
                // Some of it is of a login that has gone since: all of it is read again.
                return refresh(true, cx);
            }
            usage.read_at = Some(Instant::now());
            if asked {
                usage.asked_claude_at = Some(Instant::now());
            }
            let main = |agent| (agent, akyba_core::agents::accounts::MAIN.to_owned());
            if let Some((limits, at)) = claude {
                usage.limits =
                    limits.map(|limits| usage::merged(usage.limits.as_deref().unwrap_or_default(), &limits, began));
                usage.read.insert(main(Agent::Claude), at);
            }
            usage.read.insert(main(Agent::Codex), began);
            usage.codex = codex;
            usage.antigravity = antigravity;
            let settings = crate::settings::load();
            // Accounts removed since go; those not asked this time keep what they said.
            usage.accounts.retain(|(agent, id), _| crate::agents::accounts::find(*agent, id, &settings).is_some());
            for (account, limits) in others {
                if let Some((limits, at)) = limits {
                    usage.read.insert(account.clone(), at);
                    // Claude's readings come from many sessions in no order: see `usage::merged`.
                    let limits = match account.0 {
                        Agent::Claude => limits.map(|limits| {
                            let before = usage.accounts.get(&account).cloned().flatten().unwrap_or_default();
                            usage::merged(&before, &limits, began)
                        }),
                        _ => limits,
                    };
                    usage.accounts.insert(account, limits);
                }
            }
            warn(&settings, cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// A spike's plans, from a file its stand-in agents change (`AKYBA_PLANS=plans.json`): each
/// account's limits by its agent and id (`{"claude/main": [{"label": "Week", "percent": 100}]}`).
fn read_stand_in(plans: &std::path::Path, cx: &mut App) {
    let read = std::fs::read_to_string(plans).ok();
    let plans: std::collections::HashMap<String, Vec<Limit>> =
        read.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let usage = cx.global_mut::<Usage>();
    for (key, limits) in plans {
        let Some((program, id)) = key.split_once('/') else { continue };
        let Some(agent) = Agent::of_program(program) else { continue };
        usage.read.insert((agent, id.to_owned()), unix_now());
        match (agent, id) {
            (Agent::Claude, akyba_core::agents::accounts::MAIN) => usage.limits = Some(limits),
            (Agent::Codex, akyba_core::agents::accounts::MAIN) => usage.codex = Some(limits),
            _ => {
                usage.accounts.insert((agent, id.to_owned()), Some(limits));
            }
        }
    }
    cx.refresh_windows();
}

/// The demo's numbers.
fn made_up() -> Vec<Limit> {
    let now = unix_now();
    vec![
        Limit { label: "Session".to_owned(), percent: 34., resets_at: Some(now + 2 * 3600 + 900) },
        Limit { label: "Week".to_owned(), percent: 61., resets_at: Some(now + 4 * 86_400) },
        Limit { label: "Fable".to_owned(), percent: 12., resets_at: Some(now + 4 * 86_400) },
    ]
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0))
}

/// The card's ink at `alpha`: the card is the theme's grey, so its words are the theme's ink.
fn white(alpha: f32) -> Hsla {
    crate::theme::color(akyba_design::color::INK).opacity(alpha)
}

/// A limit's colour at `percent`, the one rule for the status bar's item and every meter: `quiet`
/// below 90%, orange from 90%, red from 95%.
pub(crate) fn limit_color(percent: f64, quiet: Hsla) -> Hsla {
    match usage::nearness(percent) {
        usage::Nearness::Clear => quiet,
        usage::Nearness::Near => crate::theme::color(akyba_design::color::ORANGE),
        usage::Nearness::Critical => crate::theme::color(akyba_design::color::RED),
    }
}

/// The meter: twenty low straight segments, 2 apart, the used ones lit in `on`, the rest a rule's
/// grey.
fn segments(percent: f64, on: Hsla) -> gpui_kit::AnyElement {
    const SEGMENTS: u8 = 20;
    const HEIGHT: f32 = 4.;
    const GAP: f32 = 2.;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a share of 20 segments")]
    let lit = ((percent / 100.).clamp(0., 1.) * f64::from(SEGMENTS)).round() as u8;
    let off = crate::theme::tone(tone::RULE);
    div()
        .flex()
        .w_full()
        .gap(px(GAP))
        .children(
            (0..SEGMENTS).map(|index| gpui_kit::div().flex_1().h(px(HEIGHT)).bg(if index < lit { on } else { off })),
        )
        .into_any_element()
}

/// A meter of a Mac's readings or a clone's progress: the usage meter, coloured by the same rule.
pub(crate) fn meter(percent: f64) -> gpui_kit::AnyElement {
    let akyba_design::Meters::Straight = crate::chrome::look().meters;
    segments(percent, limit_color(percent, crate::theme::color(akyba_design::color::INK)))
}

/// One account's plan with limits to show.
#[derive(Clone)]
pub struct Plan {
    pub agent: Agent,
    /// The account's id, `akyba_core::agents::accounts::MAIN` for the agent's own login.
    pub account: String,
    /// Its name, when the agent has more than one account to tell apart: "Main and Work" when they
    /// hold one login, and so one plan.
    pub name: Option<String>,
    /// The other accounts with the same login, by id.
    pub also: Vec<String>,
    /// Who it's logged in as, when there are several to tell apart.
    pub email: Option<String>,
    pub limits: Vec<Limit>,
}

impl Plan {
    /// Whether this is `account`'s plan.
    pub fn covers(&self, account: &str) -> bool {
        self.account == account || self.also.iter().any(|also| also == account)
    }

    /// The plan as this Mac tells a linked one; the email stays here.
    pub fn told(self) -> akyba_core::agents::usage::Plan {
        akyba_core::agents::usage::Plan {
            agent: akyba_core::phone::protocol::agent_name(self.agent).to_owned(),
            account: self.account,
            name: self.name,
            also: self.also,
            limits: self.limits,
        }
    }
}

/// Each plan with limits to show: by agent, each agent's main account first, then the others as
/// Settings lists them. Accounts with the same login have one plan, shown once under their names.
pub fn plans(settings: &crate::settings::Settings, cx: &App) -> Vec<Plan> {
    let mut plans = Vec::new();
    for agent in Agent::ALL {
        let accounts = crate::agents::accounts::of(agent, settings);
        let logins: Vec<_> = accounts.iter().map(|one| crate::agents::accounts::identity(agent, &one.id, cx)).collect();
        for group in akyba_core::machines::identity::together(&logins) {
            let group: Vec<_> = group.into_iter().map(|at| &accounts[at]).collect();
            let Some(limits) = group.iter().find_map(|one| limits_of(agent, &one.id, cx)) else { continue };
            let several = accounts.len() > 1;
            let names: Vec<&str> = group.iter().map(|one| one.name.as_str()).collect();
            plans.push(Plan {
                agent,
                account: group[0].id.clone(),
                name: several.then(|| akyba_core::machines::identity::shared_name(&names)),
                also: group[1..].iter().map(|one| one.id.clone()).collect(),
                email: several.then(|| crate::agents::accounts::email(agent, &group[0].id, cx)).flatten(),
                limits,
            });
        }
    }
    plans
}

/// Whose plan `agent`'s item in the bar is: the focused pane's account, else the agent's default. For a
/// linked Mac, whose accounts are `there`, that Mac's default.
pub fn shown_account(
    agent: Agent,
    focused: Option<&(Agent, String)>,
    there: Option<&BTreeMap<String, Vec<AccountRow>>>,
    settings: &crate::settings::Settings,
) -> String {
    if let Some(there) = there {
        let rows = there.get(akyba_core::phone::protocol::agent_name(agent));
        return crate::agents::accounts::default_there(rows.map_or(&[], Vec::as_slice));
    }
    match focused {
        Some((focused, account)) if *focused == agent => account.clone(),
        _ => crate::agents::accounts::default_for(agent, settings),
    }
}

/// A linked Mac's plans as this Mac's are kept, the agents it names that this Mac knows.
pub fn plans_there(plans: &[akyba_core::agents::usage::Plan]) -> Vec<Plan> {
    plans
        .iter()
        .filter_map(|plan| {
            Some(Plan {
                agent: akyba_core::phone::protocol::agent_named(&plan.agent)?,
                account: plan.account.clone(),
                name: plan.name.clone(),
                also: plan.also.clone(),
                email: None,
                limits: plan.limits.clone(),
            })
        })
        .filter(|plan| !plan.limits.is_empty())
        .collect()
}

/// Drops what was read for an account whose login changed.
pub fn forget(agent: Agent, account: &str, cx: &mut App) {
    let limits = limits_of(agent, account, cx);
    if !cx.has_global::<Usage>() {
        return;
    }
    let usage = cx.global_mut::<Usage>();
    let key = (agent, account.to_owned());
    usage.read.remove(&key);
    if let Some(limits) = limits {
        usage.old.insert(key.clone(), limits);
    }
    usage.logins += 1;
    usage.asked_claude_at = None;
    if account == akyba_core::agents::accounts::MAIN {
        match agent {
            Agent::Claude => usage.limits = None,
            Agent::Codex => usage.codex = None,
            Agent::Antigravity => usage.antigravity = None,
        }
    } else {
        usage.accounts.remove(&key);
    }
}

/// The limits of an account's plan as last read, when it has any to show.
pub fn limits_of(agent: Agent, account: &str, cx: &App) -> Option<Vec<Limit>> {
    let usage = cx.try_global::<Usage>()?;
    let limits = if account == akyba_core::agents::accounts::MAIN {
        match agent {
            Agent::Claude => usage.limits.as_ref(),
            Agent::Codex => usage.codex.as_ref(),
            Agent::Antigravity => usage.antigravity.as_ref(),
        }
    } else {
        usage.accounts.get(&(agent, account.to_owned()))?.as_ref()
    };
    limits.filter(|limits| !limits.is_empty()).cloned()
}

/// The plan's limit nearest its end: what the status bar shows for it.
pub fn most_used(limits: &[Limit]) -> Option<&Limit> {
    limits.iter().max_by(|a, b| a.percent.total_cmp(&b.percent))
}

/// An agent's plans as a card, as the status bar's popover shows them: the agent's mark and name,
/// then each account's windows (under its name, when there are several), when each resets and a
/// meter. Clicking it reads them again.
pub fn card(agent: Agent, plans: &[Plan], on: Option<&str>) -> impl IntoElement {
    // Another Mac's plans say whose they are.
    let name = match on {
        Some(mac) => format!("{} on {mac}", agent.name()),
        None => agent.name().to_owned(),
    };
    let title = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(white(0.62))
        .child(crate::chrome::agent_mark(agent, akyba_design::icon::SM, white(0.62)))
        .child(name);
    crate::agents::agents_view::surface("usage")
        .w(px(akyba_design::size::ROW * 10.))
        .gap(len(space::SPACE_3))
        .cursor_pointer()
        .on_click(|_, _, cx| refresh(true, cx))
        .child(title)
        .child(div().flex().flex_col().gap(len(space::SPACE_5)).children(plans.iter().map(|plan| {
            div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .children(plan.name.clone().map(|name| {
                    // The name, what it shares, and whose it is, small and faint, at the right.
                    div()
                        .flex()
                        .items_baseline()
                        .gap(len(space::SPACE_2))
                        .text_scale(text::LABEL)
                        .text_color(white(1.))
                        .child(div().flex_none().font_weight(crate::theme::name_weight()).child(name))
                        .children(
                            (!plan.also.is_empty())
                                .then(|| div().flex_none().text_color(white(0.62)).child("· same login")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_right()
                                .text_scale(text::MICRO)
                                .text_color(white(0.5))
                                .children(plan.email.clone()),
                        )
                }))
                .child(limit_rows(&plan.limits))
        })))
}

/// Each limit of a plan: its name, when it resets, how much is used, and a meter.
pub fn limit_rows(limits: &[Limit]) -> impl IntoElement {
    let now = unix_now();
    let resets = |limit: &Limit| limit.resets_at.map(|at| usage::resets_in(at, now)).unwrap_or_default();
    let mut rows = div().relative().flex().flex_col().gap(len(space::SPACE_3));
    for limit in limits {
        rows = rows.child(
            div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(len(space::SPACE_2))
                        .text_scale(text::LABEL)
                        .text_color(white(1.))
                        .child(limit.label.clone())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_scale(text::MICRO)
                                .text_color(white(0.5))
                                .child(format!("resets {}", resets(limit))),
                        )
                        .child(div().font_weight(crate::theme::name_weight()).child(format!("{:.0}%", limit.percent))),
                )
                .child(meter(limit.percent)),
        );
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A linked Mac's item is its own default's, for each agent, whatever this Mac's default or the
    /// pane last in front here.
    #[test]
    fn a_linked_macs_item_is_its_default_accounts() {
        use akyba_core::agents::accounts::MAIN;
        let settings = crate::settings::Settings::default();
        let row = |id: &str, default| AccountRow { id: id.to_owned(), name: id.to_owned(), default };
        let there = BTreeMap::from([
            ("claude".to_owned(), vec![row(MAIN, false), row("a1", true)]),
            ("codex".to_owned(), vec![row(MAIN, false), row("b2", false), row("c3", true)]),
        ]);
        let shown = |agent| shown_account(agent, None, Some(&there), &settings);
        assert_eq!(shown(Agent::Claude), "a1");
        assert_eq!(shown(Agent::Codex), "c3");
        assert_eq!(shown(Agent::Antigravity), MAIN, "it has the one login, so none are listed");
        let focused = (Agent::Codex, "b2".to_owned());
        assert_eq!(shown_account(Agent::Codex, Some(&focused), None, &settings), "b2", "this Mac's focused pane");
        assert_eq!(shown_account(Agent::Claude, Some(&focused), None, &settings), MAIN);
    }

    /// A linked Mac's default that shares its login has its plan under another account's id: told and
    /// read back, that plan is still the default's.
    #[test]
    fn a_linked_macs_default_finds_the_plan_it_shares() {
        for agent in [Agent::Claude, Agent::Codex] {
            let plan = |account: &str, also: &[&str]| Plan {
                agent,
                account: account.to_owned(),
                name: Some(account.to_owned()),
                also: also.iter().map(|id| (*id).to_owned()).collect(),
                email: Some("sam@example.com".to_owned()),
                limits: vec![Limit { label: "Session".to_owned(), percent: 42., resets_at: None }],
            };
            let told: Vec<_> = [plan("main", &[]), plan("a1", &["b2"])].into_iter().map(Plan::told).collect();
            let there = plans_there(&told);
            let of_default = there.iter().find(|plan| plan.covers("b2")).map(|plan| plan.account.as_str());
            assert_eq!(of_default, Some("a1"), "{}", agent.name());
        }
    }
}
