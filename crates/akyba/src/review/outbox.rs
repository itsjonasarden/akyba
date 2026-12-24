//! One outbox for the app: To send, from the Mac's Review page or from a phone, waits here until its
//! agent can take a message (not while it works, nor while it asks something), then goes as one
//! message, once, and is marked sent. The same for every agent. What waits is saved first
//! (`akyba_core::review::sending`), so a send from the Mac and one from a phone go together.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use akyba_core::agents::state::AgentState;
use akyba_core::grid::layout::TabId;
use akyba_core::phone::review::takes_message;
use akyba_core::review::delivery::Outbox;
use akyba_core::review::{Target, sending};
use gpui_kit::{App, AppContext as _, AsyncApp, Global};

/// How often an agent that comments wait for is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long a paste takes to land before Return is pressed: straight after, it would be taken as
/// part of the paste.
const PASTE_SETTLES: Duration = Duration::from_millis(200);

/// What a sender wants done once its comments went, or went back to To send.
pub type After = Box<dyn FnOnce(&mut App)>;

/// Where to find the pane a send waits for: its checkout and number. Panes are numbered per window,
/// so the checkout tells two windows' panes apart.
type Pane = (PathBuf, u64);

#[derive(Default)]
struct Courier {
    outboxes: HashMap<PathBuf, Outbox>,
    after: HashMap<Pane, Vec<After>>,
    looking: bool,
}

impl Global for Courier {}

/// Sends the comments `ids`, already saved as waiting for `target`, once its agent can take them;
/// `after` runs when they've gone (or gone back to To send, its pane closed first).
pub fn send(target: Target, ids: Vec<String>, after: Option<After>, cx: &mut App) {
    let courier = cx.default_global::<Courier>();
    let pane = (target.checkout.clone(), target.tab);
    courier.outboxes.entry(target.checkout.clone()).or_default().send(target, ids);
    courier.after.entry(pane).or_default().extend(after);
    if !std::mem::replace(&mut courier.looking, true) {
        cx.spawn(async move |cx| look(cx).await).detach();
    }
}

/// What came of looking at the panes comments wait for.
enum Due {
    /// Its agent can take a message: these comments go.
    Now(Target, Vec<String>),
    /// Its pane closed: these go back to To send.
    Gone(Target, Vec<String>),
}

/// Looks at each pane comments wait for every second, sending what its agent can take, until
/// nothing waits.
async fn look(cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(LOOK_EVERY).await;
        let (due, more) = cx.update(take_due);
        for due in due {
            let (target, ids, gone) = match due {
                Due::Now(target, ids) => (target, ids, false),
                Due::Gone(target, ids) => (target, ids, true),
            };
            let after = cx.update(|cx| {
                cx.default_global::<Courier>().after.remove(&(target.checkout.clone(), target.tab)).unwrap_or_default()
            });
            if gone {
                put_back(&target, ids, cx).await;
            } else {
                deliver(&target, ids, cx).await;
            }
            crate::review::source::changed_elsewhere();
            cx.update(|cx| after.into_iter().for_each(|after| after(cx)));
        }
        if !more {
            return;
        }
    }
}

/// Takes what's due out of the outboxes; whether anything still waits after.
fn take_due(cx: &mut App) -> (Vec<Due>, bool) {
    let waiting: Vec<Pane> = cx
        .default_global::<Courier>()
        .outboxes
        .iter()
        .flat_map(|(checkout, outbox)| outbox.tabs().into_iter().map(|tab| (checkout.clone(), tab)))
        .collect();
    let states: Vec<(Pane, Option<AgentState>)> =
        waiting.into_iter().map(|pane| (pane.clone(), state_of(&pane, cx))).collect();
    let courier = cx.default_global::<Courier>();
    let mut due = Vec::new();
    for ((checkout, tab), state) in states {
        let Some(outbox) = courier.outboxes.get_mut(&checkout) else { continue };
        let taken = match state {
            None => outbox.agent_state(tab, true).map(|(target, ids)| Due::Gone(target, ids)),
            Some(state) => outbox.agent_state(tab, takes_message(state)).map(|(target, ids)| Due::Now(target, ids)),
        };
        due.extend(taken);
    }
    courier.outboxes.retain(|_, outbox| !outbox.tabs().is_empty());
    let more = !courier.outboxes.is_empty();
    courier.looking = more;
    (due, more)
}

/// The state of the agent in pane `tab` working in `checkout`; none once it has closed. A window
/// whose pane works there is preferred over another's pane with the same number.
fn state_of((checkout, tab): &Pane, cx: &App) -> Option<AgentState> {
    let found: Vec<_> = crate::workspace::all()
        .into_iter()
        .filter_map(|(_, workspace)| {
            let workspace = workspace.read(cx);
            let state = workspace.phone_state(TabId(*tab), cx)?;
            Some((workspace.works_in(TabId(*tab), checkout, cx), state))
        })
        .collect();
    found.iter().find(|(there, _)| *there).or(found.first()).map(|(_, state)| *state)
}

/// Pastes the comments `ids` that still wait into `target`'s agent as one message and presses
/// Return, then marks them sent; puts them back in To send when the pane has gone meanwhile.
async fn deliver(target: &Target, ids: Vec<String>, cx: &mut AsyncApp) {
    let Some(data) = crate::settings::data_dir() else { return };
    let (checkout, tab) = (target.checkout.clone(), target.tab);
    let due = cx.background_spawn(async move { sending::due_in(&data, &checkout, &ids, tab) }).await;
    let Some((message, ids)) = due else { return };
    let pane = (target.checkout.clone(), target.tab);
    if !cx.update(|cx| type_into(&pane, &message, false, cx)) {
        return put_back(target, ids, cx).await;
    }
    cx.background_executor().timer(PASTE_SETTLES).await;
    cx.update(|cx| type_into(&pane, "", true, cx));
    let (target, at) = (target.clone(), super::page::now());
    let Some(data) = crate::settings::data_dir() else { return };
    cx.background_spawn(async move { akyba_core::phone::review::sent(&data, &target.checkout, &ids, &target, at) })
        .await;
}

/// Puts comments that waited for a pane that closed back in To send.
async fn put_back(target: &Target, ids: Vec<String>, cx: &mut AsyncApp) {
    let Some(data) = crate::settings::data_dir() else { return };
    let (checkout, tab) = (target.checkout.clone(), target.tab);
    let _ = cx.background_spawn(async move { sending::put_back_in(&data, &checkout, &ids, tab) }).await;
}

/// Pastes `text` into the pane's terminal, or presses Return there; `false` when it has gone.
fn type_into((checkout, tab): &Pane, text: &str, submit: bool, cx: &mut App) -> bool {
    let views: Vec<_> = crate::workspace::all()
        .into_iter()
        .filter_map(|(_, workspace)| {
            let workspace = workspace.read(cx);
            let view = workspace.terminal_of(TabId(*tab))?;
            Some((workspace.works_in(TabId(*tab), checkout, cx), view))
        })
        .collect();
    let Some((_, view)) = views.iter().find(|(there, _)| *there).or(views.first()) else { return false };
    view.update(cx, |view, _| {
        if submit {
            view.write(b"\r".to_vec());
        } else {
            view.paste(text);
        }
    });
    true
}
