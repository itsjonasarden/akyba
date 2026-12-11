//! The Phone feature in the app: the server phones reach Akyba through, and what it answers them.
//! For now it starts only with `AKYBA_PHONE=1` and prints the address to open; Settings → Phone
//! comes with pairing.
//!
//! A phone sees the repos and panes of every window, kept up to date; opens a pane to get its
//! screen and then its output; types and pastes into the panes it has open; answers an agent's
//! permission; and opens new panes (`akyba_core::phone::protocol`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use akyba_core::layout::TabId;
use akyba_core::phone::protocol::{self, FromPhone, ToPhone};
use akyba_phone::{ClientId, Event, Server};
use akyba_terminal::terminal::GridSize;
use akyba_terminal::view::{Tap, TerminalView};
use gpui_kit::{AnyWindowHandle, App, Entity};

use crate::workspace::{self, PhonePane, Workspace};

/// The phone's web app, built into Akyba so the two never disagree about the protocol.
const PAGE: &str = include_str!("../../../web/index.html");

/// How often the pane list is looked at for changes while a phone is connected: often enough that
/// an agent asking for you shows on the phone at once, rarely enough to cost nothing.
const LIST_EVERY: Duration = Duration::from_millis(500);

/// Starts the server on the Mac's Tailscale address, when asked to.
pub fn start(cx: &mut App) {
    if std::env::var_os("AKYBA_PHONE").is_none() {
        return;
    }
    match Server::on_tailscale(akyba_phone::DEFAULT_PORT, PAGE) {
        Ok((server, events)) => {
            eprintln!("Phone: open {} on your phone", akyba_phone::url(server.address()));
            let phones = Rc::new(Phones {
                server: Rc::new(server),
                watching: Rc::default(),
                owners: Rc::default(),
                connected: RefCell::default(),
                last_list: RefCell::default(),
            });
            let listening = Rc::clone(&phones);
            cx.spawn(async move |cx| {
                while let Ok(event) = events.recv().await {
                    cx.update(|cx| listening.handle(event, cx));
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(LIST_EVERY).await;
                    cx.update(|cx| phones.send_list_if_changed(cx));
                }
            })
            .detach();
        }
        Err(error) => eprintln!("Phone: not started: {error}"),
    }
}

/// The server, the phones on it, and who watches what.
struct Phones {
    server: Rc<Server>,
    /// Which phone watches which pane. A pane's watcher stops once its pair is gone from here.
    watching: Rc<RefCell<HashSet<(ClientId, String)>>>,
    /// Which phone a pane is sized for, while one is.
    owners: Rc<RefCell<HashMap<String, ClientId>>>,
    connected: RefCell<HashSet<ClientId>>,
    /// The list as last sent, so phones hear only of changes.
    last_list: RefCell<Option<String>>,
}

impl Phones {
    fn handle(&self, event: Event, cx: &mut App) {
        match event {
            Event::Connected(client) => {
                self.connected.borrow_mut().insert(client);
            }
            Event::Text(client, text) => {
                // A phone running a newer app than this Akyba: what it doesn't know is ignored.
                if let Ok(message) = serde_json::from_str::<FromPhone>(&text) {
                    self.answer(client, message, cx);
                }
            }
            Event::Binary(client, frame) => {
                if let Some((pane, bytes)) = protocol::unframe(&frame)
                    && self.watching.borrow().contains(&(client, pane.to_owned()))
                    && let Some((_, _, found)) = find(pane, cx)
                {
                    found.view.update(cx, |view, _| view.write(bytes.to_vec()));
                }
            }
            Event::Closed(client) => {
                self.connected.borrow_mut().remove(&client);
                self.watching.borrow_mut().retain(|(phone, _)| *phone != client);
                let sized: Vec<String> = self
                    .owners
                    .borrow()
                    .iter()
                    .filter(|(_, owner)| **owner == client)
                    .map(|(pane, _)| pane.clone())
                    .collect();
                for pane in sized {
                    self.release(client, &pane, cx);
                }
            }
        }
    }

