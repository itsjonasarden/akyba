//! Machines in the app: this Mac's Akyba linked to other Macs' (an always-on Mac without a
//! monitor, say). Each link is a client of the other Mac's phone server, over Akyba's own tailnet:
//! its repositories and panes show here beside this Mac's, marked with its name, and its terminals
//! are live (`akyba_terminal::remote`). What needs no network is in `akyba_core::machines`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use akyba_core::agent_state::AgentState;
use akyba_core::machines::{Greeting, Linked, Saved, Standing, Step};
use akyba_core::phone::protocol::{self, FromPhone};
use akyba_core::phone::remote::{self, FromMac};
use akyba_core::phone::stats::Report;
use akyba_phone::client::{Incoming, Link};
use akyba_terminal::pty::PtyEvent;
use akyba_terminal::remote::ToRemote;
use akyba_terminal::terminal::{GridSize, Terminal};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::{App, AppContext as _, AsyncApp, BorrowAppContext as _, Entity, Global, Task};

use crate::machine_transfer::{self, Transfer};
use crate::settings;

/// Every linked Mac, and what each one shows.
#[derive(Default)]
pub struct Machines {
    pub list: Vec<Machine>,
    /// Macs with Akyba on the local network, by name, to add without a link.
    pub nearby: Vec<crate::bonjour::Found>,
    next: u64,
}

impl Global for Machines {}

/// One linked Mac.
pub struct Machine {
    /// Names it here while Akyba runs.
    pub key: u64,
    pub saved: Linked,
    pub standing: Standing,
    pub repos: Vec<remote::Repo>,
    pub panes: Vec<remote::Pane>,
    /// Its stats, and the card's readings as it worded them.
    pub stats: Option<Report>,
    /// Each agent's accounts there, by the agent's name, when it has more than one.
    pub accounts: std::collections::BTreeMap<String, Vec<akyba_core::phone::protocol::AccountRow>>,
    /// Each repo's attempts there (Best of N), by the repo's id, as it last sent them.
    pub attempts: HashMap<String, Vec<akyba_core::best_of::Attempts>>,
    /// The simulators booted there, once asked for, and whether it can touch them.
    pub simulators: Option<(Vec<akyba_core::phone::simulators::Simulator>, bool)>,
    /// The simulators watched here, by udid: where each one's screens go (JPEG bytes).
    sim_watchers: HashMap<String, async_channel::Sender<Vec<u8>>>,
    /// Whether its Akyba takes files and folders exactly as they are, as it said on linking.
    pub exact: bool,
    /// Files on their way to its panes, by pane, and what's said about them.
    pub transfers: HashMap<String, Transfer>,
    /// Uploads to take back there once it's linked again: the link dropped half way.
    leftovers: Vec<String>,
    /// Its accounts' plans and how much of each is used, as it last said.
    pub usage: Option<Vec<akyba_core::usage::Plan>>,
    /// Its automations with their runs, once asked for (Automations shows them).
    pub automations: Option<akyba_core::phone::remote::AutomationsThere>,
    /// What it is (`Mac mini`), as it said.
    pub model: Option<String>,
    /// The views listening to each of its roots; the root is watched while any listens.
    listeners: Vec<(String, async_channel::Sender<RootNews>)>,
    /// The conversation views following each of its panes, by pane: followed while any does.
    chats: Vec<(String, async_channel::Sender<ChatNews>)>,
    /// The pairing code it was added with, used once.
    code: Option<String>,
    link: Option<Rc<Link>>,
    /// Its repos some window shows: only their panes are opened here, and so sized for this Mac.
    shown: HashSet<String>,
    terminals: HashMap<String, RemotePane>,
    /// The link's own loop; dropping it stops it.
    _run: Task<()>,
}

/// What a linked Mac says about a followed pane's conversation.
#[derive(Clone, Debug)]
pub enum ChatNews {
    /// Its newest turns, in place of what was shown.
    Turns(Vec<akyba_core::phone::conversation::Turn>),
    /// Turns new or changed: each replaces the one with its id, or comes after the rest.
    Update(Vec<akyba_core::phone::conversation::Turn>),
    /// A picture asked for: its kind and base64, or none when it can't be had.
    Picture { id: String, mime: Option<String>, data: Option<String> },
}

/// A linked Mac's repo's issues, as its tracker gave them.
#[derive(Clone, Debug, Default)]
pub struct Issues {
    /// Its tracker's name; none when that Mac has none connected.
    pub tracker: Option<String>,
    pub tickets: Vec<akyba_core::phone::remote::TicketRow>,
    pub loading: bool,
    pub error: Option<String>,
}

