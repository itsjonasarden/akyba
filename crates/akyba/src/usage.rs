//! The plans' usage, read for the whole app and shown in every window's status bar:
//! Claude's (`/usage`: the session, the week, a model's week) and Codex's (every window its plan
//! has), each asked of its agent. Read every few minutes and soon after an agent finishes a turn;
//! each hidden when its agent has no plan limits to report or can't be asked.
//!
//! Claude's come first from what Claude Code hands Akyba's status line, which costs nothing:
//! asking Claude Code is a request to Anthropic's usage endpoint, which refuses one asked too often
//! (and Claude Code then doesn't ask again for some twenty minutes).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use akyba_core::agents::Agent;
use akyba_core::limits::{self, Marks};
use akyba_core::usage::{self, Limit};
use akyba_design::space;
use gpui_kit::{
    App, AppContext as _, Bounds, FontWeight, Global, Hsla, IntoElement, ParentElement as _, PathBuilder, Pixels,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, point, px,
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
    read_at: Option<Instant>,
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
    let standings = crate::limits::standings(settings, cx);
    for standing in &standings {
        let agent = standing.agent;
        let agent_name = if agent == Agent::Claude { String::new() } else { format!("{} ", agent.name()) };
        let account = crate::accounts::shown_name(agent, &standing.account, settings)
            .map(|name| format!("{name} "))
            .unwrap_or_default();
        let whose = crate::limits::whose(agent, &standing.account);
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
            crate::notify::post(&format!("limit-{whose}-{}", limit.label), &title, &body, false);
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

/// What an added account's plan said, when it was asked this time: its limits, or `None` when it
/// has none to show.
type Asked = Option<Option<Vec<Limit>>>;

/// The accounts added for agents with plans to read, with their folders.
fn added_accounts() -> Vec<(Agent, String, std::path::PathBuf)> {
    let settings = crate::settings::load();
    settings
        .accounts
        .iter()
        .filter_map(|account| {
            let folder = crate::accounts::folder(account.agent, &account.id, &settings)?;
            Some((account.agent, account.id.clone(), folder))
        })
        .collect()
}

/// Reads the usage again: `now` when asked by hand, else not within a minute of the last read.
pub fn refresh(now: bool, cx: &mut App) {
    let Some(usage) = cx.try_global::<Usage>() else { return };
    let recent = usage.read_at.is_some_and(|at| at.elapsed() < AT_MOST_EVERY);
    if usage.reading || (recent && !now) || std::env::var_os("AKYBA_FAKE_USAGE").is_some() {
        return;
    }
    let may_ask_claude = now || usage.asked_claude_at.is_none_or(|at| at.elapsed() >= ASK_CLAUDE_EVERY);
    cx.global_mut::<Usage>().reading = true;
    let path = crate::lsp::login_path();
    let added = added_accounts();
    cx.spawn(async move |cx| {
        let ((claude, asked, (codex, antigravity)), others) = cx
            .background_spawn(async move {
                // Only what Codex and Antigravity say now: a figure from an old session would be out
                // of date.
                let codex = (akyba_core::codex_usage::read(&path, None), akyba_core::antigravity_usage::read(&path));
                let now = u64::try_from(unix_now()).unwrap_or(0);
                let main = match crate::status_line::recent_plan_limits(None, now) {
                    Some(limits) => (Some(Some(limits)), false, codex),
                    None if may_ask_claude => (Some(usage::read(&path, None)), true, codex),
                    // Asked a few minutes ago: what it said stands until the next question.
                    None => (None, false, codex),
                };
                // Each added account is asked with its own folder; Claude's only as often as the
                // main one, as its usage endpoint refuses questions asked too often.
                let others: Vec<(Account, Asked)> = added
                    .into_iter()
                    .map(|(agent, id, folder)| {
                        let handed = || crate::status_line::recent_plan_limits(Some(&folder), now);
                        let limits = match agent {
                            Agent::Claude if let Some(limits) = handed() => Some(Some(limits)),
                            Agent::Claude if may_ask_claude => Some(usage::read(&path, Some(&folder))),
                            Agent::Codex => Some(akyba_core::codex_usage::read(&path, Some(&folder))),
                            _ => None,
                        };
                        ((agent, id), limits)
                    })
                    .collect();
                (main, others)
            })
            .await;
        cx.update(|cx| {
            let usage = cx.global_mut::<Usage>();
            usage.reading = false;
            usage.read_at = Some(Instant::now());
            if asked {
                usage.asked_claude_at = Some(Instant::now());
            }
            if let Some(limits) = claude {
                usage.limits = limits;
            }
            usage.codex = codex;
            usage.antigravity = antigravity;
            let settings = crate::settings::load();
            // Accounts removed since go; those not asked this time keep what they said.
            usage.accounts.retain(|(agent, id), _| crate::accounts::find(*agent, id, &settings).is_some());
            for (account, limits) in others {
                if let Some(limits) = limits {
                    usage.accounts.insert(account, limits);
                }
            }
            warn(&settings, cx);
            cx.refresh_windows();
        });
    })
    .detach();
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

/// The slanted meter: twenty low segments leaning like a run of slashes, the used ones lit,
/// orange from 80%. Drawn, since GPUI's boxes can't lean.
fn slants(percent: f64) -> gpui_kit::AnyElement {
    const SEGMENTS: u8 = 20;
    const HEIGHT: f32 = 4.;
    const GAP: f32 = 2.;
    // How far a segment's top sits right of its foot: a lean of about 30 degrees.
    const LEAN: f32 = HEIGHT * 0.58;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a share of 20 segments")]
    let lit = ((percent / 100.).clamp(0., 1.) * f64::from(SEGMENTS)).round() as u8;
    let on = crate::theme::color(if percent >= 80. { akyba_design::color::ORANGE } else { akyba_design::color::INK });
    let off = crate::theme::tone(tone::RULE);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let step = (f32::from(bounds.size.width) - LEAN) / f32::from(SEGMENTS);
            let (top, bottom) = (bounds.origin.y, bounds.origin.y + px(HEIGHT));
            let x = |at: f32| bounds.origin.x + px(at);
            for index in 0..SEGMENTS {
                let left = f32::from(index) * step;
                let mut path = PathBuilder::fill();
                path.move_to(point(x(left + LEAN), top));
                path.line_to(point(x(left + step - GAP + LEAN), top));
                path.line_to(point(x(left + step - GAP), bottom));
                path.line_to(point(x(left), bottom));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, if index < lit { on } else { off });
                }
            }
        },
    )
    .w_full()
    .h(px(HEIGHT))
    .into_any_element()
}