    fn answer(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        match message {
            FromPhone::List => {
                if let Some(json) = list_json(cx) {
                    self.server.send_text(client, json);
                }
            }
            FromPhone::Attach { pane, cols, rows } => self.attach(client, pane, GridSize { cols, rows }, cx),
            FromPhone::Detach { pane } => {
                self.release(client, &pane, cx);
                self.watching.borrow_mut().remove(&(client, pane));
            }
            FromPhone::Resize { pane, cols, rows } => {
                if self.watching.borrow().contains(&(client, pane.clone())) {
                    self.size_for(client, &pane, GridSize { cols, rows }, cx);
                }
            }
            FromPhone::Release { pane } => self.release(client, &pane, cx),
            FromPhone::Paste { pane, text } => {
                if self.watching.borrow().contains(&(client, pane.clone()))
                    && let Some((_, _, found)) = find(&pane, cx)
                {
                    found.view.update(cx, |view, _| view.paste(&text));
                }
            }
            FromPhone::Answer { pane, allow } => {
                let answered = find(&pane, cx).is_some_and(|(_, workspace, found)| {
                    workspace.update(cx, |workspace, cx| workspace.answer_permission(found.tab, allow, cx))
                });
                if !answered {
                    self.send(client, &ToPhone::Failed { message: "It isn't asking for permission any more.".into() });
                }
            }
            FromPhone::NewPane { repo, agent } => {
                let agent = agent.as_deref().and_then(protocol::agent_named);
                match new_pane(Path::new(&repo), agent, cx) {
                    Some(pane) => {
                        self.send(client, &ToPhone::Opened { pane });
                        self.send_list_if_changed(cx);
                    }
                    None => self.send(client, &ToPhone::Failed { message: "That repo isn't open on the Mac.".into() }),
                }
            }
        }
    }

    fn send(&self, client: ClientId, message: &ToPhone) {
        send_json(&self.server, client, message);
    }

    /// Sends every phone the list when it changed since it was last sent.
    fn send_list_if_changed(&self, cx: &App) {
        if self.connected.borrow().is_empty() {
            return;
        }
        let Some(json) = list_json(cx) else { return };
        if self.last_list.borrow().as_ref() == Some(&json) {
            return;
        }
        for client in self.connected.borrow().iter() {
            self.server.send_text(*client, json.clone());
        }
        *self.last_list.borrow_mut() = Some(json);
    }

    /// Sizes the pane for a phone: the program redraws for it, and the Mac shows it at that size.
    fn size_for(&self, client: ClientId, pane: &str, size: GridSize, cx: &mut App) {
        let Some((_, _, found)) = find(pane, cx) else { return };
        self.owners.borrow_mut().insert(pane.to_owned(), client);
        found.view.update(cx, |view, cx| view.pin(size, cx));
    }

    /// Gives a pane its Mac size again, when this phone had sized it.
    fn release(&self, client: ClientId, pane: &str, cx: &mut App) {
        if self.owners.borrow().get(pane) != Some(&client) {
            return;
        }
        self.owners.borrow_mut().remove(pane);
        if let Some((_, _, found)) = find(pane, cx) {
            found.view.update(cx, TerminalView::unpin);
        }
    }