/// What a linked Mac said about one of its roots, for the views showing it (Files, Changes and
/// the editor read through this, as they read this Mac's disk and git).
#[derive(Clone, Debug)]
pub enum RootNews {
    Listed {
        dir: String,
        entries: Vec<akyba_core::phone::repo_files::Entry>,
    },
    Text {
        path: String,
        text: String,
        version: String,
    },
    Written {
        path: String,
        version: String,
        text: Option<String>,
    },
    Changed(Vec<String>),
    Git(Box<akyba_core::phone::repo_files::GitState>),
    /// Its issues, assigned to you there.
    Tickets(Box<Issues>),
    /// Its open pull requests, or why there are none to show.
    PullRequests(Vec<akyba_core::phone::remote::PullRequest>, Option<String>),
    /// Something asked of it couldn't be done, in words.
    Failed(String),
}

/// A pane of the other Mac's, open here.
struct RemotePane {
    view: Entity<TerminalView>,
    /// Where its output goes as it arrives.
    output: async_channel::Sender<PtyEvent>,
    /// Carries what it asks (typing, its size) over the link.
    _task: Task<()>,
}

impl Machine {
    /// The terminal showing one of its panes, once it's open here.
    pub fn terminal(&self, pane: &str) -> Option<Entity<TerminalView>> {
        self.terminals.get(pane).map(|pane| pane.view.clone())
    }
}

/// Starts linking to every saved Mac. A spike links to another spike's server on loopback
/// (`AKYBA_LINK=[::1]:7392`), without the tailnet; or by a copied link, as if pasted
/// (`AKYBA_LINK=akyba://add?…`), whose host `AKYBA_LINK_TO=[::1]:7392` stands in for.
pub fn init(cx: &mut App) {
    let mut saved = load();
    let wanted = std::env::var("AKYBA_LINK").ok();
    let (pasted, address) = match wanted {
        Some(link) if link.starts_with("akyba://") => (Some(link), None),
        address => (None, address),
    };
    if let Some(address) = address
        && let Some((host, port)) = address.rsplit_once(':')
        && let Ok(port) = port.parse()
        && !saved.machines.iter().any(|machine| machine.host == host && machine.port == port)
    {
        saved.machines.push(Linked { name: "Mac".into(), host: host.to_owned(), port, token: None, id: None });
    }
    cx.set_global(Machines::default());
    for linked in saved.machines {
        add(linked, None, cx);
    }
    if let Some(Err(why)) = pasted.map(|link| add_from_link(&link, cx)) {
        eprintln!("akyba: the link wasn't taken: {why}");
    }
    look_nearby(cx);
}

