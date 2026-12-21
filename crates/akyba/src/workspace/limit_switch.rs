//! Agents that stopped at their account's limit, carrying on by themselves in another account, in the
//! same pane: noticing it, reading the plans, quitting the agent and resuming its session there, and
//! telling the person. What's to become of each is `akyba_core::agents::limit_switch`'s to say.
//!
//! The agent that stopped has to quit first. Two of them would write one session file, and Claude
//! Code, left open, goes on by itself when its limit resets.

use akyba_core::agents::limit_switch::{self, Decision, Moved, Open, Spent, Stay, Stop, Wait};
use akyba_core::agents::limits::Choice;
use gpui_kit::{App, AsyncApp, Global};

use super::*;

/// How often the panes that stopped are looked at, while there are any: soon again for one that's about
/// to go, and seldom for those that wait for the person, or for an account to have room.
const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOK_SELDOM: Duration = Duration::from_secs(5);
/// How long an error is kept back for the words that say it's a limit: they can come just after it.
const WORDS_WITHIN: Duration = Duration::from_secs(2);
/// How long an agent has to quit when asked, and then when made to.
const QUITS_WITHIN: Duration = Duration::from_secs(6);
const KILLED_WITHIN: Duration = Duration::from_secs(2);
/// How long a moved pane shows as working before its agent says what it does.
const STARTS_WITHIN: Duration = Duration::from_secs(20);
/// How long after an agent stopped its tools may still report, in seconds.
const LATE_REPORTS: i64 = 3;
/// How long a pane's line stays at least, so a key typed as it appears doesn't take it away unread.
const SHOWN_FOR: Duration = Duration::from_secs(4);

/// The window's panes that stopped at a limit, and those that moved.
#[derive(Default)]
pub struct LimitMoves {
    /// At work since it was last looked at: one that shows an old session's limit didn't stop now.
    worked: HashSet<TabId>,
    /// Stopped, and still there: with what was last decided of it.
    stopped: HashMap<TabId, (Stop, Option<Decision>)>,
    /// Errors kept back for a moment (`WORDS_WITHIN`); false once that's over.
    held_back: HashMap<TabId, bool>,
    /// On their way.
    moving: HashMap<TabId, Moved>,
    /// There, until the person has seen it, and since when.
    moved: HashMap<TabId, (Moved, Instant)>,
    /// To move once their turn ends, as the status bar's card was answered: where to, by id and
    /// name, and how much of the limit was used.
    after_turn: HashMap<TabId, (Stop, String, String, u8)>,
    looking: bool,
}

/// What the windows share: the accounts that stopped, and who moved, to be told of together.
#[derive(Default)]
struct Moves {
    spent: Spent,
    /// Each pane's name, its id for phones, and its move.
    gathered: Vec<(String, String, Moved)>,
}

impl Global for Moves {}

impl LimitMoves {
    /// `tab`'s account has another login now: the limit it stopped at was the old one's.
    pub(super) fn login_changed(&mut self, tab: TabId) {
        self.stopped.remove(&tab);
    }
}

impl Workspace {
    /// Whether an agent in `tab` could go on in another account at all: switched on, and there is one.
    fn could_move(&self, tab: TabId) -> bool {
        self.settings.switch_at_limit
            && !self.limit_moves.moving.contains_key(&tab)
            && self
                .sessions
                .get(&tab)
                .is_some_and(|(agent, _)| crate::agents::accounts::of(*agent, &self.settings).len() > 1)
    }

