//! The Phone feature in the app: the server phones reach Akyba through, and what it answers them.
//! For now it starts only with `AKYBA_PHONE=1` and prints the address to open; Settings → Phone
//! comes with pairing.
//!
//! A phone lists the panes of every window, and attaches to one to get its screen and then its
//! output (`akyba_core::phone::protocol`). Read only, for now.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use akyba_core::phone::protocol::{self, FromPhone, ToPhone};
use akyba_phone::{ClientId, Event, Server};
use akyba_terminal::view::Tap;
use gpui_kit::App;

use crate::workspace;

/// The phone's web app, built into Akyba so the two never disagree about the protocol.
const PAGE: &str = include_str!("../../../web/index.html");

/// Starts the server on the Mac's Tailscale address, when asked to.
pub fn start(cx: &mut App) {
    if std::env::var_os("AKYBA_PHONE").is_none() {
        return;
    }
    match Server::on_tailscale(akyba_phone::DEFAULT_PORT, PAGE) {
        Ok((server, events)) => {
            eprintln!("Phone: open {} on your phone", akyba_phone::url(server.address()));
            let phones = Phones { server: Rc::new(server), watching: Rc::default() };
            cx.spawn(async move |cx| {
                while let Ok(event) = events.recv().await {
                    cx.update(|cx| phones.handle(event, cx));
                }
            })
            .detach();
        }
        Err(error) => eprintln!("Phone: not started: {error}"),
    }
}

/// The server and who watches what; lives as long as the task reading the server's events.
struct Phones {
    server: Rc<Server>,
    /// Which phone watches which pane. A pane's watcher stops once its pair is gone from here.
    watching: Rc<RefCell<HashSet<(ClientId, String)>>>,
}

impl Phones {
    fn handle(&self, event: Event, cx: &mut App) {
        match event {
            Event::Text(client, text) => match serde_json::from_str::<FromPhone>(&text) {
                Ok(FromPhone::List) => self.send(client, &ToPhone::Panes { panes: panes(cx) }),
                Ok(FromPhone::Attach { pane, .. }) => self.attach(client, pane, cx),
                Ok(FromPhone::Detach { pane }) => {
                    self.watching.borrow_mut().remove(&(client, pane));
                }
                // A phone running a newer app than this Akyba: what it asks is ignored.
                Err(_) => {}
            },
            Event::Closed(client) => self.watching.borrow_mut().retain(|(phone, _)| *phone != client),
            Event::Connected(_) | Event::Binary(..) => {}
        }
    }

    fn send(&self, client: ClientId, message: &ToPhone) {
        if let Ok(json) = serde_json::to_string(message) {
            self.server.send_text(client, json);
        }
    }

    /// Sends the pane's screen and starts sending its output.
    fn attach(&self, client: ClientId, pane: String, cx: &mut App) {
        let Some(view) = find(&pane, cx) else {
            return self.send(client, &ToPhone::Closed { pane });
        };
        if !self.watching.borrow_mut().insert((client, pane.clone())) {
            return;
        }
        let (server, watching, id) = (Rc::clone(&self.server), Rc::clone(&self.watching), pane.clone());
        let watcher = Box::new(move |tap: Tap<'_>| {
            if !watching.borrow().contains(&(client, id.clone())) {
                return false;
            }
            let sent = match tap {
                Tap::Output(bytes) => server.send_binary(client, protocol::frame(&id, bytes)),
                Tap::Resized(size) => {
                    send_json(&server, client, &ToPhone::Resized { pane: id.clone(), cols: size.cols, rows: size.rows })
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
        let (screen, size) = view.update(cx, |view, _| view.watch(watcher));
        self.send(client, &ToPhone::Attached { pane: pane.clone(), cols: size.cols, rows: size.rows });
        self.server.send_binary(client, protocol::frame(&pane, &screen));
    }
}

fn send_json(server: &Server, client: ClientId, message: &ToPhone) -> bool {
    serde_json::to_string(message).is_ok_and(|json| server.send_text(client, json))
}

/// A pane's id for phones: its window and its tab, since tab numbers start again in each window.
fn pane_id(window: gpui_kit::AnyWindowHandle, tab: akyba_core::layout::TabId) -> String {
    format!("{}-{}", window.window_id().as_u64(), tab.0)
}

/// Every pane of every window.
fn panes(cx: &App) -> Vec<protocol::Pane> {
    workspace::all()
        .into_iter()
        .flat_map(|(window, workspace)| {
            workspace.read(cx).phone_panes(cx).into_iter().map(move |pane| protocol::Pane {
                id: pane_id(window, pane.tab),
                repo: pane.repo.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                name: pane.name,
                state: protocol::state_name(pane.state),
            })
        })
        .collect()
}

/// The terminal of the pane a phone named.
fn find(pane: &str, cx: &App) -> Option<gpui_kit::Entity<akyba_terminal::view::TerminalView>> {
    workspace::all().into_iter().find_map(|(window, workspace)| {
        workspace
            .read(cx)
            .phone_panes(cx)
            .into_iter()
            .find(|candidate| pane_id(window, candidate.tab) == pane)
            .map(|pane| pane.view)
    })
}