/// Keeps the list of Macs with Akyba on the local network. A spike lists made-up ones instead
/// (`AKYBA_FAKE_NEARBY=Office:akyba-office.acme.ts.net`) and never browses.
fn look_nearby(cx: &mut App) {
    if let Ok(fake) = std::env::var("AKYBA_FAKE_NEARBY") {
        let nearby = fake
            .split(',')
            .filter_map(|entry| entry.split_once(':'))
            .map(|(name, host)| crate::bonjour::Found { name: name.to_owned(), host: host.to_owned(), port: 7377 })
            .collect();
        cx.global_mut::<Machines>().nearby = nearby;
        return;
    }
    if crate::spike::is_automated() {
        return;
    }
    let (tell, heard) = async_channel::unbounded();
    let Ok(daemon) = crate::bonjour::browse(move |name, found| {
        let _ = tell.try_send((name, found));
    }) else {
        return;
    };
    cx.spawn(async move |cx| {
        // Browsing goes on for as long as this listens.
        let _browsing = daemon;
        while let Ok((name, found)) = heard.recv().await {
            cx.update(|cx| {
                // Its own advert is this Mac, not another.
                let own = crate::phone::mac_name();
                cx.update_global::<Machines, _>(|machines, _| {
                    machines.nearby.retain(|known| known.name != name);
                    if let Some(found) = found.filter(|found| found.name != own) {
                        machines.nearby.push(found);
                    }
                });
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// The Macs found nearby that aren't linked yet.
pub fn unlinked_nearby(cx: &App) -> Vec<crate::bonjour::Found> {
    let Some(machines) = cx.try_global::<Machines>() else { return Vec::new() };
    machines
        .nearby
        .iter()
        .filter(|found| !machines.list.iter().any(|machine| machine.saved.host == found.host))
        .cloned()
        .collect()
}

/// Links to a Mac from its link (Settings → Phone's, `akyba://add?…`); why not, in words.
pub fn add_from_link(link: &str, cx: &mut App) -> Result<(), String> {
    let invitation =
        akyba_core::machines::Invitation::read(link).ok_or("Paste the link from Settings → Phone on the other Mac.")?;
    let known = cx.try_global::<Machines>().is_some_and(|machines| {
        machines
            .list
            .iter()
            .any(|machine| machine.saved.host == invitation.host && machine.saved.port == invitation.port)
    });
    if known {
        return Err(format!("{} is linked already.", invitation.name));
    }
    let linked = Linked { name: invitation.name, host: invitation.host, port: invitation.port, token: None, id: None };
    add(linked, invitation.code, cx);
    Ok(())
}

/// Unlinks a Mac: its panes leave this one, and it's forgotten here. It still lists this Mac
/// until it's removed there too.
pub fn remove(key: u64, cx: &mut App) {
    cx.update_global::<Machines, _>(|machines, _| machines.list.retain(|machine| machine.key != key));
    save(cx);
    cx.refresh_windows();
}

/// Links to a Mac: kept, and connected to at once; with its pairing code, it lets this Mac in
/// without anyone clicking Allow there.
pub fn add(linked: Linked, code: Option<String>, cx: &mut App) {
    // The same Mac at the same address is the one already there, with what's new about it.
    let already = cx
        .global::<Machines>()
        .list
        .iter()
        .find(|machine| machine.saved.host == linked.host && machine.saved.port == linked.port)
        .map(|machine| machine.key);
    if let Some(key) = already {
        with(key, cx, |machine, _| {
            if linked.token.is_some() {
                machine.saved.token.clone_from(&linked.token);
            }
            if code.is_some() {
                machine.code.clone_from(&code);
            }
        });
        save(cx);
        return;
    }
    let key = cx.global::<Machines>().next + 1;
    let run = cx.spawn(async move |cx| run(key, cx).await);
    cx.update_global::<Machines, _>(|machines, _| {
        machines.next = key;
        machines.list.push(Machine {
            key,
            saved: linked,
            standing: Standing::Connecting,
            repos: Vec::new(),
            panes: Vec::new(),
            stats: None,
            model: None,
            listeners: Vec::new(),
            chats: Vec::new(),
            automations: None,
            exact: false,
            transfers: HashMap::new(),
            leftovers: Vec::new(),
            usage: None,
            attempts: HashMap::new(),
            simulators: None,
            sim_watchers: HashMap::new(),
            accounts: std::collections::BTreeMap::new(),
            code,
            link: None,
            shown: HashSet::new(),
            terminals: HashMap::new(),
            _run: run,
        });
    });
    save(cx);
}

/// Shows a machine's repo in a window (`shown`), or stops: its panes open here, sized for this
/// Mac, only while it shows.
pub fn show(key: u64, repo: &str, shown: bool, cx: &mut App) {
    with(key, cx, |machine, _| {
        if shown {
            machine.shown.insert(repo.to_owned());
        } else {
            machine.shown.remove(repo);
        }
    });
    open_panes(key, cx);
}

/// The window showing linked Macs' panes came to the front (`true`) or left it: they take this
/// Mac's size again, or go back to their own, as a phone's panes do when it goes to the background.
pub fn in_front(front: bool, cx: &mut App) {
    let Some(machines) = cx.try_global::<Machines>() else { return };
    let mut said = Vec::new();
    for machine in &machines.list {
        for (pane, open) in &machine.terminals {
            let message = if front {
                let size = open.view.read(cx).terminal().size();
                FromPhone::Resize { pane: pane.clone(), cols: size.cols, rows: size.rows }
            } else {
                FromPhone::Release { pane: pane.clone() }
            };
            said.push((machine.key, message));
        }
    }
    for (key, message) in said {
        send(key, &message, cx);
    }
}

/// The states of every pane on every linked Mac, for the title bar's counts.
pub fn states(cx: &App) -> Vec<AgentState> {
    cx.try_global::<Machines>().map_or_else(Vec::new, |machines| {
        machines.list.iter().flat_map(|machine| machine.panes.iter().map(remote::Pane::state)).collect()
    })
}

/// Runs a machine's link for as long as Akyba does: connects, talks, and connects again after a
/// wait whenever it drops, until the machine is removed or refuses.
async fn run(key: u64, cx: &mut AsyncApp) {
    let mut attempt = 0;
    loop {
        let Some((linked, code, this_mac)) = cx.update(|cx| {
            let code = with(key, cx, |machine, _| machine.code.take()).flatten();
            let machine = machine(key, cx)?;
            (machine.standing != Standing::Refused).then(|| (machine.saved.clone(), code, crate::phone::mac_name()))
        }) else {
            return;
        };
        set_standing(key, Standing::Connecting, cx);
        let node = cx.update(|cx| crate::phone::node(cx));
        let (host, port) = (linked.host.clone(), linked.port);
        let opened = cx.background_spawn(async move { open(&host, port, node.as_deref()) }).await;
        let (link, incoming) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                set_standing(key, Standing::Away(error), cx);
                cx.background_executor().timer(remote::retry_after(attempt)).await;
                attempt += 1;
                continue;
            }
        };
        attempt = 0;
        let link = Rc::new(link);
        cx.update(|cx| with(key, cx, |machine, _| machine.link = Some(Rc::clone(&link))));
        let mut greeting = Greeting { this_mac, token: linked.token, code };
        cx.update(|cx| apply(key, greeting.opening(), cx));
        while let Ok(incoming) = incoming.recv().await {
            match incoming {
                Incoming::Text(text) => {
                    let Some(message) = remote::read(&text) else { continue };
                    let steps = greeting.heard(&message);
                    cx.update(|cx| {
                        apply(key, steps, cx);
                        heard(key, message, cx);
                    });
                }
                Incoming::Binary(bytes) => cx.update(|cx| screen(key, &bytes, cx)),
                Incoming::Closed => break,
            }
        }
        // Its panes close here; they open again, from a fresh screen, once it's back.
        cx.update(|cx| {
            with(key, cx, |machine, _| {
                machine.link = None;
                machine.transfers.values_mut().for_each(Transfer::link_dropped);
                machine.terminals.clear();
                machine.panes.clear();
                machine.repos.clear();
                if machine.standing != Standing::Refused {
                    machine.standing = Standing::Away("The link dropped.".into());
                }
            });
            cx.refresh_windows();
        });
        cx.background_executor().timer(remote::retry_after(0)).await;
    }
}

/// Opens the link: over Akyba's own tailnet node, or for a spike straight to loopback. Blocks.
fn open(
    host: &str,
    port: u16,
    node: Option<&akyba_tailscale::Node>,
) -> Result<(Link, async_channel::Receiver<Incoming>), String> {
    let opened = if std::env::var_os("AKYBA_LINK").is_some() {
        let address = std::env::var("AKYBA_LINK_TO").unwrap_or_else(|_| format!("{host}:{port}"));
        std::net::TcpStream::connect(&address).and_then(|stream| Link::open(stream, &address))
    } else {
        let node = node.ok_or("Turn on Tailscale in Settings → Phone to reach other Macs.")?;
        node.dial(host, port).and_then(|stream| Link::open(stream, host))
    };
    opened.map_err(|_| "Can't reach it right now.".to_owned())
}

/// A pairing code lets this Mac in at once. One that was used or has run out doesn't, and the other
/// Mac asks someone there instead: not in after a few seconds, that's what this one says it waits for.
fn doubt_code(key: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(4)).await;
        cx.update(|cx| {
            let still = cx.try_global::<Machines>().is_some_and(|machines| {
                machines.list.iter().any(|machine| machine.key == key && machine.standing == Standing::Connecting)
            });
            if still {
                set_standing_now(key, Standing::Asking, cx);
            }
        });
    })
    .detach();
}

/// Does what the greeting decided.
fn apply(key: u64, steps: Vec<Step>, cx: &mut App) {
    for step in steps {
        match step {
            Step::Send(message) => send(key, &message, cx),
            Step::Keep(token) => {
                with(key, cx, |machine, _| machine.saved.token = Some(token));
                save(cx);
            }
            Step::Forget => {
                with(key, cx, |machine, _| machine.saved.token = None);
                save(cx);
            }
            Step::Stand(standing) => {
                if standing == Standing::Connecting {
                    doubt_code(key, cx);
                }
                set_standing_now(key, standing, cx);
            }
            Step::Welcomed { name, machine: which, exact } => {
                let id = which.as_ref().map(|which| which.id.clone());
                let leftovers = with(key, cx, |machine, _| {
                    machine.saved.name = name;
                    machine.exact = exact;
                    machine.model = which.as_ref().and_then(|which| which.model.clone());
                    if let Some(which) = which {
                        machine.saved.id = Some(which.id);
                    }
                    std::mem::take(&mut machine.leftovers)
                });
                take_back(key, leftovers.unwrap_or_default(), cx);
                // Conversations followed before the link dropped are followed again.
                let followed: Vec<String> = with(key, cx, |machine, _| {
                    machine.chats.retain(|(_, listener)| !listener.is_closed());
                    let mut panes: Vec<String> = machine.chats.iter().map(|(pane, _)| pane.clone()).collect();
                    panes.dedup();
                    panes
                })
                .unwrap_or_default();
                for pane in followed {
                    send(key, &FromPhone::Chat { pane, follow: true }, cx);
                }
                // The same Mac saved before at another address (added again by its name on the
                // network, say) is this one now: one chip, one set of tabs.
                if let Some(id) = id {
                    cx.update_global::<Machines, _>(|machines, _| {
                        machines.list.retain(|machine| machine.key == key || machine.saved.id.as_ref() != Some(&id));
                    });
                }
                save(cx);
            }
        }
    }
}

/// What the other Mac said beyond pairing.
fn heard(key: u64, message: FromMac, cx: &mut App) {
    if std::env::var_os("AKYBA_LINK_DEBUG").is_some() && !matches!(message, FromMac::Panes { .. } | FromMac::Stats(_)) {
        eprintln!("link: {message:?}");
    }
    match message {
        FromMac::Panes { repos, panes, accounts, .. } => {
            let calls = with(key, cx, |machine, _| {
                let calls = remote::calling(&machine.panes, &panes);
                machine.repos = repos;
                machine.panes = panes;
                machine.accounts = accounts;
                calls
            })
            .unwrap_or_default();
            machine_transfer::panes_changed(key, cx);
            tell_person(key, &calls, cx);
            open_panes(key, cx);
        }
        FromMac::Closed { pane } => {
            with(key, cx, |machine, _| {
                if let Some(closed) = machine.terminals.remove(&pane) {
                    let _ = closed.output.try_send(PtyEvent::Exited(None));
                }
            });
        }
        FromMac::UploadReady { ref upload }
        | FromMac::Uploaded { ref upload, .. }
        | FromMac::UploadFailed { ref upload, .. } => {
            // What's said about a file changes its own strip, which redraws as it needs to.
            if let Some(machine) = self::machine(key, cx) {
                machine.transfers.values().for_each(|transfer| transfer.hear(upload, &message));
            }
            return;
        }
        FromMac::Stats(stats) => {
            with(key, cx, |machine, _| machine.stats = Some(stats));
        }
        FromMac::Simulators { mut simulators, control } => {
            for simulator in &mut simulators {
                simulator.machine = Some(key);
            }
            with(key, cx, |machine, _| machine.simulators = Some((simulators, control)));
        }
        FromMac::Attempts { repo, groups } => {
            with(key, cx, |machine, _| {
                machine.attempts.insert(repo, groups);
            });
        }
        FromMac::Usage { plans } => {
            with(key, cx, |machine, _| machine.usage = Some(plans));
        }
        FromMac::Chat { pane, turns } => {
            let turns = turns.iter().filter_map(akyba_core::phone::conversation::Turn::from_json).collect();
            tell_chats(key, &pane, &ChatNews::Turns(turns), cx);
        }
        FromMac::ChatUpdate { pane, turns } => {
            let turns = turns.iter().filter_map(akyba_core::phone::conversation::Turn::from_json).collect();
            tell_chats(key, &pane, &ChatNews::Update(turns), cx);
        }
        FromMac::Image { pane, id, mime, data } => {
            tell_chats(key, &pane, &ChatNews::Picture { id, mime, data }, cx);
        }
        FromMac::Failed { message } => {
            // Not tagged with what it answers: whoever listens shows it if it was waiting.
            tell_listeners(key, None, &RootNews::Failed(message), cx);
        }
        FromMac::Files { root, dir, entries, .. } => {
            tell_listeners(key, Some(&root), &RootNews::Listed { dir, entries }, cx);
        }
        FromMac::FileText { root, path, text, version } => {
            tell_listeners(key, Some(&root), &RootNews::Text { path, text, version }, cx);
        }
        FromMac::FileWritten { root, path, version, text } => {
            tell_listeners(key, Some(&root), &RootNews::Written { path, version, text }, cx);
        }
        FromMac::AutomationBook { book, described, open } => {
            let there = akyba_core::phone::remote::automations(&book, &described, open);
            with(key, cx, |machine, _| machine.automations = Some(there));
        }
        FromMac::Tickets { repo, tracker, tickets, loading, error } => {
            let issues = Issues { tracker, tickets, loading, error };
            tell_listeners(key, Some(&repo), &RootNews::Tickets(Box::new(issues)), cx);
        }
        FromMac::PullRequests { repo, items, error } => {
            tell_listeners(key, Some(&repo), &RootNews::PullRequests(items, error), cx);
        }
        FromMac::FilesChanged { root, paths } => tell_listeners(key, Some(&root), &RootNews::Changed(paths), cx),
        FromMac::GitState { root, state } => tell_listeners(key, Some(&root), &RootNews::Git(Box::new(state)), cx),
        _ => return,
    }
    cx.refresh_windows();
}

/// A macOS notification for each of the other Mac's panes that newly needs the person, named
/// with the Mac, while Akyba is in the background and notifications are on: as for this Mac's.
fn tell_person(key: u64, calls: &[(String, AgentState)], cx: &App) {
    if calls.is_empty() || cx.active_window().is_some() || !settings::load().notifications {
        return;
    }
    let Some(machine) = machine(key, cx) else { return };
    for (id, state) in calls {
        let Some(pane) = machine.panes.iter().find(|pane| pane.id == *id) else { continue };
        let on = &machine.saved.name;
        let (title, fallback, sound) = match state {
            AgentState::NeedsYou => (format!("{} on {on} needs you", pane.name), "Waiting for your answer", true),
            AgentState::Error => (format!("{} on {on} stopped", pane.name), "The turn failed", true),
            _ => (format!("{} on {on} is done", pane.name), "Your turn", false),
        };
        let body = pane.waiting.as_ref().map(|waiting| waiting.text.clone()).filter(|text| !text.is_empty());
        crate::notify::post(&format!("machine-{key}-{id}"), &title, body.as_deref().unwrap_or(fallback), sound);
    }
}

/// A pane's screen, as it comes: to the terminal showing it here.
fn screen(key: u64, bytes: &[u8], cx: &mut App) {
    let Some((pane, bytes)) = protocol::unframe(bytes) else { return };
    let Some(machine) = machine(key, cx) else { return };
    // A simulator's screen, to whoever watches it here.
    if let Some(udid) = akyba_core::phone::simulators::udid_of_frame(pane) {
        if let Some(watcher) = machine.sim_watchers.get(udid) {
            let _ = watcher.try_send(bytes.to_vec());
        }
        return;
    }
    if std::env::var_os("AKYBA_LINK_DEBUG").is_some() {
        eprintln!("link: {} bytes for {pane}, open: {}", bytes.len(), machine.terminals.contains_key(pane));
    }
    if let Some(open) = machine.terminals.get(pane) {
        let _ = open.output.try_send(PtyEvent::Output(bytes.to_vec()));
    }
}

/// Opens here the panes of the repos a window shows, and closes the rest. One with files on their way
/// stays open until they're there: a pane takes a paste only from who has it open.
pub fn open_panes(key: u64, cx: &mut App) {
    let Some(machine) = machine(key, cx) else { return };
    if machine.link.is_none() {
        return;
    }
    let sending = |pane: &str| machine.transfers.get(pane).is_some_and(Transfer::is_under_way);
    let wanted: Vec<String> = machine
        .panes
        .iter()
        .filter(|pane| machine.shown.contains(&pane.repo) || sending(&pane.id))
        .map(|pane| pane.id.clone())
        .collect();
    let gone: Vec<String> = machine.terminals.keys().filter(|pane| !wanted.contains(pane)).cloned().collect();
    let new: Vec<String> = wanted.into_iter().filter(|pane| !machine.terminals.contains_key(pane)).collect();
    for pane in gone {
        send(key, &FromPhone::Detach { pane: pane.clone() }, cx);
        with(key, cx, |machine, _| machine.terminals.remove(&pane));
    }
    for pane in new {
        let opened = open_pane(key, pane.clone(), cx);
        with(key, cx, |machine, _| machine.terminals.insert(pane, opened));
    }
}

/// A terminal for one of the other Mac's panes. It asks for the pane's screen at once, at a
/// terminal's usual size, and takes its own size as soon as it's laid out.
fn open_pane(key: u64, pane: String, cx: &mut App) -> RemotePane {
    let size = GridSize { cols: 80, rows: 24 };
    let (terminal, output, ends) = Terminal::remote(size);
    let view = cx.new(|cx| TerminalView::new(terminal, output, Path::new("/"), cx));
    let id = pane.clone();
    cx.subscribe(&view, move |_, event, cx| {
        if let TerminalViewEvent::Files(files) = event {
            machine_transfer::send(key, &id, files.clone(), cx);
        }
    })
    .detach();
    send(key, &FromPhone::Attach { pane: pane.clone(), cols: size.cols, rows: size.rows }, cx);
    let task = cx.spawn(async move |cx| {
        while let Ok(request) = ends.requests.recv().await {
            let message = match request {
                ToRemote::Input(bytes) => {
                    cx.update(|cx| {
                        if let Some(link) = machine(key, cx).and_then(|machine| machine.link.clone()) {
                            link.send_binary(protocol::frame(&pane, &bytes));
                        }
                    });
                    continue;
                }
                ToRemote::Resize(size) => FromPhone::Resize { pane: pane.clone(), cols: size.cols, rows: size.rows },
                ToRemote::Detach => FromPhone::Detach { pane: pane.clone() },
            };
            let detached = matches!(message, FromPhone::Detach { .. });
            cx.update(|cx| send(key, &message, cx));
            if detached {
                break;
            }
        }
    });
    RemotePane { view, output: ends.output, _task: task }
}

fn send(key: u64, message: &FromPhone, cx: &App) {
    say(key, message, cx);
}

/// Sends a message to a linked Mac; `false` when the link is gone.
pub fn say(key: u64, message: &FromPhone, cx: &App) -> bool {
    let Some(link) = machine(key, cx).and_then(|machine| machine.link.clone()) else { return false };
    serde_json::to_string(message).is_ok_and(|json| link.send_text(json))
}

/// Sends bytes to a linked Mac, framed (`protocol::frame`); `false` when the link is gone.
pub fn say_bytes(key: u64, frame: Vec<u8>, cx: &App) -> bool {
    machine(key, cx).and_then(|machine| machine.link.clone()).is_some_and(|link| link.send_binary(frame))
}

/// Has a linked Mac remove uploads, what arrived of them too; kept for when it's linked again while
/// it isn't.
pub fn take_back(key: u64, uploads: Vec<String>, cx: &mut App) {
    for upload in uploads {
        if !say(key, &FromPhone::UploadRemove { upload: upload.clone() }, cx) {
            with(key, cx, |machine, _| machine.leftovers.push(upload));
        }
    }
}

fn set_standing(key: u64, standing: Standing, cx: &mut AsyncApp) {
    cx.update(|cx| set_standing_now(key, standing, cx));
}

fn set_standing_now(key: u64, standing: Standing, cx: &mut App) {
    with(key, cx, |machine, _| machine.standing = standing);
    cx.refresh_windows();
}

fn machine(key: u64, cx: &App) -> Option<&Machine> {
    cx.try_global::<Machines>()?.list.iter().find(|machine| machine.key == key)
}

/// Changes a machine, if it's still linked.
pub fn with<R>(key: u64, cx: &mut App, change: impl FnOnce(&mut Machine, &mut App) -> R) -> Option<R> {
    cx.has_global::<Machines>().then_some(())?;
    cx.update_global::<Machines, _>(|machines, cx| {
        machines.list.iter_mut().find(|machine| machine.key == key).map(|machine| change(machine, cx))
    })
}

/// Where the linked Macs are kept. Their tokens are in it, so only you can read it.
fn file() -> Option<std::path::PathBuf> {
    settings::data_dir().map(|dir| dir.join("machines.json"))
}

fn load() -> Saved {
    file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

fn save(cx: &App) {
    let Some(path) = file() else { return };
    let Some(machines) = cx.try_global::<Machines>() else { return };
    let saved = Saved { machines: machines.list.iter().map(|machine| machine.saved.clone()).collect() };
    let Ok(json) = serde_json::to_string_pretty(&saved) else { return };
    cx.background_spawn(async move {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let opened = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path);
        if let Ok(mut file) = opened {
            let _ = file.write_all(json.as_bytes());
        }
    })
    .detach();
}

/// Where a link stands, in a line for an empty grid.
pub fn standing_words(name: &str, standing: &Standing) -> String {
    match standing {
        Standing::Connecting | Standing::Linked => format!("Reaching {name}…"),
        Standing::Asking => format!("Waiting for someone at {name} to allow this Mac."),
        Standing::Refused => format!("{name} didn't allow this Mac."),
        Standing::Away(why) => format!("{name} is away. {why}"),
    }
}

/// Tells a linked Mac something about one of its panes (answer it, close it).
pub fn tell(key: u64, message: &FromPhone, cx: &App) {
    send(key, message, cx);
}

/// Hands a message to a linked Mac's pane as if typed there, with Return. A pane takes one only from
/// who has it open or follows its conversation, so one that isn't open here is followed as long as
/// that takes.
pub fn message(key: u64, pane: &str, text: String, cx: &App) {
    let open = machine(key, cx).is_some_and(|machine| machine.terminals.contains_key(pane)) || followed(key, pane, cx);
    let follow = |follow| send(key, &FromPhone::Chat { pane: pane.to_owned(), follow }, cx);
    if !open {
        follow(true);
    }
    send(key, &FromPhone::Paste { pane: pane.to_owned(), text, submit: true, uploads: Vec::new() }, cx);
    if !open {
        follow(false);
    }
}

/// Follows one of a linked Mac's panes' conversation: what it says comes to the receiver. It's
/// followed while anyone listens, and followed again when the link comes back.
pub fn follow_chat(key: u64, pane: &str, cx: &mut App) -> async_channel::Receiver<ChatNews> {
    let (tell, heard) = async_channel::unbounded();
    let first = with(key, cx, |machine, _| {
        machine.chats.retain(|(_, listener)| !listener.is_closed());
        let first = !machine.chats.iter().any(|(followed, _)| followed == pane);
        machine.chats.push((pane.to_owned(), tell));
        first
    });
    if first == Some(true) {
        send(key, &FromPhone::Chat { pane: pane.to_owned(), follow: true }, cx);
    }
    heard
}

/// Asks a linked Mac for a picture from a pane's conversation; it comes as `ChatNews::Picture`.
pub fn ask_picture(key: u64, pane: &str, id: &str, cx: &App) {
    send(key, &FromPhone::Image { pane: pane.to_owned(), id: id.to_owned() }, cx);
}

/// Hands what a linked Mac said about a pane's conversation to whoever follows it; with nobody
/// left, it's no longer followed.
fn tell_chats(key: u64, pane: &str, news: &ChatNews, cx: &mut App) {
    let nobody = with(key, cx, |machine, _| {
        machine.chats.retain(|(followed, listener)| followed != pane || listener.try_send(news.clone()).is_ok());
        !machine.chats.iter().any(|(followed, _)| followed == pane)
    });
    if nobody == Some(true) {
        send(key, &FromPhone::Chat { pane: pane.to_owned(), follow: false }, cx);
    }
}

/// Whether some view here follows a linked Mac's pane's conversation.
fn followed(key: u64, pane: &str, cx: &App) -> bool {
    machine(key, cx).is_some_and(|machine| {
        machine.chats.iter().any(|(followed, listener)| followed == pane && !listener.is_closed())
    })
}

/// Listens to what a linked Mac says about one of its roots; it's watched (changes come by
/// themselves) while anyone listens. Dropping the receiver stops listening.
pub fn listen(key: u64, root: &str, cx: &mut App) -> async_channel::Receiver<RootNews> {
    let (tell, heard) = async_channel::unbounded();
    let first = with(key, cx, |machine, _| {
        machine.listeners.retain(|(_, listener)| !listener.is_closed());
        let first = !machine.listeners.iter().any(|(watched, _)| watched == root);
        machine.listeners.push((root.to_owned(), tell));
        first
    })
    .unwrap_or(false);
    if first {
        send(key, &FromPhone::WatchFiles { root: root.to_owned(), watch: true }, cx);
    }
    heard
}

/// Stops watching a root once nobody listens to it any more.
pub fn unlisten(key: u64, root: &str, cx: &mut App) {
    let unwatched = with(key, cx, |machine, _| {
        machine.listeners.retain(|(_, listener)| !listener.is_closed());
        !machine.listeners.iter().any(|(watched, _)| watched == root)
    })
    .unwrap_or(false);
    if unwatched {
        send(key, &FromPhone::WatchFiles { root: root.to_owned(), watch: false }, cx);
    }
}

fn tell_listeners(key: u64, root: Option<&str>, news: &RootNews, cx: &mut App) {
    with(key, cx, |machine, _| {
        machine.listeners.retain(|(_, listener)| !listener.is_closed());
        for (watched, listener) in &machine.listeners {
            if root.is_none_or(|root| root == watched) {
                let _ = listener.try_send(news.clone());
            }
        }
    });
}

/// Every linked Mac that's linked now, by key and name.
pub fn linked(cx: &App) -> Vec<(u64, String)> {
    cx.try_global::<Machines>()
        .map(|machines| {
            machines
                .list
                .iter()
                .filter(|machine| machine.standing == Standing::Linked)
                .map(|machine| (machine.key, machine.saved.name.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The simulators booted on every linked Mac, as each last said, with the Mac's name.
pub fn simulators_there(cx: &App) -> Vec<(String, akyba_core::phone::simulators::Simulator)> {
    let Some(machines) = cx.try_global::<Machines>() else { return Vec::new() };
    machines
        .list
        .iter()
        .filter(|machine| machine.standing == Standing::Linked)
        .flat_map(|machine| {
            let booted = machine.simulators.as_ref().map(|(simulators, _)| simulators.clone()).unwrap_or_default();
            booted.into_iter().map(|simulator| (machine.saved.name.clone(), simulator))
        })
        .collect()
}

/// Asks every linked Mac which simulators are booted there.
pub fn ask_all_simulators(cx: &mut App) {
    for (key, _) in linked(cx) {
        ask_simulators(key, cx);
    }
}

/// A linked Mac's name, by its key.
pub fn name_of(key: u64, cx: &App) -> Option<String> {
    get(key, cx).map(|machine| machine.saved.name.clone())
}

/// Asks a linked Mac which simulators are booted there; `simulators` has them once it says.
pub fn ask_simulators(key: u64, cx: &mut App) {
    send(key, &FromPhone::Simulators, cx);
}

/// Watches a linked Mac's simulator: its screens come as JPEG, at most `width` pixels wide, until
/// `unwatch_simulator`.
pub fn watch_simulator(key: u64, udid: &str, width: Option<u32>, cx: &mut App) -> async_channel::Receiver<Vec<u8>> {
    let (tell, heard) = async_channel::bounded(2);
    with(key, cx, |machine, _| machine.sim_watchers.insert(udid.to_owned(), tell));
    send(key, &FromPhone::Sim { udid: udid.to_owned(), watch: true, width }, cx);
    heard
}

/// Stops watching a linked Mac's simulator.
pub fn unwatch_simulator(key: u64, udid: &str, cx: &mut App) {
    with(key, cx, |machine, _| machine.sim_watchers.remove(udid));
    send(key, &FromPhone::Sim { udid: udid.to_owned(), watch: false, width: None }, cx);
}

/// Touches a linked Mac's simulator: a tap, swipe, button or text, in its points.
pub fn touch_simulator(key: u64, udid: &str, input: akyba_core::phone::simulators::Input, cx: &mut App) {
    send(key, &FromPhone::SimInput { udid: udid.to_owned(), input }, cx);
}

/// A linked Mac, to read.
pub fn get(key: u64, cx: &App) -> Option<&Machine> {
    machine(key, cx)
}