    /// Hears that `tab` changed what it shows. True when that's not to be told of now: its agent
    /// stopped at a limit and what becomes of it is being decided.
    pub(super) fn heard_of_limit(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        if self.limit_moves.after_turn.contains_key(&tab) {
            self.move_when_free(tab, cx);
        }
        let Some(view) = self.terminals.get(&tab).cloned() else { return false };
        let state = view.read(cx).underlying();
        if view.read(cx).reported() == AgentState::Working {
            // A tool's report can come in just after the one that its turn stopped.
            let just = |(stop, _): &(Stop, _)| crate::agents::usage::unix_now() - stop.at <= LATE_REPORTS;
            if !self.limit_moves.stopped.get(&tab).is_some_and(just) {
                self.works_again(tab, cx);
            }
            return false;
        }
        if state == AgentState::Working {
            return false;
        }
        if self.limit_moves.stopped.contains_key(&tab)
            || !self.limit_moves.worked.contains(&tab)
            || !self.could_move(tab)
        {
            return false;
        }
        let screen = view.read(cx).terminal().screen_text();
        let asks = state == AgentState::NeedsYou && !limits::menu_on_screen(&screen);
        if asks || state == AgentState::Shell {
            return false;
        }
        let said = limits::on_screen(&screen).filter(|hit| self.limit_offers.left_behind.get(&tab) != Some(hit));
        if let Some(hit) = said {
            return self.stopped_at(tab, hit, cx);
        }
        // An error alone: what it was may still be on its way to the screen.
        if state != AgentState::Error || self.limit_moves.held_back.get(&tab) == Some(&false) {
            self.limit_moves.worked.remove(&tab);
            return false;
        }
        if self.limit_moves.held_back.insert(tab, true).is_none() {
            view.update(cx, |view, cx| view.hold(true, cx));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WORDS_WITHIN).await;
                let _ = this.update(cx, |this, cx| {
                    if this.limit_moves.held_back.get(&tab) == Some(&true) {
                        this.limit_moves.held_back.insert(tab, false);
                        if !this.heard_of_limit(tab, cx) {
                            view.update(cx, |view, cx| view.hold(false, cx));
                        }
                    }
                });
            })
            .detach();
        }
        true
    }

    /// A turn failed, as its hook says: at a limit, or not.
    fn turn_failed(&mut self, tab: TabId, error: &str, words: &str, cx: &mut Context<Self>) {
        if !self.could_move(tab) || self.limit_moves.stopped.contains_key(&tab) {
            return;
        }
        if let Some(hit) = limit_switch::from_failure(error, words) {
            self.stopped_at(tab, hit, cx);
        }
    }

    /// What an agent's hook says of its turn, as far as a limit goes.
    pub(super) fn hook_of_limit(&mut self, tab: TabId, call: &HookCall, cx: &mut Context<Self>) {
        match call.event() {
            "UserPromptSubmit" => self.works_again(tab, cx),
            "SessionEnd" => self.limit_is_over(tab, cx),
            "StopFailure" => {
                let said = |name| call.field(name).unwrap_or_default();
                self.turn_failed(tab, said("error"), said("last_assistant_message"), cx);
            }
            _ => {}
        }
    }

    /// The agent works again, or has gone: it isn't stopped any more.
    pub(super) fn limit_is_over(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.limit_moves.held_back.remove(&tab);
        if self.limit_moves.stopped.remove(&tab).is_some()
            && let Some(view) = self.terminals.get(&tab)
        {
            view.update(cx, |view, cx| view.hold(false, cx));
        }
    }

    /// Its agent works in `tab`, as it says itself.
    fn works_again(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.limit_moves.worked.insert(tab);
        self.limit_is_over(tab, cx);
        if !self.limit_moves.moving.contains_key(&tab)
            && let Some(view) = self.terminals.get(&tab)
        {
            view.update(cx, |view, cx| view.hold(false, cx));
        }
    }

    /// The pane is gone.
    pub(super) fn forget_limit(&mut self, tab: TabId) {
        let moves = &mut self.limit_moves;
        moves.worked.remove(&tab);
        moves.stopped.remove(&tab);
        moves.held_back.remove(&tab);
        moves.moving.remove(&tab);
        moves.moved.remove(&tab);
        moves.after_turn.remove(&tab);
    }

    /// The person used the pane, so its line has been seen.
    pub(super) fn saw_move(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.limit_moves.moved.get(&tab).is_some_and(|(_, since)| since.elapsed() >= SHOWN_FOR) {
            self.limit_moves.moved.remove(&tab);
            cx.notify();
        }
    }

    /// Takes the line of a pane that moved away, as a phone's Not now does; false when it has none.
    pub(super) fn put_move_away(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        let had = self.limit_moves.moved.remove(&tab).is_some();
        if had {
            cx.notify();
        }
        had
    }

    /// Notes that `tab`'s agent stopped at `hit` now, and starts finding out what becomes of it.
    fn stopped_at(&mut self, tab: TabId, hit: limits::Hit, cx: &mut Context<Self>) -> bool {
        let Some((agent, _)) = self.sessions.get(&tab).filter(|_| hit.plan) else { return false };
        let stop = Stop {
            agent: *agent,
            account: self.accounts.get(&tab).cloned().unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned()),
            hit,
            at: crate::agents::usage::unix_now(),
            session: true,
            open: None,
        };
        self.limit_moves.held_back.remove(&tab);
        self.limit_moves.worked.remove(&tab);
        // It stopped again, on the account it moved to: the line about the last move is old news,
        // and the limit on its screen now is this account's, not one left behind.
        self.limit_moves.moved.remove(&tab);
        self.limit_offers.left_behind.remove(&tab);
        self.limit_moves.stopped.insert(tab, (stop, None));
        self.look_at_stopped(cx);
        if !std::mem::replace(&mut self.limit_moves.looking, true) {
            cx.spawn(async move |this, cx| {
                let mut pause = LOOK_EVERY;
                loop {
                    cx.background_executor().timer(pause).await;
                    let next = this.update(cx, |this, cx| {
                        this.look_at_stopped(cx);
                        let stopped = &this.limit_moves.stopped;
                        this.limit_moves.looking = !stopped.is_empty();
                        let soon = stopped.keys().any(|tab| this.is_deciding(*tab));
                        this.limit_moves.looking.then_some(if soon { LOOK_EVERY } else { LOOK_SELDOM })
                    });
                    let Ok(Some(next)) = next else { break };
                    pause = next;
                }
            })
            .detach();
        }
        // Decided already when it couldn't move at all.
        self.is_deciding(tab)
    }

    fn is_deciding(&self, tab: TabId) -> bool {
        self.limit_moves.moving.contains_key(&tab)
            || matches!(
                self.limit_moves.stopped.get(&tab),
                Some((_, Some(Decision::Wait(Wait::Reading | Wait::For(Open::Background)))))
            )
    }

    /// What leaving `tab`'s agent now would answer, lose or cut short.
    fn open_in(&self, tab: TabId, cx: &App) -> Option<Open> {
        let view = self.terminals.get(&tab)?.read(cx);
        // Claude Code's own menu for the limit asks nothing the person has to decide once it goes on.
        let menu = limits::menu_on_screen(&view.terminal().screen_text());
        let asked = matches!(self.waits.get(&tab), Some(Waiting::Permission { .. } | Waiting::Question(_)));
        if !menu && (asked || view.underlying() == AgentState::NeedsYou) {
            Some(Open::Question)
        } else if view.has_draft() {
            Some(Open::Draft)
        } else {
            view.works_on_screen().then_some(Open::Background)
        }
    }

    /// Decides anew what becomes of every pane that stopped.
    fn look_at_stopped(&mut self, cx: &mut Context<Self>) {
        let now = crate::agents::usage::unix_now();
        let standings = crate::agents::limits::standings(&self.settings, cx);
        let tabs: Vec<TabId> = self.limit_moves.stopped.keys().copied().collect();
        for tab in tabs {
            let (open, session) = (self.open_in(tab, cx), self.sessions.contains_key(&tab));
            let Some(view) = self.terminals.get(&tab).cloned() else { continue };
            let Some((stop, last)) = self.limit_moves.stopped.get_mut(&tab) else { continue };
            (stop.open, stop.session) = (open, session);
            let stopped_at = stop.at;
            let spent = &cx.default_global::<Moves>().spent;
            let decision = limit_switch::decide(self.settings.switch_at_limit, stop, &standings, spent, now);
            let news = last.as_ref() != Some(&decision);
            *last = Some(decision.clone());
            match decision {
                Decision::Wait(Wait::Reading) => crate::agents::usage::read_at_limit(stopped_at, cx),
                Decision::Go { account, name } => {
                    let (stop, _) = self.limit_moves.stopped.remove(&tab).expect("it was just looked at");
                    if let Some(from) =
                        standings.iter().find(|one| one.agent == stop.agent && one.account == stop.account)
                    {
                        cx.default_global::<Moves>().spent.stopped(from, now);
                    }
                    self.move_to(tab, &stop, account, name, None, cx);
                }
                // One may have room later, as another window resets; until then its pane offers the rest.
                Decision::Wait(_) | Decision::Stay(Stay::NoOne) => {}
                Decision::Stay(Stay::Off | Stay::NotALimit | Stay::CantResume) => {
                    self.limit_moves.stopped.remove(&tab);
                }
            }
            if news {
                // Let go, it shows as what it is, and the person hears of it as of any other.
                let hold = self.is_deciding(tab);
                view.update(cx, |view, cx| view.hold(hold, cx));
                cx.notify();
            }
        }
    }

    /// Quits the agent in `tab` and resumes its session on `account`, in the same pane.
    fn move_to(
        &mut self,
        tab: TabId,
        stop: &Stop,
        account: String,
        name: String,
        used: Option<u8>,
        cx: &mut Context<Self>,
    ) {
        let agent = stop.agent;
        let (Some((_, session)), Some(view)) = (self.sessions.get(&tab).cloned(), self.terminals.get(&tab).cloned())
        else {
            return;
        };
        let variable = akyba_core::agents::accounts::variable(agent);
        let Some(variable) = variable.filter(|_| session::resume_command(agent, &session).is_some()) else { return };
        let moved = Moved {
            from: crate::agents::limits::called(agent, &stop.account, &self.settings),
            limit: stop.hit.limit.clone(),
            to: name,
            used,
        };
        // What its screen still says of the limit is the account's it left. One that moved before its
        // limit said none.
        if used.is_none() {
            self.limit_offers.left_behind.insert(tab, stop.hit.clone());
        }
        self.limit_moves.moving.insert(tab, moved.clone());
        self.limit_moves.moved.remove(&tab);
        // Cut off, it's told to go on; moved between turns, it waits for the person as it was.
        let command = if used.is_some() {
            session::resume_command(agent, &session).unwrap_or_default()
        } else {
            agent.resume_with(&session, limit_switch::GO_ON, settings::shell_quote)
        };
        let command = crate::agents::agent_choice::as_typed(&command, cx);
        let command = crate::agents::accounts::profiled(&command, agent, &account, &self.settings);
        let folder = crate::agents::accounts::folder(agent, &account, &self.settings);
        let shell = std::env::var("SHELL").unwrap_or_default();
        let command = akyba_core::agents::accounts::moved(&command, variable, folder.as_deref(), &shell);
        let (_, furnish) = crate::agents::accounts::prepare("", agent, &account, &self.settings);
        cx.spawn(async move |this, cx| {
            let quit = quit_agent(&view, cx).await;
            if let Some(furnish) = furnish.filter(|_| quit) {
                cx.background_spawn(async move { furnish() }).await;
            }
            let _ = this.update(cx, |this, cx| {
                if !quit {
                    // It wouldn't go, so it stays, with the offer its pane always had.
                    this.limit_moves.moving.remove(&tab);
                    view.update(cx, |view, cx| view.hold(false, cx));
                    cx.notify();
                    return;
                }
                let says = moved.says(true);
                view.update(cx, |view, cx| {
                    view.back_to_shell(cx);
                    view.note(&says, cx);
                });
                // The shell is on that account from now on, for an agent typed there by hand too.
                this.pane_accounts.insert(tab, (agent, account.clone()));
                this.accounts.insert(tab, account);
                this.started.insert(tab, agent);
                this.sessions.insert(tab, (agent, session.clone()));
                this.waits.remove(&tab);
                this.remember_session_account(tab, cx);
                this.save_session(cx);
            });
            if !quit {
                return;
            }
            // A prompt of its own under that line, then the command on it, once it's drawn.
            let () = view.update(cx, |view, _| view.write(b"\r".to_vec()));
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let () = view.update(cx, |view, _| view.write(format!("{command}\r").into_bytes()));
            let _ = this.update(cx, |this, cx| this.arrived(tab, moved, cx));
            cx.background_executor().timer(STARTS_WITHIN).await;
            let _ = this.update(cx, |this, cx| {
                // It said nothing of itself since: shown as it is.
                if !this.is_deciding(tab) {
                    view.update(cx, |view, cx| view.hold(false, cx));
                }
            });
        })
        .detach();
    }

    /// Carries every pane of `agent` on `from` over to `to`, as the status bar's card was answered:
    /// each resumes its session there, at once when it's between turns, else once its turn ends and
    /// nothing it runs, asks or has typed would be lost. A pane with only a shell is left as it is.
    pub fn move_near(&mut self, agent: Agent, from: &str, to: &Choice, limit: &str, used: u8, cx: &mut Context<Self>) {
        let on =
            |tab: &TabId| self.accounts.get(tab).map_or(akyba_core::agents::accounts::MAIN, String::as_str) == from;
        let tabs: Vec<TabId> = self
            .terminals
            .keys()
            .copied()
            .filter(|tab| on(tab) && self.sessions.get(tab).is_some_and(|(of, _)| *of == agent))
            .collect();
        let at = crate::agents::usage::unix_now();
        for tab in tabs {
            let hit = limits::Hit { limit: limit.to_owned(), resets: None, plan: true };
            let stop = Stop { agent, account: from.to_owned(), hit, at, session: true, open: None };
            self.limit_moves.after_turn.insert(tab, (stop, to.account.clone(), to.name.clone(), used));
            self.move_when_free(tab, cx);
        }
    }

    /// Moves a pane waiting to (`move_near`) once its agent is between turns with nothing open.
    fn move_when_free(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab) else { return };
        let state = view.read(cx).underlying();
        if state == AgentState::Shell {
            self.limit_moves.after_turn.remove(&tab);
            return;
        }
        let busy = state == AgentState::Working
            || self.open_in(tab, cx).is_some()
            || self.limit_moves.moving.contains_key(&tab)
            || self.limit_moves.stopped.contains_key(&tab);
        if busy {
            return;
        }
        let Some((stop, account, name, used)) = self.limit_moves.after_turn.remove(&tab) else { return };
        self.move_to(tab, &stop, account, name, Some(used), cx);
    }

    /// The pane went on: says so in it, and has the person told.
    fn arrived(&mut self, tab: TabId, moved: Moved, cx: &mut Context<Self>) {
        self.limit_moves.moving.remove(&tab);
        self.limit_moves.worked.insert(tab);
        self.limit_moves.moved.insert(tab, (moved.clone(), Instant::now()));
        cx.notify();
        // Moved because the person picked it: nobody needs telling.
        if moved.used.is_some() {
            return;
        }
        let pane = all()
            .into_iter()
            .find(|(_, workspace)| cx.entity() == *workspace)
            .map(|(window, _)| crate::phone::pane_id(window, tab))
            .unwrap_or_default();
        let (name, notify) = (self.tab_name(tab, cx), self.settings.notify_needs_you);
        let gathered = &mut cx.default_global::<Moves>().gathered;
        // One that moved on again before anyone was told is told of once, with where it is now.
        if let Some((_, _, before)) = gathered.iter_mut().find(|(_, known, _)| *known == pane) {
            before.to = moved.to;
            return;
        }
        gathered.push((name, pane, moved));
        // The first of them waits for the others that stopped with it.
        if gathered.len() > 1 {
            return;
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(limit_switch::GATHERED_FOR).await;
            cx.update(|cx| {
                let gathered = std::mem::take(&mut cx.global_mut::<Moves>().gathered);
                let first = gathered.first().map(|(_, pane, _)| pane.clone()).unwrap_or_default();
                let told: Vec<(String, Moved)> = gathered.into_iter().map(|(name, _, moved)| (name, moved)).collect();
                let Some((title, words)) = limit_switch::told(&told) else { return };
                if notify {
                    notify::post("limit-moved", &title, &words, false);
                }
                crate::phone::tell_of_move(first, title, words, cx);
            });
        })
        .detach();
    }

    /// Whether `tab`'s line says what becomes of its agent, in place of the offer.
    pub(super) fn speaks_of_move(&self, tab: TabId) -> bool {
        self.is_deciding(tab)
            || self.limit_moves.moved.contains_key(&tab)
            || fake_move().is_some_and(|_| self.is_first(tab))
    }

    fn is_first(&self, tab: TabId) -> bool {
        self.terminals.keys().min() == Some(&tab)
    }

    /// The move a phone is told of with `tab`, until it's been seen.
    pub(super) fn move_for_phone(&self, tab: TabId) -> Option<akyba_core::phone::protocol::LimitOffer> {
        let (moved, _) = self.limit_moves.moved.get(&tab).filter(|(moved, _)| moved.used.is_none())?;
        let (from, limit) = moved.for_phone();
        Some(akyba_core::phone::protocol::LimitOffer { from, limit, used: None, resets: None, to: Vec::new() })
    }

    /// The strip over a pane that carries on by itself: what ran out and where it goes on, until it's
    /// been seen.
    pub(super) fn render_limit_move(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let (says, there) = if let Some(fake) = fake_move().filter(|_| self.is_first(tab)) {
            fake
        } else if let Some(moved) = self.limit_moves.moving.get(&tab) {
            (moved.says(false), false)
        } else if let Some((stop, last)) = self.limit_moves.stopped.get(&tab).filter(|_| self.is_deciding(tab)) {
            let background = matches!(last, Some(Decision::Wait(Wait::For(Open::Background))));
            let from = crate::agents::limits::called(stop.agent, &stop.account, &self.settings);
            (limit_switch::looking(&from, &stop.hit.limit, background), false)
        } else {
            (self.limit_moves.moved.get(&tab)?.0.says(true), true)
        };
        let close = there.then(|| {
            chrome::icon_button(("limit-moved", cell.id.key()), "x", true).tooltip(chrome::tip("Close")).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.put_move_away(tab, cx);
                }),
            )
        });
        let says = div()
            .flex_1()
            .min_w_0()
            .min_h(len(chrome::CONTROL_HEIGHT))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().child(says));
        Some(limit_strip().child(says).children(close).into_any_element())
    }
}