    /// Sizes the pane for the phone, then sends its screen and starts sending its output.
    fn attach(&self, client: ClientId, pane: String, size: GridSize, cx: &mut App) {
        let Some((_, _, found)) = find(&pane, cx) else {
            return self.send(client, &ToPhone::Closed { pane });
        };
        if !self.watching.borrow_mut().insert((client, pane.clone())) {
            return;
        }
        // Sized first, so the copy of the screen is already at the phone's width.
        self.size_for(client, &pane, size, cx);
        let (server, watching, owners, id) =
            (Rc::clone(&self.server), Rc::clone(&self.watching), Rc::clone(&self.owners), pane.clone());
        let watcher = Box::new(move |tap: Tap<'_>| {
            if !watching.borrow().contains(&(client, id.clone())) {
                return false;
            }
            let sent = match tap {
                Tap::Output(bytes) => server.send_binary(client, protocol::frame(&id, bytes)),
                Tap::Resized { size, pinned } => {
                    // The Mac took it back: no phone sizes it now.
                    if !pinned {
                        owners.borrow_mut().remove(&id);
                    }
                    let yours = pinned && owners.borrow().get(&id) == Some(&client);
                    send_json(
                        &server,
                        client,
                        &ToPhone::Resized { pane: id.clone(), cols: size.cols, rows: size.rows, yours },
                    )
                }
                Tap::Exited => {
                    send_json(&server, client, &ToPhone::Closed { pane: id.clone() });
                    false
                }
            };
            if !sent {
                watching.borrow_mut().remove(&(client, id.clone()));
            }
            sent
        });
        let (screen, size) = found.view.update(cx, |view, _| view.watch(watcher));
        let yours = found.view.read(cx).pinned().is_some() && self.owners.borrow().get(&pane) == Some(&client);
        self.send(client, &ToPhone::Attached { pane: pane.clone(), cols: size.cols, rows: size.rows, yours });
        self.server.send_binary(client, protocol::frame(&pane, &screen));
    }
}

fn send_json(server: &Server, client: ClientId, message: &ToPhone) -> bool {
    serde_json::to_string(message).is_ok_and(|json| server.send_text(client, json))
}

/// A pane's id for phones: its window and its tab, since tab numbers start again in each window.
fn pane_id(window: AnyWindowHandle, tab: TabId) -> String {
    format!("{}-{}", window.window_id().as_u64(), tab.0)
}

/// The repos and panes of every window, as the message phones get.
fn list_json(cx: &App) -> Option<String> {
    let mut repos = Vec::new();
    let mut panes = Vec::new();
    for (window, workspace) in workspace::all() {
        let workspace = workspace.read(cx);
        for repo in workspace.repos() {
            let id = repo.to_string_lossy().into_owned();
            if !repos.iter().any(|known: &protocol::Repo| known.id == id) {
                let name = repo.file_name().map_or_else(|| id.clone(), |name| name.to_string_lossy().into_owned());
                repos.push(protocol::Repo { id, name });
            }
        }
        panes.extend(workspace.phone_panes(cx).into_iter().map(|pane| protocol::Pane {
            id: pane_id(window, pane.tab),
            repo: pane.repo.to_string_lossy().into_owned(),
            name: pane.name,
            state: protocol::state_name(pane.state),
            agent: pane.agent.map(protocol::agent_name),
            waiting: pane.waiting.as_ref().map(protocol::Waiting::of),
        }));
    }
    serde_json::to_string(&ToPhone::Panes { repos, panes }).ok()
}

/// The pane a phone named: its window, its workspace and it.
fn find(pane: &str, cx: &App) -> Option<(AnyWindowHandle, Entity<Workspace>, PhonePane)> {
    workspace::all().into_iter().find_map(|(window, workspace)| {
        let found =
            workspace.read(cx).phone_panes(cx).into_iter().find(|candidate| pane_id(window, candidate.tab) == pane)?;
        Some((window, workspace, found))
    })
}

/// Opens a pane in the first window that has `repo`; its id, or `None` when no window has it.
fn new_pane(repo: &Path, agent: Option<akyba_core::agents::Agent>, cx: &mut App) -> Option<String> {
    let (window, workspace) = workspace::all()
        .into_iter()
        .find(|(_, workspace)| workspace.read(cx).repos().iter().any(|known| known == repo))?;
    let tab = window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.new_pane_in(repo, agent, window, cx))
        })
        .ok()
        .flatten()?;
    Some(pane_id(window, tab))
}
