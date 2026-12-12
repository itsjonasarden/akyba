//! What a phone reads about a pane besides its terminal: the plan limits, the pane's changes and a
//! file's diff, and its conversation. Each is read off the main thread from what the Mac already
//! reads (the Changes tab's git calls, the transcripts it reads tokens from) and sent as one
//! message. Kept apart from `phone.rs`, which runs the connection.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_core::phone::protocol::{DiffScope, ToPhone, UsageLimit};
use akyba_core::phone::{changes, conversation};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _};

use crate::workspace::SessionFile;

thread_local! {
    /// The limits as last sent, so phones hear only of changes.
    static LAST_USAGE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The plan limits as a message, from what the status bar shows.
pub fn usage_json(cx: &App) -> Option<String> {
    let usage = cx.try_global::<crate::usage::Usage>()?;
    let mut limits = UsageLimit::of("claude", usage.limits.as_deref().unwrap_or_default());
    limits.extend(UsageLimit::of("codex", usage.codex.as_deref().unwrap_or_default()));
    serde_json::to_string(&ToPhone::Usage { limits }).ok()
}

/// The limits, when they changed since they were last sent; `None` otherwise.
pub fn usage_if_changed(cx: &App) -> Option<String> {
    let json = usage_json(cx)?;
    LAST_USAGE.with(|last| {
        let mut last = last.borrow_mut();
        (last.as_ref() != Some(&json)).then(|| {
            *last = Some(json.clone());
            json
        })
    })
}

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

fn failed(server: &Server, client: ClientId, message: &str) {
    send(server, client, &ToPhone::Failed { message: message.to_owned() });
}

/// The git scope a phone's scope reads.
fn git_scope(scope: DiffScope) -> git::Scope {
    match scope {
        DiffScope::Uncommitted => git::Scope::Uncommitted,
        DiffScope::Branch => git::Scope::Branch,
    }
}

/// Sends the changed files in `folder` (a pane's), read off the main thread.
pub fn changes(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    folder: Option<PathBuf>,
    scope: DiffScope,
    cx: &mut App,
) {
    let Some(folder) = folder else { return failed(&server, client, "That pane has closed.") };
    let read = cx.background_spawn(async move {
        let top = git::toplevel(&folder)?;
        let patch = git::patch(&top, git_scope(scope));
        let untracked: HashSet<String> =
            git::changes(&top).into_iter().filter(|change| change.untracked).map(|change| change.path).collect();
        Some((changes::files(&patch, &untracked), git::branch(&top)))
    });
    cx.spawn(async move |_| match read.await {
        Some(((files, truncated), branch)) => {
            send(&server, client, &ToPhone::Changes { pane, scope, branch, files, truncated });
        }
        None => failed(&server, client, "That pane isn't in a git repository."),
    })
    .detach();
}

/// Sends one file's diff in `folder` (a pane's), read off the main thread.
pub fn diff(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    folder: Option<PathBuf>,
    path: String,
    scope: DiffScope,
    cx: &mut App,
) {
    let Some(folder) = folder else { return failed(&server, client, "That pane has closed.") };
    let wanted = path.clone();
    let read = cx.background_spawn(async move {
        let top = git::toplevel(&folder)?;
        changes::diff(&git::patch(&top, git_scope(scope)), &wanted)
    });
    cx.spawn(async move |_| match read.await {
        Some((hunks, binary, truncated)) => {
            send(&server, client, &ToPhone::Diff { pane, path, scope, hunks, binary, truncated });
        }
        None => failed(&server, client, "That file has no changes any more."),
    })
    .detach();
}

/// Sends a page of a pane's conversation from its agent's session, read off the main thread. A
/// pane with no session yet gets no turns.
pub fn conversation(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    agent: Option<Agent>,
    session: Option<SessionFile>,
    before: Option<String>,
    cx: &mut App,
) {
    let read = cx.background_spawn(async move {
        let lines = |path: PathBuf| -> Vec<String> {
            std::fs::File::open(path)
                .map(|file| std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok).collect())
                .unwrap_or_default()
        };
        let turns = match session {
            Some(SessionFile::Claude(path)) => conversation::claude(lines(path).into_iter()),
            Some(SessionFile::Codex(id)) => Agent::Codex
                .home()
                .and_then(|home| akyba_core::codex_sessions::rollout(&home, &id))
                .map(|path| conversation::codex(lines(path).into_iter()))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        conversation::page(turns, before.as_deref())
    });
    cx.spawn(async move |_| {
        let found = read.await;
        let agent = agent.map(|agent| match agent {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        });
        send(
            &server,
            client,
            &ToPhone::Conversation {
                pane,
                agent,
                turns: found.turns,
                earlier: found.earlier,
                truncated_turns: found.truncated_turns,
            },
        );
    })
    .detach();
}