/// A spike's line, made up for the first pane: `AKYBA_FAKE_MOVE=looking`, `background`,
/// `moving` or `moved`.
fn fake_move() -> Option<(String, bool)> {
    let moment = std::env::var("AKYBA_FAKE_MOVE").ok()?;
    let moved = Moved { from: "Main".to_owned(), limit: "weekly limit".to_owned(), to: "Work".to_owned(), used: None };
    Some(match moment.as_str() {
        "looking" => (limit_switch::looking(&moved.from, &moved.limit, false), false),
        "background" => (limit_switch::looking(&moved.from, &moved.limit, true), false),
        "moving" => (moved.says(false), false),
        _ => (moved.says(true), true),
    })
}

/// Has the program in front in `view`'s terminal quit, so its shell is there again: asked first, as
/// closing a terminal does, then made to. False when it's still there, or isn't one to quit.
async fn quit_agent(view: &Entity<TerminalView>, cx: &mut AsyncApp) -> bool {
    let (front, shell) = view.read_with(cx, |view, _| (view.foreground_pid(), view.shell_pid()));
    let shell = shell.and_then(|pid| i32::try_from(pid).ok());
    let Some(front) = front.filter(|_| shell.is_some()) else { return false };
    if Some(front) == shell {
        return true;
    }
    let name = cx.background_spawn(async move { process_name(front) }).await;
    if !name.is_some_and(|name| limit_switch::may_quit(&name)) {
        return false;
    }
    for (signal, within) in [("-TERM", QUITS_WITHIN), ("-KILL", KILLED_WITHIN)] {
        cx.background_spawn(async move {
            let _ = std::process::Command::new("/bin/kill").args([signal, "--", &format!("-{front}")]).status();
        })
        .await;
        let asked = Instant::now();
        while asked.elapsed() < within {
            if view.read_with(cx, |view, _| view.foreground_pid()) == shell {
                return true;
            }
            cx.background_executor().timer(Duration::from_millis(100)).await;
        }
    }
    false
}
