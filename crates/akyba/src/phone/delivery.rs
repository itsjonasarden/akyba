//! A message from a phone on its way to a pane's agent: typed into its terminal, then, when the
//! phone gave it an id, watched for in the agent's own conversation until it shows there, with the
//! phone told what came of it (`akyba_core::phone::delivery`).

use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use akyba_core::agents::Agent;
use akyba_core::agents::state::AgentState;
use akyba_core::grid::layout::TabId;
use akyba_core::phone::delivery::{self, Conversation, State, Watch};
use akyba_core::phone::protocol::ToPhone;
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _, AsyncApp};

use crate::workspace::{self, SessionFile};

/// How often the conversation is looked at while the message is fresh, when an agent takes it.
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// How often after, while a busy agent keeps it waiting.
const LOOK_LATER: Duration = Duration::from_secs(2);
/// How long a message counts as fresh.
const FRESH_FOR: Duration = Duration::from_secs(20);

/// What a phone sent, ready to type: each paste with its moment to land, then Return with `submit`.
pub struct Message {
    pub client: ClientId,
    pub pane: String,
    /// The phone's id for it, to say what came of it; none from an older phone.
    pub id: Option<String>,
    /// The pane's agent; none in a plain shell, where typing it is all there is.
    pub agent: Option<Agent>,
    /// What's looked for in the conversation: the words, without the files' pastes.
    pub words: String,
    pub pastes: Vec<(String, Duration)>,
    pub submit: bool,
}

/// Types the message and, with an id, follows it until the phone has heard what came of it.
pub fn send(server: Rc<Server>, message: Message, cx: &mut App) {
    cx.spawn(async move |cx| deliver(&server, message, cx).await).detach();
}

async fn deliver(server: &Server, message: Message, cx: &mut AsyncApp) {
    let Message { client, pane, id, agent, words, pastes, submit } = message;
    let tell = |state: State| {
        if let Some(id) = &id {
            super::send_json(
                server,
                client,
                &ToPhone::Delivery { id: id.clone(), pane: pane.clone(), state: state.name() },
            );
        }
    };
    // Where the conversation ends before anything is typed, so all that's read after is what the
    // agent wrote since.
    let mut conversation = None;
    if id.is_some() && agent.is_some() {
        let session = cx.update(|cx| super::session_of(&pane, cx));
        conversation = conversation_at(session, None, cx).await;
    }
    // Each paste has its moment before the next, and the last before Return: an agent still
    // attaching a picture drops what's typed meanwhile, and Return straight after a paste would be
    // taken as part of it.
    for (text, settle) in &pastes {
        if !cx.update(|cx| super::paste_into(&pane, text, cx)) {
            return tell(State::Lost);
        }
        cx.background_executor().timer(*settle).await;
    }
    if submit {
        cx.update(|cx| {
            if let Some((_, _, found)) = super::find(&pane, cx) {
                found.view.update(cx, |view, _| view.write(b"\r".to_vec()));
            }
        });
    }
    if id.is_none() {
        return;
    }
    let Some(agent) = agent else { return tell(State::Typed) };
    follow(
        conversation,
        agent,
        &words,
        |cx| super::session_of(&pane, cx),
        |cx| state_of(&pane, cx),
        |state, _| tell(state),
        cx,
    )
    .await;
}

/// Watches for a message typed just now into an agent's terminal, until `tell` has heard the last
/// of it: in `conversation`, read from before it was typed, or in the one `session` says the agent
/// keeps once it says. `state` is the agent's, none once its pane has closed. Shared by the phone
/// and conversation mode's message box.
pub async fn follow(
    mut conversation: Option<Conversation>,
    agent: Agent,
    words: &str,
    session: impl Fn(&App) -> Option<SessionFile>,
    state: impl Fn(&App) -> Option<AgentState>,
    mut tell: impl FnMut(State, &mut AsyncApp),
    cx: &mut AsyncApp,
) {
    let (typed, typed_at) = (Instant::now(), SystemTime::now());
    let key = delivery::key(words);
    let mut watch = Watch::new(agent);
    loop {
        cx.background_executor().timer(if typed.elapsed() < FRESH_FOR { LOOK_EVERY } else { LOOK_LATER }).await;
        let since = typed.elapsed();
        let Some(now) = cx.update(|cx| state(cx)) else { return tell(State::Lost, cx) };
        if conversation.is_none() {
            let session = cx.update(|cx| session(cx));
            conversation = conversation_at(session, Some(typed_at), cx).await;
        }
        let heard = match conversation.take() {
            Some(mut reading) => {
                let key = key.clone();
                let (heard, reading) = cx
                    .background_spawn(async move {
                        let heard = reading.look(&key);
                        (heard, reading)
                    })
                    .await;
                conversation = Some(reading);
                Some(heard)
            }
            None => None,
        };
        if let Some(said) = watch.look(heard, now == AgentState::Working, since) {
            tell(said, cx);
        }
        if watch.done(since) {
            return;
        }
    }
}

/// The conversation `session` names as it is now, or (`typed`) found after the message was typed;
/// none while its agent hasn't said where it keeps it.
pub async fn conversation_at(
    session: Option<SessionFile>,
    typed: Option<SystemTime>,
    cx: &mut AsyncApp,
) -> Option<Conversation> {
    let session = session?;
    cx.background_spawn(async move {
        let (path, agent) = super::data::conversation_file(&session)?;
        Some(match typed {
            None => Conversation::before(path, agent),
            Some(typed) => Conversation::after(path, agent, typed),
        })
    })
    .await
}

/// A pane's agent state, found by its id alone; none once it has closed.
pub(super) fn state_of(pane: &str, cx: &App) -> Option<AgentState> {
    workspace::all().into_iter().find_map(|(window, workspace)| {
        let tab = pane.strip_prefix(&format!("{}-", window.window_id().as_u64()))?.parse().ok()?;
        workspace.read(cx).phone_state(TabId(tab), cx)
    })
}
