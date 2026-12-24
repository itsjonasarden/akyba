//! A pane's branch as a review, for a phone: read and changed with `akyba_core::phone::review` in
//! the same data folder the Mac's Review page keeps, off the main thread; To send is pasted into the
//! pane's agent once it's idle, the same way for every agent.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use akyba_core::phone::protocol::{DiffScope, FromPhone, ToPhone};
use akyba_core::phone::review::{self, Change};
use akyba_core::review::Target;
use akyba_core::review::delivery::Outbox;
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _};

/// How often a busy agent is looked at while To send waits for it.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Whether a phone's message is about a pane's review.
pub fn is_about(message: &FromPhone) -> bool {
    matches!(
        message,
        FromPhone::Review { .. }
            | FromPhone::ReviewComment { .. }
            | FromPhone::ReviewRemove { .. }
            | FromPhone::ReviewMark { .. }
            | FromPhone::ReviewFinding { .. }
            | FromPhone::ReviewSend { .. }
    )
}

/// Answers a phone's message about a pane's review.
pub fn answer(server: Rc<Server>, client: ClientId, message: FromPhone, cx: &mut App) {
    let (pane, scope, change) = match message {
        FromPhone::Review { pane, scope } => return read(server, client, pane, scope, cx),
        FromPhone::ReviewSend { pane, scope } => return send(server, client, pane, scope, cx),
        FromPhone::ReviewComment { pane, path, line, removed, text, scope } => {
            (pane, scope, Change::Comment { path, line, removed, text })
        }
        FromPhone::ReviewRemove { pane, id, scope } => (pane, scope, Change::Remove { id }),
        FromPhone::ReviewMark { pane, path, reviewed, scope } => (pane, scope, Change::Mark { path, reviewed }),
        FromPhone::ReviewFinding { pane, id, action, reason, scope } => {
            (pane, scope, Change::Finding { id, action, reason })
        }
        _ => return,
    };
    let Some((folder, pull_request, data)) = place(&server, client, &pane, cx) else { return };
    let now = now();
    let done =
        cx.background_spawn(async move { review::change(&data, &folder, pull_request, &pane, scope, change, now) });
    cx.spawn(async move |_| match done.await {
        Ok(answer) => {
            // The Mac's Review page reads it again.
            crate::review::source::changed_elsewhere();
            tell(&server, client, &answer);
        }
        Err(message) => failed(&server, client, &message),
    })
    .detach();
}

/// Sends the pane's review at `scope`, read off the main thread.
fn read(server: Rc<Server>, client: ClientId, pane: String, scope: DiffScope, cx: &mut App) {
    let Some((folder, pull_request, data)) = place(&server, client, &pane, cx) else { return };
    let reading = cx.background_spawn(async move { review::read(&data, &folder, pull_request, &pane, scope) });
    cx.spawn(async move |_| match reading.await {
        Some(answer) => tell(&server, client, &answer),
        None => failed(&server, client, "That pane isn't on a branch of a git repository."),
    })
    .detach();
}

/// Sends To send to the pane's agent: saved as waiting at once, pasted as one message when the agent
/// is idle (a busy one keeps it waiting, as the Mac's page does), then saved as sent. The phone hears
/// the review after each.
fn send(server: Rc<Server>, client: ClientId, pane: String, scope: DiffScope, cx: &mut App) {
    let Some((folder, pull_request, data)) = place(&server, client, &pane, cx) else { return };
    let Some((_, _, found)) = super::find(&pane, cx) else { return failed(&server, client, "That pane has closed.") };
    let Some(agent) = found.agent else {
        return failed(&server, client, "There's no agent in that pane to send to.");
    };
    let target = Target { agent, tab: found.tab.0, checkout: folder.clone() };
    cx.spawn(async move |cx| {
        let started = cx
            .background_spawn({
                let (data, folder, target) = (data.clone(), folder.clone(), target.clone());
                async move { review::start_sending(&data, &folder, &target) }
            })
            .await;
        let (message, ids) = match started {
            Ok(Some(sending)) => sending,
            Ok(None) => return failed(&server, client, "There's nothing in To send."),
            Err(message) => return failed(&server, client, &message),
        };
        let reread = |cx: &mut gpui_kit::AsyncApp| {
            let (data, folder, pane) = (data.clone(), folder.clone(), pane.clone());
            cx.background_spawn(async move { review::read(&data, &folder, pull_request, &pane, scope) })
        };
        crate::review::source::changed_elsewhere();
        if let Some(answer) = reread(cx).await {
            tell(&server, client, &answer);
        }
        let mut outbox = Outbox::default();
        outbox.send(target.clone(), ids);
        loop {
            let Some(state) = cx.update(|cx| super::delivery::state_of(&pane, cx)) else {
                return failed(&server, client, "The pane closed before the comments went.");
            };
            if let Some((_, ids)) = outbox.agent_state(target.tab, review::takes_message(state)) {
                let typed = super::delivery::Message {
                    client,
                    pane: pane.clone(),
                    id: None,
                    agent: Some(agent),
                    words: message.clone(),
                    pastes: vec![(message, super::PASTE_SETTLES)],
                    submit: true,
                };
                cx.update(|cx| super::delivery::send(Rc::clone(&server), typed, cx));
                let at = now();
                cx.background_spawn({
                    let (data, folder, target) = (data.clone(), folder.clone(), target.clone());
                    async move { review::sent(&data, &folder, &ids, &target, at) }
                })
                .await;
                crate::review::source::changed_elsewhere();
                if let Some(answer) = reread(cx).await {
                    tell(&server, client, &answer);
                }
                return;
            }
            cx.background_executor().timer(LOOK_EVERY).await;
        }
    })
    .detach();
}

/// Where a pane's work is, its pull request and the app's data folder; the phone is told why when
/// one isn't there.
fn place(server: &Server, client: ClientId, pane: &str, cx: &App) -> Option<(PathBuf, Option<u64>, PathBuf)> {
    let Some(folder) = super::reading(pane, cx).0 else {
        failed(server, client, "That pane has closed.");
        return None;
    };
    let Some(data) = crate::settings::data_dir() else {
        failed(server, client, "Akyba has nowhere to keep reviews.");
        return None;
    };
    let pull_request =
        super::find(pane, cx).and_then(|(_, _, found)| found.details.pull_request.as_ref().map(|pr| pr.number));
    Some((folder, pull_request, data))
}

fn tell(server: &Server, client: ClientId, message: &ToPhone) {
    super::send_json(server, client, message);
}

fn failed(server: &Server, client: ClientId, message: &str) {
    tell(server, client, &ToPhone::Failed { message: message.to_owned() });
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}