/// A usage meter, as the theme draws meters.
pub(crate) fn meter(percent: f64) -> gpui_kit::AnyElement {
    let akyba_design::Meters::Slants = crate::chrome::look().meters;
    slants(percent)
}

/// One account's plan with limits to show.
#[derive(Clone)]
pub struct Plan {
    pub agent: Agent,
    /// The account's id, `akyba_core::accounts::MAIN` for the agent's own login.
    pub account: String,
    /// Its name, when the agent has more than one account to tell apart.
    pub name: Option<String>,
    pub limits: Vec<Limit>,
}

/// Each account with a plan and limits to show, with them: by agent, each agent's main account
/// first, then the others as Settings lists them.
pub fn plans(settings: &crate::settings::Settings, cx: &App) -> Vec<Plan> {
    let Some(usage) = cx.try_global::<Usage>() else { return Vec::new() };
    let main = |agent| match agent {
        Agent::Claude => &usage.limits,
        Agent::Codex => &usage.codex,
        Agent::Antigravity => &usage.antigravity,
    };
    Agent::ALL
        .into_iter()
        .flat_map(|agent| {
            crate::accounts::of(agent, settings).into_iter().filter_map(move |choice| {
                let limits = if choice.id == akyba_core::accounts::MAIN {
                    main(agent).clone()
                } else {
                    usage.accounts.get(&(agent, choice.id.clone())).cloned().flatten()
                };
                Some(Plan {
                    agent,
                    name: crate::accounts::shown_name(agent, &choice.id, settings),
                    account: choice.id,
                    limits: limits.filter(|limits| !limits.is_empty())?,
                })
            })
        })
        .collect()
}

/// A linked Mac's plans as this Mac's are kept, the agents it names that this Mac knows.
pub fn plans_there(plans: &[akyba_core::usage::Plan]) -> Vec<Plan> {
    plans
        .iter()
        .filter_map(|plan| {
            Some(Plan {
                agent: akyba_core::phone::protocol::agent_named(&plan.agent)?,
                account: plan.account.clone(),
                name: plan.name.clone(),
                limits: plan.limits.clone(),
            })
        })
        .filter(|plan| !plan.limits.is_empty())
        .collect()
}

/// The limits of an account's plan as last read, when it has any to show.
pub fn limits_of(agent: Agent, account: &str, cx: &App) -> Option<Vec<Limit>> {
    let usage = cx.try_global::<Usage>()?;
    let limits = if account == akyba_core::accounts::MAIN {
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
    crate::agents_view::surface("usage")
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
                    div().text_scale(text::LABEL).font_weight(FontWeight::MEDIUM).text_color(white(1.)).child(name)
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
                        .child(div().font_weight(FontWeight::MEDIUM).child(format!("{:.0}%", limit.percent))),
                )
                .child(meter(limit.percent)),
        );
    }
    rows
}
