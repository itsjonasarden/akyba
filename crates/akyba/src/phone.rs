//! The Phone feature in the app: the server phones reach Akyba through, and what it answers them.
//! It runs while Settings → Devices has it on (or `AKYBA_PHONE=1` in spikes).
//!
//! A phone is heard only once it shows the token it got when the person at the Mac allowed it
//! (`akyba_core::phone::pairing`); until then it can only ask. One asks at a time. Once allowed, it sees the repos and panes of every window, kept up to date; opens a pane to get its
//! screen and then its output; types and pastes into the panes it has open; answers an agent's
//! permission; and opens new panes (`akyba_core::phone::protocol`).

pub mod agents;
pub mod assistants;
pub mod bonjour;
pub mod data;
pub mod files;
pub mod presence;
pub mod simulators;
pub mod upload;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use akyba_core::channel::Channel;
use akyba_core::grid::layout::TabId;
use akyba_core::phone::pairing::{self, Devices};
use akyba_core::phone::protocol::{self, FromPhone, ToPhone};
use akyba_core::phone::stats::{self, Machine, Report, Stats};
use akyba_core::phone::{push, quiet};
use akyba_phone::{ClientId, Event, Server};
use akyba_terminal::terminal::GridSize;
use akyba_terminal::view::{Tap, TerminalView};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, BorrowAppContext as _, Entity, Global, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Task, div,
};

use crate::theme::TypeScale as _;
use crate::workspace::{self, PhoneAction, PhonePane, Workspace};
use crate::{chrome, settings, theme};

/// What a browser sees at the server's address, which starts with `akyba_phone::GREETING`: the phone
/// talks to it through Akyba for iPhone.
const PAGE: &str = "Akyba listens here for Akyba on your iPhone.";

/// How often the pane list is looked at for changes while a phone is connected: often enough that
/// an agent asking for you shows on the phone at once, rarely enough to cost nothing.
const LIST_EVERY: Duration = Duration::from_millis(500);

/// What Settings → Devices shows, and the server while it runs.
pub struct PhoneState {
    /// The phones allowed, shared with the server while it runs.
    devices: Rc<RefCell<Devices>>,
    /// The code Settings shows, shared with the server: a phone that has it is allowed at once.
    code: Rc<RefCell<pairing::PairingCode>>,
    /// The dev servers each pane runs, by pane id: their ports, found every few seconds while the
    /// tailnet runs.
    servers: HashMap<String, Vec<u16>>,
    /// Each pane's agent's model and context, by pane id, looked at every few seconds.
    statuses: HashMap<String, akyba_core::phone::status::Status>,
    /// The Mac's name, which phones show.
    mac: String,
    pub status: Status,
    /// Akyba's own Tailscale node, for Settings: signing in, then the name phones reach.
    pub tailscale: akyba_tailscale::State,
    pub sign_in: SignIn,
    running: Option<Running>,
}

/// Signing this Mac in to the person's Tailscale account, and out of it.
#[derive(Default)]
pub struct SignIn {
    pub pressed: Pressed,
    /// Since when the node starts.
    since: Option<std::time::Instant>,
    /// Why the node can't be reached through, in words.
    pub problem: Option<String>,
    /// Signed in before: switched off isn't the same as never connected.
    pub before: bool,
    pub signing_out: bool,
    /// Signed out here, but Tailscale couldn't be told: the name it still lists this Mac by.
    pub left_behind: Option<String>,
    /// Closes once the node started last is gone, so the next never shares its folder with it.
    gone: Option<async_channel::Receiver<()>>,
}

/// Whether someone pressed Connect since Akyba started: only then does a browser open.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Pressed {
    #[default]
    No,
    /// Waiting for the sign-in page's address.
    Yes,
    /// The sign-in page was opened.
    Opened,
}

impl SignIn {
    /// Starting takes longer than it does on a Mac that's online.
    pub fn is_slow(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed() > Duration::from_secs(20))
    }
}

impl Global for PhoneState {}

/// Whether phones can reach Akyba, in words Settings shows.
#[derive(Clone, PartialEq, Eq)]
pub enum Status {
    Off,
    /// Listening at this address.
    Listening(String),
    /// Turned on, but it couldn't listen: why.
    Unreachable(String),
}

/// The server and the tasks serving it; dropping them stops it.
struct Running {
    phones: Rc<Phones>,
    /// Akyba's own Tailscale node, while it runs: phones on the person's tailnet come in through it.
    node: Option<OpenNode>,
    _tasks: Vec<Task<()>>,
    /// Says goodbye on Bonjour when Akyba quits.
    _quit: gpui_kit::Subscription,
}

/// The node, and what closes when it's gone; in this order, as they drop.
struct OpenNode {
    node: Arc<akyba_tailscale::Node>,
    _gone: async_channel::Sender<()>,
}

/// A phone allowed to connect, for Settings.
pub struct Allowed {
    pub id: String,
    pub name: String,
    pub paired_at: i64,
    pub kind: pairing::DeviceKind,
    /// Connected now.
    pub here: bool,
    pub last_here: Option<i64>,
    pub machine: Option<String>,
    pub host: Option<String>,
}

impl PhoneState {
    /// The pairing code to show now, made when first asked and again once used or expired.
    pub fn pairing_code(&self) -> Option<String> {
        self.code.borrow_mut().current(crate::git::worktrees_view::now()).map(str::to_owned)
    }

    /// The link the QR code in Settings holds, while phones can reach this Mac on the tailnet.
    pub fn add_link(&self) -> Option<String> {
        let akyba_tailscale::State::Running { name, .. } = &self.tailscale else { return None };
        if !matches!(self.status, Status::Listening(_)) {
            return None;
        }
        let code = self.pairing_code()?;
        Some(akyba_core::phone::add::link(name, akyba_phone::DEFAULT_PORT, &self.mac, &code))
    }

    pub fn allowed(&self) -> Vec<Allowed> {
        let here: HashSet<String> = self
            .running
            .as_ref()
            .map(|running| running.phones.trusted.borrow().values().cloned().collect())
            .unwrap_or_default();
        self.devices
            .borrow()
            .devices
            .iter()
            .map(|device| Allowed {
                id: device.id.clone(),
                name: device.name.clone(),
                paired_at: device.paired_at,
                kind: device.kind,
                here: here.contains(&device.id),
                last_here: device.last_here,
                machine: device.machine.clone(),
                host: device.host.clone(),
            })
            .collect()
    }
}

/// Reads the Mac's name and the allowed phones, then starts the server if Settings (or a spike,
/// `AKYBA_PHONE=1`) has it on.
pub fn start(on: bool, cx: &mut App) {
    // A process and a file: off the main thread.
    let read = cx.background_spawn(async {
        // The log an Akyba before 0.7 left could be read by others, with a sign-in link in it.
        if let Some(Err(error)) = settings::data_dir().map(|dir| akyba_tailscale::tidy_log(&dir.join("tailscale"))) {
            eprintln!("Phone: couldn't tidy Tailscale's log: {error}");
        }
        let before = signed_in_mark().is_some_and(|mark| mark.exists());
        (mac_name(), load_devices(), before)
    });
    cx.spawn(async move |cx| {
        let (mac, devices, before) = read.await;
        cx.update(|cx| {
            cx.set_global(PhoneState {
                devices: Rc::new(RefCell::new(devices)),
                code: Rc::default(),
                servers: HashMap::new(),
                statuses: HashMap::new(),
                mac,
                status: Status::Off,
                tailscale: akyba_tailscale::State::Stopped,
                sign_in: SignIn { before, ..SignIn::default() },
                running: None,
            });
            set_enabled(on || std::env::var_os("AKYBA_PHONE").is_some(), cx);
            spike_forget(cx);
        });
    })
    .detach();
}

/// Starts or stops the server. Stopping lets every phone go and gives their panes back.
pub fn set_enabled(on: bool, cx: &mut App) {
    if !cx.has_global::<PhoneState>() {
        return;
    }
    let running = cx.global_mut::<PhoneState>().running.take();
    if let Some(mut running) = running {
        running.phones.let_go(cx);
        // Closing the node says goodbye to Tailscale, which can take a moment.
        if let Some(open) = running.node.take() {
            cx.background_spawn(async move {
                open.node.close();
                drop(open);
            })
            .detach();
        }
    }
    let state = cx.global_mut::<PhoneState>();
    state.tailscale = akyba_tailscale::State::Stopped;
    state.sign_in.problem = None;
    if !on {
        state.sign_in.pressed = Pressed::No;
    }
    let status = if on { serve(cx) } else { Status::Off };
    cx.update_global::<PhoneState, _>(|state, _| state.status = status);
}

/// Connect was pressed: the sign-in page opens in the browser as soon as Tailscale gives its
/// address. The switch itself is the caller's, as a setting.
pub fn connect(cx: &mut App) {
    if !cx.has_global::<PhoneState>() {
        return;
    }
    cx.update_global::<PhoneState, _>(|state, _| {
        state.sign_in.pressed = Pressed::Yes;
        state.sign_in.left_behind = None;
    });
    open_sign_in(cx);
}

/// Opens the sign-in page if Connect was pressed and its address is known.
fn open_sign_in(cx: &mut App) {
    let state = cx.global::<PhoneState>();
    let akyba_tailscale::State::NeedsLogin { url: Some(url) } = &state.tailscale else { return };
    if state.sign_in.pressed != Pressed::Yes {
        return;
    }
    let url = url.clone();
    cx.update_global::<PhoneState, _>(|state, _| state.sign_in.pressed = Pressed::Opened);
    open_sign_in_page(&url, cx);
}

/// Opens Tailscale's sign-in page. The address comes over the network, so only a web page is
/// opened, and an automated run opens nothing.
pub fn open_sign_in_page(url: &str, cx: &App) {
    // A test's stand-in for Tailscale: visiting its page is all signing in takes.
    #[cfg(debug_assertions)]
    if std::env::var("AKYBA_TAILNET_CONTROL").is_ok_and(|control| url.starts_with(&control)) {
        let url = url.to_owned();
        return cx.background_spawn(async move { drop(ureq::get(&url).call()) }).detach();
    }
    if url.starts_with("https://") && !crate::spike::is_automated() {
        cx.open_url(url);
    }
}

/// Signs this Mac out of the person's Tailscale account, after which the caller switches the
/// feature off. The devices allowed and the Macs linked stay listed.
pub fn sign_out(cx: &mut App) {
    if !cx.has_global::<PhoneState>() {
        return;
    }
    let state = cx.global_mut::<PhoneState>();
    let name = match &state.tailscale {
        akyba_tailscale::State::Running { name, .. } => name.split('.').next().unwrap_or_default().to_owned(),
        _ => return,
    };
    let Some(open) = state.running.as_mut().and_then(|running| running.node.take()) else { return };
    let Some(folder) = node_folder() else { return };
    state.sign_in.signing_out = true;
    let signing_out = cx.background_spawn(async move {
        let told = akyba_tailscale::sign_out(&open.node, &folder);
        drop(open);
        told
    });
    cx.spawn(async move |cx| {
        let told = signing_out.await;
        cx.update(|cx| {
            cx.update_global::<PhoneState, _>(|state, _| {
                state.sign_in.signing_out = false;
                state.sign_in.before = false;
                state.sign_in.left_behind = told.is_err().then_some(name);
            });
            cx.refresh_windows();
        });
        if let Err(error) = told {
            eprintln!("Phone: signing out: {error}");
        }
    })
    .detach();
}

/// Where Akyba's own Tailscale node keeps its keys and its log.
fn node_folder() -> Option<PathBuf> {
    settings::data_dir().map(|dir| dir.join("tailscale"))
}

/// The empty file that says the node was signed in once; it goes with the folder.
fn signed_in_mark() -> Option<PathBuf> {
    node_folder().map(|dir| dir.join("signed-in"))
}

/// Forgets an allowed phone; a phone connected with its token is let go at once.
pub fn remove(id: &str, cx: &mut App) {
    if !cx.has_global::<PhoneState>() {
        return;
    }
    let removed = cx.global::<PhoneState>().devices.borrow_mut().remove(id);
    if !removed {
        return;
    }
    let (devices, phones) = {
        let state = cx.global::<PhoneState>();
        (state.devices.borrow().clone(), state.running.as_ref().map(|running| Rc::clone(&running.phones)))
    };
    save_devices(&devices, cx);
    if let Some(phones) = phones {
        phones.forget_device(id, cx);
    }
    cx.update_global::<PhoneState, _>(|_, _| {});
}

fn serve(cx: &mut App) -> Status {
    let (mac, devices, code) = {
        let state = cx.global::<PhoneState>();
        (state.mac.clone(), Rc::clone(&state.devices), Rc::clone(&state.code))
    };
    // Only on this Mac for now (the iPhone simulator reaches it there), never on the Mac's own
    // Tailscale: that may be an employer's network. Phones elsewhere reach Akyba once it runs a
    // Tailscale node of its own, signed in to the person's account. Spikes can name an address.
    let ip = std::env::var("AKYBA_PHONE_ADDRESS")
        .ok()
        .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let mac_for_node = mac.clone();
    // A test run serves on a port of its own, so it never meets the Akyba you're using.
    let port = std::env::var("AKYBA_PHONE_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or(Channel::current().phone_port());
    let started = Server::start(std::net::SocketAddr::new(ip, port), PAGE);
    let (server, events) = match started {
        Ok(started) => started,
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            return Status::Unreachable(format!("another app, or another Akyba, already uses port {port}"));
        }
        Err(error) => return Status::Unreachable(error.to_string()),
    };
    let address = akyba_phone::url(server.address());
    eprintln!("Phone: open {address} on your phone");
    let phones = Rc::new(Phones {
        server: Rc::new(server),
        mac,
        devices,
        code,
        advert: RefCell::default(),
        trusted: RefCell::default(),
        asking: RefCell::default(),
        question: Cell::default(),
        watching: Rc::default(),
        owners: Rc::default(),
        last_list: RefCell::default(),
        away: RefCell::default(),
        pushes: RefCell::default(),
        follows: Rc::default(),
        quiet: RefCell::default(),
        simulators: RefCell::default(),
        controls: RefCell::default(),
        uploads: RefCell::default(),
        waitings: Rc::default(),
        file_watches: RefCell::default(),
        usage_watches: RefCell::default(),
        assistants: Rc::default(),
        machine: machine(),
        stats: Rc::default(),
    });
    let listening = Rc::clone(&phones);
    let listen = cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| listening.handle(event, cx));
        }
    });
    let listing = Rc::clone(&phones);
    let list = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LIST_EVERY).await;
            cx.update(|cx| {
                listing.send_list_if_changed(cx);
                listing.push_tick(cx);
                listing.advertise(cx);
                // A QR code showing an expired code is drawn again, with the next one.
                if listing.code.borrow_mut().expire(crate::git::worktrees_view::now()) {
                    cx.refresh_windows();
                }
            });
        }
    });
    // Quitting says goodbye on Bonjour before Akyba is gone; dropping would be too late.
    let quitting = Rc::clone(&phones);
    let quit = cx.on_app_quit(move |_| {
        let advert = quitting.advert.borrow_mut().take();
        async move {
            if let Some(advert) = advert {
                advert.goodbye();
            }
        }
    });
    let mut tasks = vec![listen, list];
    // A spike stands in a running tailnet (`AKYBA_TAILNET=acme`) and starts no node.
    if let Ok(tailnet) = std::env::var("AKYBA_TAILNET") {
        let name = format!("{}.{tailnet}.ts.net", akyba_tailscale::host_name(&mac_for_node));
        cx.global_mut::<PhoneState>().tailscale = akyba_tailscale::State::Running {
            account: Some("sam@example.com".into()),
            tailnet: format!("{tailnet}.ts.net"),
            name,
            ips: vec!["100.64.0.7".into()],
        };
    } else {
        tasks.push(tailnet(&mac_for_node, phones.server.address(), cx));
    }
    tasks.push(watch_servers(cx));
    tasks.push(watch_statuses(cx));
    cx.global_mut::<PhoneState>().running = Some(Running { phones, node: None, _tasks: tasks, _quit: quit });
    Status::Listening(address)
}

/// Starts Akyba's own Tailscale node, in its own folder and under its own login, apart from any
/// Tailscale the Mac runs (which may be an employer's), and keeps Settings told how it stands.
/// Once it runs, it listens on the phone port on the tailnet and hands each connection to the
/// server on loopback. An Akyba built without Tailscale says so in Settings.
fn tailnet(mac: &str, server: std::net::SocketAddr, cx: &mut App) -> Task<()> {
    let name = akyba_tailscale::host_name(mac);
    let (gone, when_gone) = async_channel::bounded(1);
    let sign_in = &mut cx.global_mut::<PhoneState>().sign_in;
    let last = sign_in.gone.replace(when_gone);
    sign_in.since = Some(std::time::Instant::now());
    cx.spawn(async move |cx| {
        if let Some(last) = last {
            let _ = last.recv().await;
        }
        let started = cx
            .background_spawn(async move {
                let folder = node_folder().ok_or_else(|| std::io::Error::other("no folder to keep it in"))?;
                let node = Arc::new(akyba_tailscale::Node::start(&folder, &name)?);
                std::io::Result::Ok(OpenNode { node, _gone: gone })
            })
            .await;
        let watched = match started {
            Ok(open) => {
                let watched = Arc::clone(&open.node);
                cx.update(|cx| {
                    if let Some(running) = cx.global_mut::<PhoneState>().running.as_mut() {
                        running.node = Some(open);
                    }
                });
                watched
            }
            Err(error) => {
                eprintln!("Phone: no Tailscale node: {error}");
                cx.update(|cx| set_problem(Some(format!("Tailscale didn't start ({error})")), cx));
                return;
            }
        };
        let mut forwarding = false;
        loop {
            let node = Arc::clone(&watched);
            let state = cx.background_spawn(async move { node.state() }).await;
            let runs = matches!(state, akyba_tailscale::State::Running { .. });
            if !forwarding && runs {
                let node = Arc::clone(&watched);
                let listened = cx
                    .background_spawn(async move {
                        // Told apart from never connected, also while it's switched off.
                        if let Some(mark) = signed_in_mark() {
                            let _ = std::fs::write(mark, "");
                        }
                        node.listen(akyba_phone::DEFAULT_PORT)
                            .and_then(|listener| akyba_tailscale::forward(listener, server))
                    })
                    .await;
                forwarding = listened.is_ok();
                cx.update(|cx| {
                    set_problem(
                        listened.err().map(|error| format!("Tailscale couldn't listen for them ({error})")),
                        cx,
                    );
                });
            }
            cx.update(|cx| {
                if cx.global::<PhoneState>().tailscale != state {
                    cx.update_global::<PhoneState, _>(|phone, _| {
                        phone.sign_in.before |= runs;
                        phone.tailscale = state;
                    });
                    cx.refresh_windows();
                }
                open_sign_in(cx);
            });
            // Someone may be waiting for it to go on after signing in.
            let pause = if runs { Duration::from_secs(2) } else { Duration::from_millis(500) };
            cx.background_executor().timer(pause).await;
        }
    })
}

fn set_problem(problem: Option<String>, cx: &mut App) {
    if cx.global::<PhoneState>().sign_in.problem != problem {
        cx.update_global::<PhoneState, _>(|state, _| state.sign_in.problem = problem);
        cx.refresh_windows();
    }
}

/// A device asking to be allowed.
#[derive(Clone)]
pub struct Asking {
    pub client: ClientId,
    /// The name it gave.
    pub name: String,
    pub kind: pairing::DeviceKind,
    /// When it asked, in Unix seconds.
    pub at: i64,
}

/// Conversations followed for phones, by phone and pane; dropping one stops it.
type Follows = HashMap<(ClientId, String), Task<()>>;

/// The server, the phones on it, and who watches what.
struct Phones {
    server: Rc<Server>,
    /// The Mac's name, which phones show.
    mac: String,
    /// The phones allowed, as kept in the data folder.
    devices: Rc<RefCell<Devices>>,
    /// The code Settings shows; a phone pairing with it needs no Allow.
    code: Rc<RefCell<pairing::PairingCode>>,
    /// This Mac on Bonjour, while the tailnet runs.
    advert: RefCell<Option<crate::phone::bonjour::Advert>>,
    /// Connections that showed a good token, with the id of the phone it's theirs.
    trusted: RefCell<HashMap<ClientId, String>>,
    /// Who asks to be allowed, while the Mac asks the person.
    asking: RefCell<Option<Asking>>,
    /// The window the question about it is open in.
    question: Cell<Option<AnyWindowHandle>>,
    /// Which phone watches which pane. A pane's watcher stops once its pair is gone from here.
    watching: Rc<RefCell<HashSet<(ClientId, String)>>>,
    /// Which phone a pane is sized for, while one is.
    owners: Rc<RefCell<HashMap<String, ClientId>>>,
    /// The list as last sent, so phones hear only of changes.
    last_list: RefCell<Option<String>>,
    /// Connections whose app is in the background: pushed to as if they weren't connected.
    away: RefCell<HashSet<ClientId>>,
    /// What pushes need to remember between looks.
    pushes: RefCell<Pushes>,
    /// The conversations phones follow live, by phone and pane; dropping one stops it.
    follows: Rc<RefCell<Follows>>,
    /// The conversations phones follow without having their panes open (`chats`), by phone and
    /// pane; quiet while the phone follows the same pane in `follows`. Dropping one stops it.
    quiet: RefCell<HashMap<(ClientId, String), Task<()>>>,
    /// The simulators phones watch, by phone and simulator; dropping one stops its frames.
    simulators: RefCell<HashMap<(ClientId, String), Task<()>>>,
    /// Files coming from phones, by phone and upload; dropping one stops it.
    uploads: RefCell<HashMap<(ClientId, String), crate::phone::upload::Upload>>,
    /// Files that arrived and wait for the message that names them.
    waitings: crate::phone::upload::Waitings,
    /// The simulators phones touch, by simulator.
    controls: RefCell<HashMap<String, crate::phone::simulators::Control>>,
    /// The roots other Macs watch for changes, by client; dropping one stops it.
    file_watches: RefCell<HashMap<(ClientId, String), crate::phone::files::Watching>>,
    /// The clients told of this Mac's plans' usage, each by a task that sends it when it changes.
    usage_watches: RefCell<HashMap<ClientId, Task<()>>>,
    /// Who hears of the assistants, and which of their threads.
    assistants: Rc<RefCell<crate::phone::assistants::Watching>>,
    /// Which Mac this is, for `welcome`; its model and system arrive a moment after the start.
    machine: Rc<RefCell<Option<Machine>>>,
    /// Who watches the Mac's stats, and the look that reads them while anyone does.
    stats: Rc<RefCell<StatsWatch>>,
}

/// The stats phones and linked Macs watch: one look serves them all, and stops with the last.
#[derive(Default)]
struct StatsWatch {
    watchers: HashSet<ClientId>,
    /// What was sent last and when, so a new watcher gets it at once and quiet stats go out
    /// seldom.
    last: Option<(Stats, std::time::Instant)>,
    task: Option<Task<()>>,
}

/// What pushes remember: each pane's state when last looked at, which panes have notified since
/// someone saw them, and each phone's Live Activity.
#[derive(Default)]
struct Pushes {
    before: HashMap<String, akyba_core::agents::state::AgentState>,
    unseen: quiet::Unseen,
    pacers: HashMap<String, push::Pacer>,
    /// Phones whose Live Activity this Mac started while the app was closed, until the app
    /// registers the activity's own handle.
    started: HashSet<String>,
}

impl Phones {
    fn handle(self: &Rc<Self>, event: Event, cx: &mut App) {
        match event {
            Event::Connected(_) => {}
            Event::Text(client, text) => {
                // A phone running a newer app than this Akyba: what it doesn't know is ignored.
                let Ok(message) = serde_json::from_str::<FromPhone>(&text) else { return };
                match message {
                    FromPhone::Hello { token } => self.hello(client, &token, cx),
                    FromPhone::Pair { name, code, kind } => self.pair(client, &name, code.as_deref(), kind, cx),
                    message if self.trusted.borrow().contains_key(&client) => self.answer(client, message, cx),
                    _ => self.send(client, &ToPhone::Unpaired),
                }
            }
            Event::Binary(client, frame) => {
                if self.trusted.borrow().contains_key(&client)
                    && let Some((id, bytes)) = protocol::unframe(&frame)
                    && let Some(upload) = id.strip_prefix("up:")
                {
                    self.upload_piece(client, upload, crate::phone::upload::Piece::Chunk(bytes.to_vec()));
                } else if self.trusted.borrow().contains_key(&client)
                    && let Some((pane, bytes)) = protocol::unframe(&frame)
                    && self.watching.borrow().contains(&(client, pane.to_owned()))
                    && let Some((_, _, found)) = find(pane, cx)
                {
                    found.view.update(cx, |view, _| view.write(bytes.to_vec()));
                }
            }
            Event::Closed(client) => self.handle_closed(client, cx),
        }
    }

    /// A phone went away: what it watched, sized or asked for goes with it.
    fn handle_closed(&self, client: ClientId, cx: &mut App) {
        if let Some(device) = self.trusted.borrow_mut().remove(&client) {
            self.here_now(&device, cx);
        }
        self.away.borrow_mut().remove(&client);
        if self.asking.borrow().as_ref().is_some_and(|asking| asking.client == client) {
            self.asking.borrow_mut().take();
            self.close_question(cx);
        }
        tell_settings(cx);
        self.watching.borrow_mut().retain(|(phone, _)| *phone != client);
        self.follows.borrow_mut().retain(|(phone, _), _| *phone != client);
        self.quiet.borrow_mut().retain(|(phone, _), _| *phone != client);
        self.simulators.borrow_mut().retain(|(phone, _), _| *phone != client);
        self.uploads.borrow_mut().retain(|(phone, _), _| *phone != client);
        self.watch_stats(client, false, cx);
        self.file_watches.borrow_mut().retain(|(watcher, _), _| *watcher != client);
        self.usage_watches.borrow_mut().remove(&client);
        self.assistants.borrow_mut().forget(client);
        let sized: Vec<String> =
            self.owners.borrow().iter().filter(|(_, owner)| **owner == client).map(|(pane, _)| pane.clone()).collect();
        for pane in sized {
            self.release(client, &pane, cx);
        }
    }

    /// Stops serving: every phone is let go and every pane a phone sized is the Mac's again.
    fn let_go(&self, cx: &mut App) {
        let sized: Vec<(String, ClientId)> =
            self.owners.borrow().iter().map(|(pane, client)| (pane.clone(), *client)).collect();
        for (pane, client) in sized {
            self.release(client, &pane, cx);
        }
        self.watching.borrow_mut().clear();
        for (_, device) in self.trusted.take() {
            self.here_now(&device, cx);
        }
        if self.asking.borrow_mut().take().is_some() {
            self.close_question(cx);
        }
        self.server.stop();
    }

    /// A phone was removed in Settings: its connections are let go at once.
    fn forget_device(&self, device: &str, cx: &mut App) {
        let clients: Vec<ClientId> =
            self.trusted.borrow().iter().filter(|(_, id)| *id == device).map(|(client, _)| *client).collect();
        for client in clients {
            self.trusted.borrow_mut().remove(&client);
            self.server.disconnect(client);
            self.handle_closed(client, cx);
        }
    }

    /// Keeps when a device was last here: as it comes, and as it goes.
    fn here_now(&self, device: &str, cx: &App) {
        {
            let mut devices = self.devices.borrow_mut();
            let Some(device) = devices.device_mut(device) else { return };
            device.last_here = Some(crate::git::worktrees_view::now());
        }
        save_devices(&self.devices.borrow(), cx);
    }

    /// An allowed Mac says which Mac it is, which Settings needs to show it once.
    fn is_machine(&self, client: ClientId, id: String, host: Option<String>, cx: &mut App) {
        // One that says none is an older Akyba, or not on the tailnet now: what it said before stands.
        let host = host.filter(|host| akyba_core::machines::devices::is_host(host));
        let Some(device) = self.trusted.borrow().get(&client).cloned() else { return };
        {
            let mut devices = self.devices.borrow_mut();
            let Some(device) = devices.device_mut(&device) else { return };
            let news = device.machine.as_ref() != Some(&id) || (host.is_some() && device.host != host);
            if device.kind != pairing::DeviceKind::Mac || !news || !stats::is_machine_id(&id) {
                return;
            }
            device.machine = Some(id);
            device.host = host.or_else(|| device.host.take());
        }
        save_devices(&self.devices.borrow(), cx);
        tell_settings(cx);
    }

    /// A phone shows its token: welcomed, with the list, or told it isn't allowed.
    fn hello(&self, client: ClientId, token: &str, cx: &mut App) {
        let device = self.devices.borrow().with_token(token).map(|device| device.id.clone());
        match device {
            Some(id) => self.welcome(client, id, cx),
            None => {
                self.send(client, &ToPhone::Unpaired);
            }
        }
    }

    fn welcome(&self, client: ClientId, device: String, cx: &mut App) {
        self.here_now(&device, cx);
        self.trusted.borrow_mut().insert(client, device);
        tell_settings(cx);
        // What the Mac is comes from its own look, read once at start.
        let machine =
            self.machine.borrow().clone().map(|machine| match cx.try_global::<crate::machines::this_mac::ThisMac>() {
                Some(mac) => Machine { model: mac.model.clone(), os: mac.os.clone(), ..machine },
                None => machine,
            });
        self.send(
            client,
            &ToPhone::Welcome {
                mac: self.mac.clone(),
                machine,
                exact: true,
                move_group: true,
                pong: true,
                chats: true,
            },
        );
        if let Some(json) = list_json(cx) {
            self.server.send_text(client, json);
        }
        // Its panes' conversations read ahead, so the first one opened needn't wait for its whole
        // transcript: a long session is hundreds of megabytes.
        let sessions: Vec<workspace::SessionFile> = workspace::all()
            .into_iter()
            .flat_map(|(_, workspace)| {
                let workspace = workspace.read(cx);
                workspace
                    .phone_panes(cx)
                    .into_iter()
                    .filter_map(|pane| workspace.phone_reading(pane.tab, cx).1)
                    .collect::<Vec<_>>()
            })
            .collect();
        crate::phone::data::read_ahead(&sessions, cx);
    }

    /// Another Mac using this Mac's repos: their files, and staging or reverting their changes.
    fn answer_files(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        match message {
            FromPhone::ListFiles { root, dir } => {
                crate::phone::files::list(Rc::clone(&self.server), client, root, dir, cx);
            }
            FromPhone::ReadFile { root, path } => {
                crate::phone::files::read(Rc::clone(&self.server), client, root, path, cx);
            }
            FromPhone::WriteFile { root, path, text, version, format } => {
                crate::phone::files::write(Rc::clone(&self.server), client, root, path, text, version, format, cx);
            }
            FromPhone::FileOp { root, op, path, to } => {
                crate::phone::files::apply(Rc::clone(&self.server), client, &root, op, path, to, cx);
            }
            FromPhone::WatchFiles { root, watch } => {
                let key = (client, root.clone());
                if watch {
                    if let Some(watching) = crate::phone::files::watch(Rc::clone(&self.server), client, root, cx) {
                        self.file_watches.borrow_mut().insert(key, watching);
                    }
                } else {
                    self.file_watches.borrow_mut().remove(&key);
                }
            }
            FromPhone::Stage { root, paths, on } => {
                crate::phone::files::stage_or_revert(Rc::clone(&self.server), client, root, paths, Some(on), cx);
            }
            FromPhone::Revert { root, paths } => {
                crate::phone::files::stage_or_revert(Rc::clone(&self.server), client, root, paths, None, cx);
            }
            FromPhone::AutomationBook => automation_book(Rc::clone(&self.server), client, None, cx),
            FromPhone::StartAttempts { repo, task, agents } => {
                let agents: Vec<_> = agents.iter().filter_map(|name| protocol::agent_named(name)).collect();
                let Some((window, workspace)) = workspace_of(Path::new(&repo), cx) else {
                    return self
                        .send(client, &ToPhone::Failed { message: "That repository isn't open any more.".into() });
                };
                let _ = window.update(cx, |_, window, cx| {
                    workspace.update(cx, |_, cx| {
                        Workspace::start_attempts_in(PathBuf::from(&repo), task, agents, window, cx);
                    });
                });
            }
            FromPhone::Attempts { repo } => attempts(Rc::clone(&self.server), client, repo, None, cx),
            FromPhone::KeepAttempt { repo, stem, number } => {
                attempts(Rc::clone(&self.server), client, repo, Some((stem, number)), cx);
            }
            FromPhone::SaveAutomation { automation } => {
                let save = move |book: &mut akyba_core::agents::routines::Book| match book
                    .routines
                    .iter_mut()
                    .find(|known| known.id == automation.id)
                {
                    Some(known) => *known = automation,
                    None => book.routines.push(automation),
                };
                automation_book(Rc::clone(&self.server), client, Some(Box::new(save)), cx);
            }
            FromPhone::DeleteAutomation { id } => {
                let delete = move |book: &mut akyba_core::agents::routines::Book| {
                    book.routines.retain(|known| known.id != id);
                    book.runs.retain(|run| run.routine != id);
                };
                automation_book(Rc::clone(&self.server), client, Some(Box::new(delete)), cx);
            }
            FromPhone::Hunk { root, op, patch } => {
                crate::phone::files::hunk(Rc::clone(&self.server), client, root, op, patch, cx);
            }
            FromPhone::GitState { root, branch } => {
                crate::phone::files::git_state(Rc::clone(&self.server), client, root, branch, cx);
            }
            _ => {}
        }
    }

    /// Starts or stops sending a connection the Mac's stats. The first watcher starts the look;
    /// the last one leaving drops it.
    /// Starts or stops telling a client of this Mac's plans' usage.
    fn watch_usage(&self, client: ClientId, watch: bool, cx: &mut App) {
        if watch {
            let task = watch_usage(Rc::clone(&self.server), client, cx);
            self.usage_watches.borrow_mut().insert(client, task);
        } else {
            self.usage_watches.borrow_mut().remove(&client);
        }
    }

    fn watch_stats(&self, client: ClientId, watch: bool, cx: &mut App) {
        let mut watching = self.stats.borrow_mut();
        if !watch {
            if !watching.watchers.remove(&client) {
                return;
            }
            if watching.watchers.is_empty() {
                crate::machines::this_mac::watch(false, cx);
                watching.task = None;
                watching.last = None;
            }
            return;
        }
        watching.watchers.insert(client);
        if let Some((last, _)) = &watching.last {
            self.send(client, &ToPhone::Stats(Report::new(last.clone())));
        }
        if watching.task.is_none() {
            crate::machines::this_mac::watch(true, cx);
            watching.task = Some(look_at_stats(Rc::clone(&self.server), Rc::clone(&self.stats), cx));
        }
    }

    /// A phone asks to be allowed: the Mac asks the person, one phone at a time.
    fn pair(
        self: &Rc<Self>,
        client: ClientId,
        name: &str,
        code: Option<&str>,
        kind: pairing::DeviceKind,
        cx: &mut App,
    ) {
        if self.trusted.borrow().contains_key(&client) {
            return;
        }
        // The code from Settings' QR code is the person at the Mac saying yes ahead of time. A wrong
        // or old one asks as usual, and the phone isn't told why.
        if code.is_some_and(|code| self.code.borrow_mut().redeem(code, crate::git::worktrees_view::now())) {
            return self.allow(client, &pairing::clean_name(name), kind, cx);
        }
        if self.asking.borrow().is_some() {
            return self.send(
                client,
                &ToPhone::Failed { message: "Another device is asking to connect. Try again in a moment.".into() },
            );
        }
        let name = pairing::clean_name(name);
        let phones = Rc::clone(self);
        let Some(question) = ask(&name, kind, move |allowed, cx| phones.answered(client, allowed, cx), cx) else {
            return self.send(client, &ToPhone::Failed { message: "Akyba has no window open to ask in.".into() });
        };
        self.question.set(Some(question));
        *self.asking.borrow_mut() = Some(Asking { client, name, kind, at: crate::git::worktrees_view::now() });
        tell_settings(cx);
        spike_answer(client, cx);
    }

    /// Advertises this Mac on Bonjour while the tailnet runs, and stops when it doesn't. The server
    /// being off drops all of this, and the advert with it. An automated run, with its made-up
    /// tailnet, never advertises: other Macs and phones on the network would list it.
    fn advertise(&self, cx: &App) {
        if crate::spike::is_automated() {
            return;
        }
        let host = match &cx.global::<PhoneState>().tailscale {
            akyba_tailscale::State::Running { name, .. } => Some(name.clone()),
            _ => None,
        };
        let mut advert = self.advert.borrow_mut();
        match (host, advert.is_some()) {
            (Some(host), false) => {
                match crate::phone::bonjour::Advert::start(&self.mac, &host, akyba_phone::DEFAULT_PORT) {
                    Ok(started) => *advert = Some(started),
                    Err(error) => eprintln!("Phone: {error}"),
                }
            }
            (None, true) => *advert = None,
            _ => {}
        }
    }

    /// The person at the Mac answered a phone's request.
    fn answered(&self, client: ClientId, allowed: bool, cx: &mut App) {
        let Some(asking) = self.asking.borrow_mut().take_if(|asking| asking.client == client) else { return };
        self.question.set(None);
        if allowed {
            self.allow(client, &asking.name, asking.kind, cx);
        } else {
            self.send(client, &ToPhone::Refused);
        }
        tell_settings(cx);
    }

    /// Closes the question, in whichever window it's open: it was answered in Settings, or whoever
    /// asked went away. It's the dialog on top there, as nothing opens over a question.
    fn close_question(&self, cx: &mut App) {
        let Some(window) = self.question.take() else { return };
        // Deferred: the answer may come from a click in that very window, which is busy until then.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| window.close_dialog(cx));
        });
    }

    /// Allows a phone: its token, kept as a hash; Settings lists it; it's welcomed.
    fn allow(&self, client: ClientId, name: &str, kind: pairing::DeviceKind, cx: &mut App) {
        let now = crate::git::worktrees_view::now();
        let token = self.devices.borrow_mut().allow(name, kind, now);
        let Some(token) = token else {
            return self
                .send(client, &ToPhone::Failed { message: "The Mac couldn't make a key for the phone.".into() });
        };
        let id = self.devices.borrow().with_token(&token).map(|device| device.id.clone()).unwrap_or_default();
        save_devices(&self.devices.borrow(), cx);
        tell_settings(cx);
        self.send(client, &ToPhone::Paired { token });
        self.welcome(client, id, cx);
    }

    fn answer(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        match message {
            // Handled before a phone is trusted.
            FromPhone::Hello { .. } | FromPhone::Pair { .. } => {}
            FromPhone::Machine { id, host } => self.is_machine(client, id, host, cx),
            FromPhone::RegisterPush { device, activity, activity_start, key, needs_you, your_turn, assistants } => {
                self.register_push(client, device, activity, activity_start, key, cx);
                self.choose_alerts(client, needs_you, your_turn, assistants, cx);
            }
            FromPhone::Away => {
                self.away.borrow_mut().insert(client);
            }
            FromPhone::Here => {
                self.away.borrow_mut().remove(&client);
            }
            FromPhone::List => {
                if let Some(json) = list_json(cx) {
                    self.server.send_text(client, json);
                }
            }
            FromPhone::Attach { pane, cols, rows } => {
                self.seen(&pane);
                self.attach(client, pane, GridSize { cols, rows }, cx);
            }
            FromPhone::Detach { pane } => {
                self.follows.borrow_mut().remove(&(client, pane.clone()));
                self.release(client, &pane, cx);
                self.watching.borrow_mut().remove(&(client, pane));
            }
            FromPhone::Resize { pane, cols, rows } => {
                if self.watching.borrow().contains(&(client, pane.clone())) {
                    self.size_for(client, &pane, GridSize { cols, rows }, cx);
                }
            }
            FromPhone::Release { pane } => self.release(client, &pane, cx),
            FromPhone::Paste { pane, text, submit, uploads } => {
                self.seen(&pane);
                self.paste(client, pane, text, submit, &uploads, cx);
            }
            FromPhone::Answer { pane, allow } => {
                self.seen(&pane);
                let answered = find(&pane, cx).is_some_and(|(_, workspace, found)| {
                    workspace.update(cx, |workspace, cx| workspace.answer_permission(found.tab, allow, cx))
                });
                if !answered {
                    self.send(client, &ToPhone::Failed { message: "It isn't asking for permission any more.".into() });
                }
            }
            FromPhone::Choose { pane, key } => {
                self.seen(&pane);
                let chosen = find(&pane, cx).is_some_and(|(_, workspace, found)| {
                    workspace.update(cx, |workspace, cx| workspace.choose(found.tab, &key, cx))
                });
                if !chosen {
                    self.send(client, &ToPhone::Failed { message: "It isn't asking that any more.".into() });
                }
            }
            FromPhone::ContinueOn { pane, account } => {
                let nothing = "That account can't carry on now.";
                self.act(client, &pane, PhoneAction::ContinueOn(account), nothing, cx);
            }
            FromPhone::LimitNotNow { pane } => {
                self.act(client, &pane, PhoneAction::LimitNotNow, "There's nothing to put off.", cx);
            }
            FromPhone::FixCi { pane } => {
                self.act(client, &pane, PhoneAction::FixCi, "No checks failed on its pull request.", cx);
            }
            FromPhone::SendReviewComments { pane } => {
                self.act(client, &pane, PhoneAction::SendReviewComments, "No review comments are open.", cx);
            }
            FromPhone::SendCheckFailure { pane, check } => {
                self.act(client, &pane, PhoneAction::SendCheckFailure(check), "That check didn't fail.", cx);
            }
            FromPhone::RunCheck { pane, check } => {
                self.act(client, &pane, PhoneAction::RunCheck(check), "No such check here.", cx);
            }
            FromPhone::NewPane { repo, agent, group, account } => {
                let agent = agent.as_deref().and_then(protocol::agent_named);
                if let Some(agent) = agent {
                    pick_account(&repo, agent, account, cx);
                }
                match new_pane(Path::new(&repo), agent, cx) {
                    Some(pane) => {
                        // In the group asked for, once it's open.
                        if let Some(group) = group {
                            move_pane(&pane, Some(PathBuf::from(group)), cx);
                        }
                        self.send(client, &ToPhone::Opened { pane });
                        self.send_list_if_changed(cx);
                    }
                    None => {
                        self.send(
                            client,
                            &ToPhone::Failed { message: "That repository isn't open on the Mac.".into() },
                        );
                    }
                }
            }
            message => self.answer_groups(client, message, cx),
        }
    }

    /// What a phone asks about a repo's groups and pull requests.
    fn answer_groups(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        let done = match message {
            FromPhone::NewGroup { repo, name, pane } => {
                let made = akyba_core::grid::groups::name(&name).and_then(|name| {
                    let (_, workspace) = workspace_of(Path::new(&repo), cx)?;
                    Some(workspace.update(cx, |workspace, cx| workspace.new_group_in(PathBuf::from(&repo), name, cx)))
                });
                match (made, pane) {
                    (Some(group), Some(pane)) => move_pane(&pane, Some(group), cx),
                    (made, _) => made.is_some(),
                }
            }
            FromPhone::RenameGroup { group, name } => {
                let group = PathBuf::from(group);
                match (akyba_core::grid::groups::name(&name), holding_group(&group, cx)) {
                    (Some(name), Some((_, workspace))) => {
                        workspace.update(cx, |workspace, cx| workspace.rename_group(&group, name, cx));
                        true
                    }
                    _ => false,
                }
            }
            FromPhone::DeleteGroup { group } => {
                let group = PathBuf::from(group);
                holding_group(&group, cx).is_some_and(|(window, workspace)| {
                    window
                        .update(cx, |_, window, cx| {
                            workspace.update(cx, |workspace, cx| workspace.delete_group(&group, window, cx));
                        })
                        .is_ok()
                })
            }
            FromPhone::MoveGroup { group, to } => {
                let group = PathBuf::from(group);
                holding_group(&group, cx).is_some_and(|(_, workspace)| {
                    workspace.update(cx, |workspace, cx| workspace.move_group(&group, to, cx))
                })
            }
            FromPhone::MovePane { pane, group } => move_pane(&pane, group.map(PathBuf::from), cx),
            FromPhone::PullRequests { repo } => {
                pull_requests(Rc::clone(&self.server), client, repo, cx);
                return;
            }
            FromPhone::Automations => {
                automations(Rc::clone(&self.server), client, None, cx);
                return;
            }
            FromPhone::RunAutomation { id } => {
                run_automation(Rc::clone(&self.server), client, id, cx);
                return;
            }
            FromPhone::PauseAutomation { id, on } => {
                automations(Rc::clone(&self.server), client, Some((id, on)), cx);
                return;
            }
            FromPhone::StartPullRequest { repo, number, agent, group, account } => {
                let agent = agent
                    .as_deref()
                    .and_then(protocol::agent_named)
                    .unwrap_or_else(|| crate::agents::agent_choice::current(cx));
                pick_account(&repo, agent, account, cx);
                start_pull_request(Rc::clone(&self.server), client, &repo, number, agent, group, cx);
                return;
            }
            message => {
                self.answer_data(client, message, cx);
                return;
            }
        };
        if done {
            self.send_list_if_changed(cx);
        } else {
            self.send(client, &ToPhone::Failed { message: "That group or pane isn't there any more.".into() });
        }
    }

    /// What a phone reads about a pane besides its terminal (changes, conversation, files,
    /// commands), and the simulators.
    fn answer_data(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        match message {
            FromPhone::Changes { pane, scope } => {
                let (folder, _) = reading(&pane, cx);
                crate::phone::data::changes(Rc::clone(&self.server), client, pane, folder, scope, cx);
            }
            FromPhone::ResolveConflicts { pane } => {
                let (folder, _) = reading(&pane, cx);
                resolve_conflicts(Rc::clone(&self.server), client, pane, folder, cx);
            }
            FromPhone::Diff { pane, path, scope } => {
                let (folder, _) = reading(&pane, cx);
                crate::phone::data::diff(Rc::clone(&self.server), client, pane, folder, path, scope, cx);
            }
            FromPhone::Chat { pane, follow } => self.follow_chat(client, pane, follow, cx),
            FromPhone::Chats { follow, panes } => self.follow_chats(client, follow, panes, cx),
            FromPhone::Simulators => crate::phone::simulators::simulators(Rc::clone(&self.server), client, cx),
            FromPhone::Sim { udid, watch, width } => self.watch_simulator(client, udid, watch, width, cx),
            FromPhone::SimInput { udid, input } => self.touch_simulator(client, udid, &input, cx),
            FromPhone::Stats { watch } => self.watch_stats(client, watch, cx),
            FromPhone::Usage { watch } => self.watch_usage(client, watch, cx),
            message if is_about_files(&message) => self.answer_files(client, message, cx),
            message if crate::phone::assistants::is_about(&message) => {
                self.assistants_reach().answer(client, message, cx);
            }
            FromPhone::ClosePane { pane } => match find(&pane, cx) {
                // The shell ends, and the pane with it, as when it's closed here.
                Some((_, _, found)) => found.view.update(cx, |view, _| view.kill()),
                None => self.send(client, &ToPhone::Failed { message: "That pane has already closed.".into() }),
            },
            upload @ FromPhone::Upload { .. } => self.start_upload(client, upload, cx),
            FromPhone::UploadDone { upload, sha256 } => {
                self.upload_piece(client, &upload, crate::phone::upload::Piece::Done(sha256));
            }
            FromPhone::UploadCancel { upload } => {
                self.uploads.borrow_mut().remove(&(client, upload));
            }
            FromPhone::UploadRemove { upload } => self.remove_upload(client, &upload, cx),
            FromPhone::Tickets { repo } => self.send_tickets(client, repo, cx),
            FromPhone::StartTicket { repo, key, agent, account } => {
                let agent = agent
                    .as_deref()
                    .and_then(protocol::agent_named)
                    .unwrap_or_else(|| crate::agents::agent_choice::current(cx));
                pick_account(&repo, agent, account, cx);
                match start_ticket(Path::new(&repo), &key, agent, cx) {
                    Some(pane) => {
                        self.send(client, &ToPhone::Opened { pane });
                        self.send_list_if_changed(cx);
                    }
                    None => {
                        self.send(
                            client,
                            &ToPhone::Failed { message: "That issue isn't in the list any more.".into() },
                        );
                    }
                }
            }
            FromPhone::StartNamed { repo, name, agent, account } => {
                let agent = agent
                    .as_deref()
                    .and_then(protocol::agent_named)
                    .unwrap_or_else(|| crate::agents::agent_choice::current(cx));
                pick_account(&repo, agent, account, cx);
                match start_named(Path::new(&repo), &name, agent, cx) {
                    Some(pane) => {
                        self.send(client, &ToPhone::Opened { pane });
                        self.send_list_if_changed(cx);
                    }
                    None => {
                        self.send(client, &ToPhone::Failed { message: "That repository isn't open any more.".into() });
                    }
                }
            }
            FromPhone::Image { pane, id } => {
                let (_, session) = reading(&pane, cx);
                crate::phone::data::image(Rc::clone(&self.server), client, pane, session, id, cx);
            }
            FromPhone::Commands { pane } => {
                let agent = find(&pane, cx).and_then(|(_, _, found)| found.agent);
                let (folder, _) = reading(&pane, cx);
                crate::phone::data::commands(Rc::clone(&self.server), client, pane, agent, folder, cx);
            }
            FromPhone::File { pane, path, offset, length } => {
                let (folder, session) = reading(&pane, cx);
                let range = (offset.is_some() || length.is_some()).then(|| (offset.unwrap_or(0), length));
                let asked = crate::phone::data::Asked { path, range };
                crate::phone::data::file(Rc::clone(&self.server), client, pane, folder, session, asked, cx);
            }
            FromPhone::Conversation { pane, before, agent: subagent } => {
                let agent = find(&pane, cx).and_then(|(_, _, found)| found.agent);
                let (_, session) = reading(&pane, cx);
                let asked = crate::phone::data::PageAsked { before, agent: subagent };
                crate::phone::data::conversation(Rc::clone(&self.server), client, pane, agent, session, asked, cx);
            }
            _ => {}
        }
    }

    /// Passes a phone's touch to a simulator, starting its control on the first one.
    fn touch_simulator(
        &self,
        client: ClientId,
        udid: String,
        input: &akyba_core::phone::simulators::Input,
        cx: &mut App,
    ) {
        let mut controls = self.controls.borrow_mut();
        let control = controls
            .entry(udid.clone())
            .or_insert_with(|| crate::phone::simulators::Control::start(Rc::clone(&self.server), udid, cx));
        control.input(client, input);
    }

    /// Passes a chunk or the end to an upload; one that has stopped is told so once.
    /// Text from a phone into a pane, with the files it named first; with `submit`, Return after.
    fn paste(&self, client: ClientId, pane: String, text: String, submit: bool, uploads: &[String], cx: &mut App) {
        // A phone writes from the pane's terminal or from its conversation, which follows
        // the pane without opening its terminal.
        let key = (client, pane.clone());
        let open = self.watching.borrow().contains(&key) || self.follows.borrow().contains_key(&key);
        if !open {
            self.send(client, &ToPhone::Failed { message: "That pane isn't open here.".into() });
        } else if !uploads.is_empty() {
            self.paste_with_uploads(client, pane, text, submit, uploads, cx);
        } else if let Some((_, _, found)) = find(&pane, cx) {
            if !text.is_empty() {
                found.view.update(cx, |view, _| view.paste(&text));
            }
            if submit {
                // Return a moment after the paste, so the agent takes it as Return and not
                // as part of what was pasted.
                let view = found.view.downgrade();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(80)).await;
                    let _ = view.update(cx, |view, _| view.write(b"\r".to_vec()));
                })
                .detach();
            }
        }
    }

    /// A file a phone declared (`FromPhone::Upload`): into Akyba's cache for the pane, once it's
    /// checked.
    fn start_upload(&self, client: ClientId, declared: FromPhone, cx: &mut App) {
        let FromPhone::Upload { pane, upload, name, mime, size, insert, exact } = declared else { return };
        if reading(&pane, cx).0.is_none() {
            self.send(client, &ToPhone::UploadFailed { upload, message: "That pane has closed.".into() });
            return;
        }
        let declared = crate::phone::upload::Declared { pane, upload: upload.clone(), name, mime, size, insert, exact };
        let started =
            crate::phone::upload::start(Rc::clone(&self.server), client, declared, Rc::clone(&self.waitings), cx);
        self.uploads.borrow_mut().insert((client, upload), started);
    }

    /// An upload taken off its message: stopped if it's still coming, its file removed.
    fn remove_upload(&self, client: ClientId, upload: &str, cx: &mut App) {
        self.uploads.borrow_mut().remove(&(client, upload.to_owned()));
        if let Some(waiting) = self.waitings.borrow_mut().remove(upload) {
            cx.background_spawn(async move { crate::phone::upload::remove(&waiting.folder) }).detach();
        }
    }

    /// A message with files the phone sent before: each file's paste, in the order the phone gave
    /// them (an agent attaches a pasted photo only when it's a paste of its own), then the words,
    /// then Return.
    fn paste_with_uploads(
        &self,
        client: ClientId,
        pane: String,
        text: String,
        submit: bool,
        uploads: &[String],
        cx: &mut App,
    ) {
        let mut pastes = Vec::new();
        let mut missing = false;
        {
            let mut waitings = self.waitings.borrow_mut();
            for upload in uploads {
                match waitings.remove(upload).filter(|waiting| waiting.pane == pane) {
                    Some(waiting) => {
                        let settle = if waiting.pictures { PICTURE_SETTLES } else { PASTE_SETTLES };
                        pastes.extend(waiting.pastes.into_iter().map(|paste| (paste, settle)));
                    }
                    None => missing = true,
                }
            }
        }
        if missing {
            self.send(client, &ToPhone::Failed { message: "A file didn't reach the Mac. Attach it again.".into() });
        }
        if !text.is_empty() {
            pastes.push((text, PASTE_SETTLES));
        }
        cx.spawn(async move |cx| {
            // Each paste has its moment before the next, and the last before Return: an agent
            // still attaching a picture drops what's typed meanwhile.
            for (text, settle) in &pastes {
                if !cx.update(|cx| paste_into(&pane, text, cx)) {
                    return;
                }
                cx.background_executor().timer(*settle).await;
            }
            if submit {
                cx.update(|cx| {
                    if let Some((_, _, found)) = find(&pane, cx) {
                        found.view.update(cx, |view, _| view.write(b"\r".to_vec()));
                    }
                });
            }
        })
        .detach();
    }

    fn upload_piece(&self, client: ClientId, upload: &str, piece: crate::phone::upload::Piece) {
        let key = (client, upload.to_owned());
        let given = self.uploads.borrow().get(&key).is_some_and(|started| started.give(piece));
        if !given && self.uploads.borrow_mut().remove(&key).is_some() {
            self.send(
                client,
                &ToPhone::UploadFailed { upload: upload.to_owned(), message: "That upload has stopped.".into() },
            );
        }
    }

    /// Sends a repo's tickets as they are now, and reads them again: a second answer follows when
    /// that changes them (or when the read ends, to say it's done loading).
    fn send_tickets(&self, client: ClientId, repo: String, cx: &mut App) {
        let first = tickets_json(&repo, cx);
        if let Some(json) = &first {
            self.server.send_text(client, json.clone());
        }
        let Some((window, workspace)) = workspace_of(Path::new(&repo), cx) else { return };
        let _ = window.update(cx, |_, _, cx| workspace.update(cx, Workspace::refresh_tickets));
        let server = Rc::clone(&self.server);
        cx.spawn(async move |cx| {
            let mut sent = first;
            // The read is the trackers' own requests: a few seconds, half a minute at the most.
            for _ in 0..60 {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let (json, loading) = cx.update(|cx| {
                    let loading = workspace.read(cx).tracker().loading;
                    (tickets_json(&repo, cx), loading)
                });
                if json.is_some() && json != sent {
                    if let Some(json) = &json {
                        server.send_text(client, json.clone());
                    }
                    sent = json;
                }
                if !loading {
                    break;
                }
            }
        })
        .detach();
    }

    /// Starts sending a simulator's frames to a phone, or stops.
    fn watch_simulator(&self, client: ClientId, udid: String, watch: bool, width: Option<u32>, cx: &mut App) {
        let key = (client, udid.clone());
        if watch {
            let task = crate::phone::simulators::watch(Rc::clone(&self.server), client, udid, width, cx);
            self.simulators.borrow_mut().insert(key, task);
        } else {
            self.simulators.borrow_mut().remove(&key);
        }
    }

    /// Starts following a pane's conversation for a phone, or stops.
    fn follow_chat(&self, client: ClientId, pane: String, follow: bool, cx: &mut App) {
        let key = (client, pane.clone());
        if !follow {
            self.follows.borrow_mut().remove(&key);
            return;
        }
        self.seen(&pane);
        let agent = find(&pane, cx).and_then(|(_, _, found)| found.agent);
        let looked_up = pane.clone();
        let task = crate::phone::data::follow(
            Rc::clone(&self.server),
            client,
            pane,
            agent,
            move |cx| session_of(&looked_up, cx),
            None,
            cx,
        );
        self.follows.borrow_mut().insert(key, task);
    }

    /// Follows the conversations of the panes a phone names without their panes being open there
    /// (`chats`), each sending what the phone lacks and then what's new; or stops them all. The
    /// first looks are spread out, a few at a time, in the phone's order.
    fn follow_chats(&self, client: ClientId, follow: bool, panes: Vec<protocol::ChatsPane>, cx: &mut App) {
        /// Panes looked at together, and the wait before the next few.
        const AT_ONCE: usize = 3;
        const APART: Duration = Duration::from_millis(250);
        if !follow {
            self.quiet.borrow_mut().retain(|(phone, _), _| *phone != client);
            return;
        }
        for (index, protocol::ChatsPane { pane, since, session }) in panes.into_iter().enumerate() {
            let Some(agent) = find(&pane, cx).and_then(|(_, _, found)| found.agent) else { continue };
            let key = (client, pane.clone());
            let (follows, open) = (Rc::clone(&self.follows), key.clone());
            let quiet = crate::phone::data::Quiet {
                since,
                session,
                after: APART * u32::try_from(index / AT_ONCE).unwrap_or(u32::MAX),
                muted: Box::new(move |_| follows.borrow().contains_key(&open)),
            };
            let looked_up = pane.clone();
            let task = crate::phone::data::follow(
                Rc::clone(&self.server),
                client,
                pane,
                Some(agent),
                move |cx| session_of(&looked_up, cx),
                Some(quiet),
                cx,
            );
            self.quiet.borrow_mut().insert(key, task);
        }
    }

    /// Keeps where a phone's pushes go. Each field given replaces the one kept; an empty one is
    /// forgotten.
    fn register_push(
        &self,
        client: ClientId,
        device: Option<String>,
        activity: Option<String>,
        activity_start: Option<String>,
        key: Option<String>,
        cx: &App,
    ) {
        let Some(id) = self.trusted.borrow().get(&client).cloned() else { return };
        let take = |value: Option<String>, kept: &mut Option<String>| {
            if let Some(value) = value {
                *kept = Some(value).filter(|value| !value.is_empty());
            }
        };
        if activity.is_some() {
            self.pushes.borrow_mut().started.remove(&id);
        }
        {
            let mut devices = self.devices.borrow_mut();
            let Some(phone) = devices.device_mut(&id) else { return };
            take(device, &mut phone.push.device);
            take(activity, &mut phone.push.activity);
            take(activity_start, &mut phone.push.activity_start);
            if let Some(key) = key {
                phone.push.key = key;
            }
        }
        save_devices(&self.devices.borrow(), cx);
    }

    /// Keeps which notifications a phone wants, by its own switches; a switch it didn't send stays.
    fn choose_alerts(
        &self,
        client: ClientId,
        needs_you: Option<bool>,
        your_turn: Option<bool>,
        assistants: Option<bool>,
        cx: &App,
    ) {
        if needs_you.is_none() && your_turn.is_none() && assistants.is_none() {
            return;
        }
        let Some(id) = self.trusted.borrow().get(&client).cloned() else { return };
        {
            let mut devices = self.devices.borrow_mut();
            let Some(phone) = devices.device_mut(&id) else { return };
            phone.push.choose(needs_you, your_turn, assistants);
        }
        save_devices(&self.devices.borrow(), cx);
    }

    /// Phones that should hear by push: allowed, registered, and not here with the app in front.
    fn absent_phones(&self) -> Vec<pairing::Device> {
        let trusted = self.trusted.borrow();
        let away = self.away.borrow();
        let here: HashSet<&String> =
            trusted.iter().filter(|(client, _)| !away.contains(client)).map(|(_, device)| device).collect();
        self.devices.borrow().devices.iter().filter(|device| !here.contains(&device.id)).cloned().collect()
    }

    /// Looks at the panes, and pushes what changed to phones that aren't here. Notifications go
    /// only while the person is away from the Mac, and once per pane until someone has seen it
    /// (`quiet`); the Live Activity keeps up either way.
    fn push_tick(self: &Rc<Self>, cx: &mut App) {
        let Some(relay) = relay_url() else { return };
        let views = pane_views(cx);
        let now = std::time::Instant::now();
        let alerts = {
            let mut pushes = self.pushes.borrow_mut();
            let alerts = push::alerts(&pushes.before, &views);
            pushes.before = views.iter().map(|view| (view.id.clone(), view.state)).collect();
            // An assistant isn't a pane: its key stays until its thread is read.
            pushes.unseen.keep_only(|pane| pane.starts_with("assistant:") || views.iter().any(|view| view.id == pane));
            alerts
        };
        // The Mac is asked whether anyone is at it only when the answer can change something: an
        // alert to hold back, or a pane waiting to be seen.
        let asks = !alerts.is_empty() || !self.pushes.borrow().unseen.is_empty();
        let at_the_mac = asks && quiet::at_the_mac(crate::phone::presence::now(), quiet_after(cx));
        self.mark_seen(at_the_mac, cx);
        if !at_the_mac {
            self.send_alerts(&relay, alerts, cx);
        }
        let state = push::activity_state(&views);
        let seconds =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
        for phone in self.absent_phones() {
            let activity = if let Some(handle) = &phone.push.activity {
                let mut pushes = self.pushes.borrow_mut();
                let pacer = pushes.pacers.entry(phone.id.clone()).or_default();
                pacer
                    .offer(state.clone(), now)
                    .or_else(|| pacer.due(now))
                    .map(|state| (handle.clone(), push::activity_update(&state, seconds)))
            } else if let Some(handle) = &phone.push.activity_start
                && push::activity_is_busy(&state)
                && self.pushes.borrow_mut().started.insert(phone.id.clone())
            {
                Some((handle.clone(), push::activity_start(&self.mac, &state, seconds)))
            } else {
                None
            };
            if let Some((handle, payload)) = activity {
                self.send_push(&relay, &phone.id, handle, &payload, None, cx);
            }
        }
    }

    /// A phone opened, followed, typed in or answered a pane: its next alert may go out.
    fn seen(&self, pane: &str) {
        self.pushes.borrow_mut().unseen.seen(pane);
    }

    /// Clears the panes seen since the last look: those a phone has open with its app in front,
    /// and, while the person is at the Mac, those its window in front shows.
    fn mark_seen(&self, at_the_mac: bool, cx: &App) {
        if self.pushes.borrow().unseen.is_empty() {
            return;
        }
        let mut seen: Vec<String> = {
            let trusted = self.trusted.borrow();
            let away = self.away.borrow();
            let here = |client: &ClientId| trusted.contains_key(client) && !away.contains(client);
            let watching = self.watching.borrow();
            let follows = self.follows.borrow();
            watching
                .iter()
                .chain(follows.keys())
                .filter(|(client, _)| here(client))
                .map(|(_, pane)| pane.clone())
                .collect()
        };
        if at_the_mac {
            seen.extend(shown_on_mac(cx));
        }
        let mut pushes = self.pushes.borrow_mut();
        for pane in &seen {
            pushes.unseen.seen(pane);
        }
    }

    /// Pushes one notification to the phones that aren't here, as a pane's turn ending would be:
    /// not while the person is at the Mac, and not again for a pane that already told them.
    fn push_alert(self: &Rc<Self>, alert: &push::Alert, cx: &mut App) {
        let Some(relay) = relay_url() else { return };
        if quiet::at_the_mac(crate::phone::presence::now(), quiet_after(cx)) {
            return;
        }
        self.send_alerts(&relay, vec![alert.clone()], cx);
    }

    /// Sends the alerts that may go out (`quiet::Unseen`) to the phones that aren't here, each
    /// replacing its pane's earlier notification on the phone.
    fn send_alerts(self: &Rc<Self>, relay: &str, alerts: Vec<push::Alert>, cx: &mut App) {
        if alerts.is_empty() {
            return;
        }
        let phones: Vec<pairing::Device> =
            self.absent_phones().into_iter().filter(|phone| phone.push.device.is_some()).collect();
        // No phone to tell: nothing counts as told.
        if phones.is_empty() {
            return;
        }
        let alerts = self.pushes.borrow_mut().unseen.pass(alerts);
        for phone in &phones {
            let Some(handle) = &phone.push.device else { continue };
            // Only the kinds the phone switched on.
            for alert in alerts.iter().filter(|alert| phone.push.wants(alert.kind)) {
                if let Some(payload) = push::alert_payload(&phone.push.key, alert, &self.mac) {
                    self.send_push(relay, &phone.id, handle.clone(), &payload, push::collapse_id(alert), cx);
                }
            }
        }
    }

    /// Sends one push through the relay, off the main thread; forgets the handle when the relay
    /// says the phone is gone. `collapse`: the notification replaces the phone's earlier one with
    /// the same id.
    fn send_push(
        self: &Rc<Self>,
        relay: &str,
        device: &str,
        handle: String,
        payload: &serde_json::Value,
        collapse: Option<&str>,
        cx: &mut App,
    ) {
        let mut body = serde_json::json!({ "handle": handle, "payload": payload });
        if let Some(collapse) = collapse {
            body["collapse"] = collapse.into();
        }
        let body = body.to_string();
        let url = format!("{relay}/push");
        let sending = cx.background_spawn(async move { post(&url, &body) });
        let (phones, device) = (Rc::clone(self), device.to_owned());
        cx.spawn(async move |cx| {
            if sending.await == Some(410) {
                cx.update(|cx| phones.forget_push_handle(&device, &handle, cx));
            }
        })
        .detach();
    }

    fn forget_push_handle(&self, device: &str, handle: &str, cx: &App) {
        {
            let mut devices = self.devices.borrow_mut();
            let Some(phone) = devices.device_mut(device) else { return };
            for kept in [&mut phone.push.device, &mut phone.push.activity, &mut phone.push.activity_start] {
                if kept.as_deref() == Some(handle) {
                    *kept = None;
                }
            }
        }
        save_devices(&self.devices.borrow(), cx);
    }

    /// Does a pane's one-tap action in its window, or tells the phone why not.
    fn act(&self, client: ClientId, pane: &str, action: PhoneAction, nothing: &str, cx: &mut App) {
        let Some((window, workspace, found)) = find(pane, cx) else {
            return self.send(client, &ToPhone::Closed { pane: pane.to_owned() });
        };
        let done = window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |workspace, cx| workspace.phone_action(found.tab, action, window, cx))
            })
            .unwrap_or(false);
        if !done {
            self.send(client, &ToPhone::Failed { message: nothing.to_owned() });
        }
    }

    fn send(&self, client: ClientId, message: &ToPhone) {
        send_json(&self.server, client, message);
    }

    fn assistants_reach(&self) -> crate::phone::assistants::Reach {
        crate::phone::assistants::Reach { server: Rc::clone(&self.server), watching: Rc::clone(&self.assistants) }
    }

    /// Sends every allowed phone the list when it changed since it was last sent.
    fn send_list_if_changed(&self, cx: &App) {
        if self.trusted.borrow().is_empty() {
            return;
        }
        let Some(json) = list_json(cx) else { return };
        if self.last_list.borrow().as_ref() == Some(&json) {
            return;
        }
        for client in self.trusted.borrow().keys() {
            self.server.send_text(*client, json.clone());
        }
        *self.last_list.borrow_mut() = Some(json);
        // A pane that closed is followed no more.
        if !self.quiet.borrow().is_empty() {
            let open: HashSet<String> = workspace::all()
                .into_iter()
                .flat_map(|(window, workspace)| {
                    workspace.read(cx).phone_panes(cx).into_iter().map(move |pane| pane_id(window, pane.tab))
                })
                .collect();
            self.quiet.borrow_mut().retain(|(_, pane), _| open.contains(pane));
        }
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
/// Tells the phones watching simulator `udid` where an agent's finger just went on it.
pub fn simulator_touched(udid: &str, mark: akyba_core::machines::simulator::Mark, cx: &App) {
    let Some(phones) = cx
        .try_global::<PhoneState>()
        .and_then(|state| state.running.as_ref())
        .map(|running| Rc::clone(&running.phones))
    else {
        return;
    };
    let message = match mark {
        akyba_core::machines::simulator::Mark::Tap { x, y } => {
            ToPhone::SimTouch { udid: udid.to_owned(), kind: "tap", x, y, x2: None, y2: None, by: "agent" }
        }
        akyba_core::machines::simulator::Mark::Swipe { x, y, x2, y2 } => {
            ToPhone::SimTouch { udid: udid.to_owned(), kind: "swipe", x, y, x2: Some(x2), y2: Some(y2), by: "agent" }
        }
    };
    let watchers: Vec<ClientId> =
        phones.simulators.borrow().keys().filter(|(_, watched)| watched == udid).map(|(client, _)| *client).collect();
    for client in watchers {
        phones.send(client, &message);
    }
}

/// The pane each simulator is chosen for, by UDID, as phones name panes.
pub fn simulator_panes(cx: &App) -> HashMap<String, String> {
    crate::workspace::all()
        .into_iter()
        .flat_map(|(window, workspace)| {
            workspace.read(cx).simulator_tabs().into_iter().map(move |(udid, tab)| (udid, pane_id(window, tab)))
        })
        .collect()
}

pub(crate) fn pane_id(window: AnyWindowHandle, tab: TabId) -> String {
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
                let tracker = workspace.tracker().connected().then(|| workspace.tracker().name().to_owned());
                let groups = workspace
                    .phone_groups(repo)
                    .into_iter()
                    .map(|(key, name)| protocol::GroupRow { id: key.to_string_lossy().into_owned(), name })
                    .collect();
                // The phone hides a repo's pull requests too when it isn't on GitHub.
                let pull_requests =
                    crate::git::github::known_ready() && crate::git::github::on_github(repo) != Some(false);
                repos.push(protocol::Repo { id, name, tracker, groups, pull_requests });
            }
        }
        panes.extend(workspace.phone_panes(cx).into_iter().map(|pane| {
            let waiting = waiting_for(&pane, cx);
            let id = pane_id(window, pane.tab);
            let group = workspace.phone_group_of(pane.tab).map(|group| group.to_string_lossy().into_owned());
            // Which account its agent runs on, once that agent has more than one to tell apart.
            let account = workspace.account_in(pane.tab).and_then(|(agent, id)| {
                let name = crate::agents::accounts::shown_name(agent, &id, workspace.settings())?;
                Some(protocol::Account { id, name })
            });
            protocol::Pane {
                group,
                account,
                id: id.clone(),
                repo: pane.repo.to_string_lossy().into_owned(),
                name: pane.name,
                state: protocol::state_name(pane.state),
                agent: pane.agent.map(protocol::agent_name),
                waiting,
                details: pane.details,
                servers: servers_of(&id, cx),
                model: cx.global::<PhoneState>().statuses.get(&id).and_then(|status| status.model.clone()),
                context: cx.global::<PhoneState>().statuses.get(&id).and_then(|status| status.context),
            }
        }));
    }
    let ready = crate::agents::agent_choice::ready(cx);
    let accounts = accounts_rows(&ready);
    let agents = ready.into_iter().map(protocol::agent_name).collect();
    let default_agent = protocol::agent_name(crate::agents::agent_choice::current(cx));
    serde_json::to_string(&ToPhone::Panes { repos, panes, agents, default_agent, accounts }).ok()
}

/// What a pane waits for, as phones show it: what its hooks said, with the answers on its screen;
/// else, when a selector is on the screen without a hook having said so (a question, a plan to
/// approve, an older plugin, a subagent asking after the turn ended), that question and its answers.
fn waiting_for(pane: &PhonePane, cx: &App) -> Option<protocol::Waiting> {
    let screen = pane.view.read(cx).terminal().screen_text();
    protocol::Waiting::for_pane(pane.waiting.as_ref(), &screen)
}

/// The dev servers a pane runs, where a phone opens them: only while the tailnet runs.
fn servers_of(pane: &str, cx: &App) -> Vec<protocol::Server> {
    let state = cx.global::<PhoneState>();
    let akyba_tailscale::State::Running { name, .. } = &state.tailscale else { return Vec::new() };
    state
        .servers
        .get(pane)
        .into_iter()
        .flatten()
        .map(|&port| protocol::Server { port, url: akyba_core::phone::servers::url(name, port) })
        .collect()
}

/// How often panes' dev servers are looked for.
const SERVERS_EVERY: Duration = Duration::from_secs(3);

/// Finds the dev servers panes run, every few seconds while the tailnet runs, and makes each
/// reachable on the tailnet at the same port: a listener per port while a pane serves on it,
/// closed when none does. Each listener holds two threads (Akyba's and libtailscale's), and dev
/// servers come and go on new ports all day, so one kept for the node's life piled up hundreds.
/// Nothing while the tailnet doesn't run.
fn watch_servers(cx: &mut App) -> Task<()> {
    let live: Arc<std::sync::Mutex<HashSet<u16>>> = Arc::default();
    // A port that couldn't be served is kept as None, so it isn't tried again every few seconds
    // until it goes and comes back.
    let mut forwarded: HashMap<u16, Option<akyba_tailscale::Closer>> = HashMap::new();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SERVERS_EVERY).await;
            let shells = cx.update(|cx| {
                if !matches!(cx.global::<PhoneState>().tailscale, akyba_tailscale::State::Running { .. }) {
                    return None;
                }
                Some(
                    workspace::all()
                        .into_iter()
                        .flat_map(|(window, workspace)| {
                            workspace
                                .read(cx)
                                .phone_panes(cx)
                                .into_iter()
                                .filter_map(|pane| Some((pane_id(window, pane.tab), pane.view.read(cx).shell_pid()?)))
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>(),
                )
            });
            let found = match shells {
                Some(shells) => cx.background_spawn(async move { pane_servers(&shells) }).await,
                None => HashMap::new(),
            };
            let ports: HashSet<u16> = found.values().flatten().copied().collect();
            live.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone_from(&ports);
            forwarded.retain(|port, closer| {
                let serving = ports.contains(port);
                if let (false, Some(closer)) = (serving, closer) {
                    closer.close();
                }
                serving
            });
            let node = cx.update(|cx| node(cx));
            let new: Vec<u16> = ports.iter().copied().filter(|port| !forwarded.contains_key(port)).collect();
            for port in new {
                let (Some(node), live) = (node.clone(), Arc::clone(&live)) else { continue };
                let closer = cx
                    .background_spawn(async move {
                        let open = move || live.lock().is_ok_and(|live| live.contains(&port));
                        let local = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                        node.listen(port)
                            .and_then(|listener| akyba_tailscale::forward_while(listener, local, open))
                            .inspect_err(|error| eprintln!("Phone: the tailnet couldn't serve port {port}: {error}"))
                            .ok()
                    })
                    .await;
                forwarded.insert(port, closer);
            }
            // Phones hear of it with the next list, which goes out when it changes.
            cx.update(|cx| {
                if cx.global::<PhoneState>().servers != found {
                    cx.global_mut::<PhoneState>().servers = found;
                }
            });
        }
    })
}

/// How often panes' models and context are looked at.
const STATUSES_EVERY: Duration = Duration::from_secs(3);

/// Keeps each pane's model and how full its context is, for the pane list: from what Akyba's
/// status line kept for its session, else its transcript's last answer. Phones hear of a change
/// with the next list.
fn watch_statuses(cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(STATUSES_EVERY).await;
            let sessions = cx.update(|cx| {
                workspace::all()
                    .into_iter()
                    .flat_map(|(window, workspace)| {
                        let workspace = workspace.read(cx);
                        workspace
                            .phone_panes(cx)
                            .into_iter()
                            .filter_map(|pane| {
                                Some((pane_id(window, pane.tab), workspace.phone_reading(pane.tab, cx).1?))
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            });
            let found: HashMap<String, akyba_core::phone::status::Status> = cx
                .background_spawn(async move {
                    sessions
                        .into_iter()
                        .map(|(pane, session)| (pane, crate::phone::agents::pane_status(&session)))
                        .filter(|(_, status)| status.model.is_some() || status.context.is_some())
                        .collect()
                })
                .await;
            cx.update(|cx| {
                if cx.global::<PhoneState>().statuses != found {
                    cx.global_mut::<PhoneState>().statuses = found;
                }
            });
        }
    })
}

/// Each pane's dev servers, from `lsof` and `ps`, given the panes' shells. Blocks.
fn pane_servers(shells: &[(String, u32)]) -> HashMap<String, Vec<u16>> {
    use akyba_core::phone::servers;
    let run = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default()
    };
    let listening = servers::listening(&run("/usr/sbin/lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pn"]));
    if listening.is_empty() {
        return HashMap::new();
    }
    let ps = run("/bin/ps", &["-Ao", "pid=,ppid="]);
    shells
        .iter()
        .map(|(pane, shell)| {
            let ports =
                servers::ports_of(&listening, &servers::descendants(&ps, *shell), Channel::current().phone_port());
            (pane.clone(), ports)
        })
        .filter(|(_, ports)| !ports.is_empty())
        .collect()
}

/// The pane a phone named: its window, its workspace and it.
/// Reads the conflicts in a pane's checkout off the main thread, then asks the agent working there
/// (or a new one) to resolve them, as the Mac's Resolve does.
fn resolve_conflicts(server: Rc<Server>, client: ClientId, pane: String, folder: Option<PathBuf>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let conflicts = match folder {
            Some(folder) => cx.background_spawn(async move { akyba_core::git::conflicts::read(&folder) }).await,
            None => None,
        };
        cx.update(|cx| {
            let Some(conflicts) = conflicts else {
                send_json(
                    &server,
                    client,
                    &ToPhone::Failed { message: "There are no conflicts there any more.".into() },
                );
                return;
            };
            let action = PhoneAction::ResolveConflicts(conflicts.message());
            let done = find(&pane, cx).is_some_and(|(window, workspace, found)| {
                window
                    .update(cx, |_, window, cx| {
                        workspace.update(cx, |workspace, cx| workspace.phone_action(found.tab, action, window, cx))
                    })
                    .unwrap_or(false)
            });
            if !done {
                send_json(&server, client, &ToPhone::Closed { pane });
            }
        });
    })
    .detach();
}

fn find(pane: &str, cx: &App) -> Option<(AnyWindowHandle, Entity<Workspace>, PhonePane)> {
    workspace::all().into_iter().find_map(|(window, workspace)| {
        let found =
            workspace.read(cx).phone_panes(cx).into_iter().find(|candidate| pane_id(window, candidate.tab) == pane)?;
        Some((window, workspace, found))
    })
}

/// What a phone reads about the pane it named besides its terminal; nothing once it has closed.
/// How long a pasted picture takes the agent to attach, before anything more is typed.
const PICTURE_SETTLES: Duration = Duration::from_millis(1200);
/// How long any other paste takes to land.
const PASTE_SETTLES: Duration = Duration::from_millis(200);

/// Pastes `text` into a pane as if dropped there; `false` when the pane has gone.
pub(crate) fn paste_into(pane: &str, text: &str, cx: &mut App) -> bool {
    let Some((_, _, found)) = find(pane, cx) else { return false };
    found.view.update(cx, |view, _| view.paste(text));
    true
}

/// A pane's agent session, found by its id alone: cheaper than [`find`], which reads every pane's
/// chips, for a follower that asks every second.
fn session_of(pane: &str, cx: &App) -> Option<workspace::SessionFile> {
    workspace::all().into_iter().find_map(|(window, workspace)| {
        let tab = pane.strip_prefix(&format!("{}-", window.window_id().as_u64()))?.parse().ok()?;
        workspace.read(cx).phone_reading(TabId(tab), cx).1
    })
}

fn reading(pane: &str, cx: &App) -> (Option<std::path::PathBuf>, Option<workspace::SessionFile>) {
    find(pane, cx).map_or((None, None), |(_, workspace, found)| workspace.read(cx).phone_reading(found.tab, cx))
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

/// Moves a pane (by its id) into `group`, or its repo's Ungrouped with none: `false` when the
/// pane or group isn't there.
fn move_pane(pane: &str, group: Option<PathBuf>, cx: &mut App) -> bool {
    let Some((window, workspace, found)) = find(pane, cx) else { return false };
    window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.move_to_group_or_ungrouped(found.tab, group, window, cx))
        })
        .unwrap_or(false)
}

/// The window and workspace with `group`.
fn holding_group(group: &Path, cx: &App) -> Option<(AnyWindowHandle, Entity<Workspace>)> {
    workspace::all().into_iter().find(|(_, workspace)| workspace.read(cx).has_group(group))
}

/// Reads a repo's open pull requests off the main thread and sends them, each with the pane
/// already on it.
fn pull_requests(server: Rc<Server>, client: ClientId, repo: String, cx: &mut App) {
    if !crate::git::github::known_ready() {
        let error =
            Some("To see pull requests, sign in to GitHub on the Mac, in Akyba's Settings → Integrations.".to_owned());
        send_json(&server, client, &ToPhone::PullRequests { repo, items: Vec::new(), error });
        return;
    }
    let root = PathBuf::from(&repo);
    cx.spawn(async move |cx| {
        let listed = cx.background_spawn(async move { crate::git::github::open_pull_requests(&root) }).await;
        cx.update(|cx| {
            let Some(listed) = listed else {
                let error = Some("GitHub didn't answer.".to_owned());
                send_json(&server, client, &ToPhone::PullRequests { repo, items: Vec::new(), error });
                return;
            };
            let holder = workspace_of(Path::new(&repo), cx);
            let items = listed
                .iter()
                .map(|pull_request| {
                    let pane = holder.as_ref().and_then(|(window, workspace)| {
                        workspace.read(cx).pane_for_pull_request(pull_request).map(|tab| pane_id(*window, tab))
                    });
                    protocol::PullRequestRow::new(pull_request, pane)
                })
                .collect();
            send_json(&server, client, &ToPhone::PullRequests { repo, items, error: None });
        });
    })
    .detach();
}

/// Sends every automation, read off the main thread; with `pause`, pauses or resumes one first.
fn automations(server: Rc<Server>, client: ClientId, pause: Option<(String, bool)>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let (book, found) = cx
            .background_spawn(async move {
                let Some((id, on)) = pause else { return (crate::agents::routines_view::read_book(), true) };
                crate::agents::routines_view::change_book(|book| {
                    let found =
                        book.routines.iter_mut().find(|routine| routine.id == id).map(|routine| routine.on = on);
                    (book.clone(), found.is_some())
                })
                .unwrap_or_default()
            })
            .await;
        cx.update(|cx| {
            if !found {
                send_json(
                    &server,
                    client,
                    &ToPhone::Failed { message: "That automation isn't there any more.".into() },
                );
            }
            send_json(&server, client, &ToPhone::Automations { items: automation_rows(&book, cx) });
        });
    })
    .detach();
}

/// The automations as a phone lists them, each with its newest run and the pane that run opened.
fn automation_rows(book: &akyba_core::agents::routines::Book, cx: &App) -> Vec<protocol::AutomationRow> {
    let now = crate::git::worktrees_view::now();
    let open = workspace::all();
    book.routines
        .iter()
        .map(|routine| {
            let last = book.runs.iter().rev().find(|run| run.routine == routine.id).map(|run| protocol::LastRun {
                due: run.due,
                state: if run.ran.is_some() { "ran" } else { "missed" },
                ran: run.ran,
                pane: open.iter().find_map(|(window, workspace)| {
                    workspace.read(cx).pane_of_run(&routine.id, run.due).map(|tab| pane_id(*window, tab))
                }),
            });
            protocol::AutomationRow {
                id: routine.id.clone(),
                name: routine.name.clone(),
                repo: routine.folder.display().to_string(),
                schedule: routine.schedule.describe(),
                agent: protocol::agent_name(routine.agent),
                on: routine.on,
                fresh_worktree: routine.fresh_worktree,
                next: routine.on.then(|| akyba_core::agents::routines::next_time(routine, now)).flatten(),
                last,
            }
        })
        .collect()
}

/// Runs an automation now, as its Run now does, and answers with the pane it opened.
fn run_automation(server: Rc<Server>, client: ClientId, id: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        let book = cx.background_spawn(async { crate::agents::routines_view::read_book() }).await;
        cx.update(|cx| {
            let message = match book.routine(&id).cloned() {
                None => ToPhone::Failed { message: "That automation isn't there any more.".into() },
                Some(routine) => {
                    match crate::agents::routines_view::run_routine(routine, crate::git::worktrees_view::now(), cx) {
                        Some((window, tab)) => ToPhone::Opened { pane: pane_id(window, tab) },
                        None => ToPhone::Failed { message: "Akyba has no window open to run it in.".into() },
                    }
                }
            };
            send_json(&server, client, &message);
        });
    })
    .detach();
}

/// Starts `agent` on pull request `number` in `repo`, as the Mac's Start does, then answers with
/// the new pane, or why it didn't start.
fn start_pull_request(
    server: Rc<Server>,
    client: ClientId,
    repo: &str,
    number: u64,
    agent: akyba_core::agents::Agent,
    group: Option<String>,
    cx: &mut App,
) {
    let root = PathBuf::from(repo);
    cx.spawn(async move |cx| {
        let listed = {
            let root = root.clone();
            cx.background_spawn(async move { crate::git::github::open_pull_requests(&root) }).await
        };
        cx.update(|cx| {
            let failed = |message: &str| ToPhone::Failed { message: message.to_owned() };
            let Some(pull_request) = listed.into_iter().flatten().find(|pull_request| pull_request.number == number)
            else {
                send_json(&server, client, &failed("That pull request isn't open any more."));
                return;
            };
            let Some((window, workspace)) = workspace_of(&root, cx) else {
                send_json(&server, client, &failed("That repository isn't open on the Mac."));
                return;
            };
            let answer = Rc::clone(&server);
            let started: workspace::Started = Box::new(move |tab, _| {
                let message = match tab {
                    Some(tab) => ToPhone::Opened { pane: pane_id(window, tab) },
                    None => ToPhone::Failed { message: "The pull request's branch couldn't be checked out.".into() },
                };
                send_json(&answer, client, &message);
            });
            let _ = window.update(cx, |_, window, cx| {
                workspace.update(cx, |_, cx| {
                    Workspace::start_pull_request_in(
                        root.clone(),
                        pull_request,
                        agent,
                        group.map(PathBuf::from),
                        started,
                        window,
                        cx,
                    );
                });
            });
        });
    })
    .detach();
}

/// The window and workspace holding `repo`.
/// Each ready agent's accounts, when it has more than one, the default marked: what a start may
/// name.
fn accounts_rows(
    ready: &[akyba_core::agents::Agent],
) -> std::collections::BTreeMap<&'static str, Vec<protocol::AccountRow>> {
    let settings = crate::settings::load();
    ready
        .iter()
        .filter_map(|agent| {
            let accounts = crate::agents::accounts::of(*agent, &settings);
            if accounts.len() < 2 {
                return None;
            }
            let default = crate::agents::accounts::default_for(*agent, &settings);
            let rows = accounts
                .into_iter()
                .map(|choice| protocol::AccountRow { default: choice.id == default, id: choice.id, name: choice.name })
                .collect();
            Some((protocol::agent_name(*agent), rows))
        })
        .collect()
}

/// Has the next start of `agent` in `repo`'s window use `account`, when one is named: as New
/// agent's account choice does.
fn pick_account(repo: &str, agent: akyba_core::agents::Agent, account: Option<String>, cx: &mut App) {
    let Some(account) = account else { return };
    if let Some((_, workspace)) = workspace_of(Path::new(repo), cx) {
        workspace.update(cx, |workspace, cx| workspace.pick_account(Some((agent, account)), cx));
    }
}

fn workspace_of(repo: &Path, cx: &App) -> Option<(AnyWindowHandle, gpui_kit::Entity<Workspace>)> {
    workspace::all().into_iter().find(|(_, workspace)| workspace.read(cx).repos().iter().any(|known| known == repo))
}

/// A repo's tickets, as the message phones get.
fn tickets_json(repo: &str, cx: &App) -> Option<String> {
    let (window, workspace) = workspace_of(Path::new(repo), cx)?;
    let found = workspace.read(cx).phone_tickets(Path::new(repo), cx);
    let tickets = found
        .tickets
        .iter()
        .map(|(ticket, tab)| protocol::TicketRow::new(ticket, tab.map(|tab| pane_id(window, tab))))
        .collect();
    let message = ToPhone::Tickets {
        repo: repo.to_owned(),
        tracker: found.tracker,
        tickets,
        loading: found.loading,
        error: found.problem,
    };
    serde_json::to_string(&message).ok()
}

/// Starts an agent on a ticket in `repo`, as its Tickets panel would: the new pane's id.
fn start_ticket(repo: &Path, key: &str, agent: akyba_core::agents::Agent, cx: &mut App) -> Option<String> {
    let (window, workspace) = workspace_of(repo, cx)?;
    let tab = window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.start_ticket_in(repo, key, agent, window, cx))
        })
        .ok()
        .flatten()?;
    Some(pane_id(window, tab))
}

/// Starts work named by hand in `repo`, as New agent would with a typed name; the pane's id.
fn start_named(repo: &Path, name: &str, agent: akyba_core::agents::Agent, cx: &mut App) -> Option<String> {
    let (window, workspace) = workspace_of(repo, cx)?;
    let tab = window
        .update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.start_named_in(repo, name, agent, window, cx))
        })
        .ok()
        .flatten()?;
    Some(pane_id(window, tab))
}

/// Sends this Mac's stats (`this_mac` reads them) to whoever watches every couple of seconds,
/// when they moved or a while has passed. Runs until dropped.
fn look_at_stats(server: Rc<Server>, watch: Rc<RefCell<StatsWatch>>, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        // The first look comes a moment after start.
        let mut wait = Duration::from_millis(400);
        loop {
            cx.background_executor().timer(wait).await;
            wait = stats::EVERY;
            let Some(next) = cx.update(|cx| crate::machines::this_mac::stats(cx)) else { continue };
            let mut watching = watch.borrow_mut();
            let since = watching.last.as_ref().map_or(Duration::MAX, |(_, at)| at.elapsed());
            if !stats::worth_sending(watching.last.as_ref().map(|(last, _)| last), &next, since) {
                continue;
            }
            let Ok(json) = serde_json::to_string(&ToPhone::Stats(Report::new(next.clone()))) else { continue };
            for client in &watching.watchers {
                server.send_text(*client, json.clone());
            }
            watching.last = Some((next, std::time::Instant::now()));
        }
    })
}

/// Which Mac this is: its id, kept in the data folder. Its model and system are `this_mac`'s,
/// added as it's welcomed.
fn machine() -> Rc<RefCell<Option<Machine>>> {
    let id = settings::data_dir().and_then(|dir| stats::machine_id(&dir.join("machine-id")));
    Rc::new(RefCell::new(id.map(|id| Machine { id, model: None, os: None })))
}

/// Akyba's own Tailscale node while it runs, which links to other Macs go through (Machines).
pub fn node(cx: &App) -> Option<Arc<akyba_tailscale::Node>> {
    cx.try_global::<PhoneState>()?.running.as_ref()?.node.as_ref().map(|open| Arc::clone(&open.node))
}

/// The name devices reach this Mac by, while the tailnet runs.
pub fn host(cx: &App) -> Option<String> {
    match &cx.try_global::<PhoneState>()?.tailscale {
        akyba_tailscale::State::Running { name, .. } => Some(name.clone()),
        _ => None,
    }
}

/// What phones and other Macs call this Mac: its name, and in Akyba Test that it's the test app's.
pub fn mac_name() -> String {
    Channel::current().mac_name(own_name())
}

/// The Mac's name as people know it (Settings → General → About), else its host name.
fn own_name() -> String {
    // A spike names a made-up Mac (`AKYBA_MAC_NAME=Sam's MacBook`).
    if let Ok(name) = std::env::var("AKYBA_MAC_NAME") {
        return name;
    }
    let computer = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok();
    computer
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "This Mac".to_owned())
}

/// Where the paired phones are kept.
fn devices_file() -> Option<std::path::PathBuf> {
    settings::data_dir().map(|dir| dir.join("phones.json"))
}

fn load_devices() -> Devices {
    devices_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Saves the paired phones, readable only by this user, off the main thread.
fn save_devices(devices: &Devices, cx: &App) {
    let Some(path) = devices_file() else { return };
    let Ok(json) = serde_json::to_string_pretty(devices) else { return };
    settings::save_private(path, json, cx);
}

/// The window to ask in: the one in front, else the first open.
fn asking_window(cx: &App) -> Option<AnyWindowHandle> {
    let open = workspace::all();
    cx.active_window()
        .filter(|front| open.iter().any(|(window, _)| window == front))
        .or_else(|| open.first().map(|(window, _)| *window))
}

/// Asks the person at the Mac whether a phone may use Akyba; `answered` hears their answer once.
/// Returns the window the question is open in; none when there's no window to ask in.
fn ask(
    name: &str,
    kind: pairing::DeviceKind,
    answered: impl Fn(bool, &mut App) + 'static,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let window = asking_window(cx)?;
    let question = akyba_core::machines::devices::Question::about(name, kind);
    // Akyba in the background: the dialog alone would go unseen.
    if cx.active_window().is_none() && !crate::spike::is_automated() {
        crate::shell::notify::post("phone-pairing", &question.notice, "Allow it in Akyba.", true);
    }
    let answered = Rc::new(RefCell::new(Some(answered)));
    window
        .update(cx, |_, window, cx| {
            window.open_dialog(cx, move |dialog, _, _| {
                let (allow, refuse) = (Rc::clone(&answered), Rc::clone(&answered));
                let body = chrome::over_buttons(
                    div()
                        .text_scale(akyba_design::text::BODY)
                        .text_color(theme::color(akyba_design::color::INK_MUTED))
                        .child(question.words.clone()),
                    chrome::Above::Words,
                    div().flex().justify_end().child(chrome::button_group(
                        akyba_design::space::SPACE_2,
                        [
                            chrome::button("phone-refuse", "Don't allow", false).on_click(move |_, window, cx| {
                                if let Some(answered) = refuse.borrow_mut().take() {
                                    answered(false, cx);
                                }
                                window.close_dialog(cx);
                            }),
                            chrome::button("phone-allow", "Allow", true).on_click(move |_, window, cx| {
                                if let Some(answered) = allow.borrow_mut().take() {
                                    answered(true, cx);
                                }
                                window.close_dialog(cx);
                            }),
                        ],
                    )),
                );
                chrome::question(dialog, question.title, akyba_design::size::DIALOG_MEDIUM, body).on_close({
                    let answered = Rc::clone(&answered);
                    move |_, _, cx| {
                        // Closed without an answer: a no.
                        if let Some(answered) = answered.borrow_mut().take() {
                            answered(false, cx);
                        }
                    }
                })
            });
            window.window_handle()
        })
        .ok()
}

/// Pushes that panes went on in another account, `pane` the first of them. Its kind, all that the relay
/// and Apple see, is one phones know: a turn that failed, which is what began it.
pub fn tell_of_move(pane: String, title: String, body: String, cx: &mut App) {
    let running = cx.try_global::<PhoneState>().and_then(|state| state.running.as_ref());
    let Some(phones) = running.map(|running| Rc::clone(&running.phones)) else { return };
    phones.push_alert(&push::Alert { pane, kind: "failed", title, body, answerable: false }, cx);
}

/// Tells the phones and linked Macs that follow the assistants what happened. An assistant whose
/// thread someone has in front of them has been read up to it.
pub fn assistants_changed(events: &[akyba_core::assistants::service::Event], cx: &mut App) {
    use akyba_core::assistants::service::Event;
    let running = cx.try_global::<PhoneState>().and_then(|state| state.running.as_ref());
    let Some(phones) = running.map(|running| Rc::clone(&running.phones)) else { return };
    phones.assistants_reach().tell(events, cx);
    let followed = phones.assistants.borrow().read_by(|client| !phones.away.borrow().contains(&client));
    let said = |id: &String| {
        events
            .iter()
            .any(|event| !matches!(event, Event::Changed { .. } | Event::Working { .. }) && event.assistant() == id)
    };
    for id in followed.iter().filter(|id| said(id)) {
        crate::assistants::read(id, cx);
    }
}

/// Pushes an assistant's news to the phones that aren't here, once until its thread is read.
pub fn push_assistant(alert: &push::Alert, cx: &mut App) {
    let running = cx.try_global::<PhoneState>().and_then(|state| state.running.as_ref());
    let Some(phones) = running.map(|running| Rc::clone(&running.phones)) else { return };
    phones.push_alert(alert, cx);
}

/// Someone read an assistant's thread: its next news may reach the phones again.
pub fn assistant_seen(assistant: &str, cx: &App) {
    let running = cx.try_global::<PhoneState>().and_then(|state| state.running.as_ref());
    if let Some(running) = running {
        running.phones.seen(&push::assistant_key(assistant));
    }
}

/// Tells Settings → Devices that something on it changed.
pub fn tell_settings(cx: &mut App) {
    if cx.has_global::<PhoneState>() {
        cx.update_global::<PhoneState, _>(|_, _| {});
    }
}

/// The device asking to be allowed, if one is.
pub fn asking(cx: &App) -> Option<Asking> {
    cx.try_global::<PhoneState>()?.running.as_ref()?.phones.asking.borrow().clone()
}

/// Answers a device's request from Settings, and closes the question asked about it. Nothing when
/// it isn't the one asking any more: an Allow is only ever for the device whose row it was on.
pub fn answer(client: ClientId, allowed: bool, cx: &mut App) {
    let running = cx.try_global::<PhoneState>().and_then(|state| state.running.as_ref());
    let Some(phones) = running.map(|running| Rc::clone(&running.phones)) else { return };
    if phones.asking.borrow().as_ref().is_some_and(|asking| asking.client == client) {
        phones.close_question(cx);
        phones.answered(client, allowed, cx);
    }
}

/// `AKYBA_PHONE_ANSWER=allow|deny` answers a phone's request after `AKYBA_PHONE_ANSWER_AFTER` seconds
/// (else 4), as the person would, for spikes.
fn spike_answer(client: ClientId, cx: &mut App) {
    let Ok(answer) = std::env::var("AKYBA_PHONE_ANSWER") else { return };
    let after = std::env::var("AKYBA_PHONE_ANSWER_AFTER").ok().and_then(|seconds| seconds.parse().ok()).unwrap_or(4);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        cx.update(|cx| self::answer(client, answer == "allow", cx));
    })
    .detach();
}

/// `AKYBA_PHONE_FORGET=6` removes every allowed phone after 6 seconds, as Remove in Settings would,
/// for spikes.
fn spike_forget(cx: &mut App) {
    let Some(after) = std::env::var("AKYBA_PHONE_FORGET").ok().and_then(|seconds| seconds.parse().ok()) else {
        return;
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        cx.update(|cx| {
            let ids: Vec<String> = cx.global::<PhoneState>().allowed().into_iter().map(|phone| phone.id).collect();
            for id in ids {
                remove(&id, cx);
            }
        });
    })
    .detach();
}

/// Where pushes go: Akyba's relay (`relay/`) on Cloudflare. `AKYBA_RELAY_URL` points a test at
/// another one, and an empty one turns pushes off.
fn relay_url() -> Option<String> {
    match std::env::var("AKYBA_RELAY_URL") {
        Ok(url) => Some(url.trim_end_matches('/').to_owned()).filter(|url| !url.is_empty()),
        Err(_) => Some(RELAY_URL.to_owned()),
    }
}

/// Akyba's own relay: it holds the push key, so it can't ship inside every copy of Akyba.
const RELAY_URL: &str = "https://akyba-relay.akyba.workers.dev";

/// Every pane of every window, as pushes see them.
fn pane_views(cx: &App) -> Vec<push::PaneView> {
    workspace::all()
        .into_iter()
        .flat_map(|(window, workspace)| {
            workspace.read(cx).phone_panes(cx).into_iter().map(move |pane| push::PaneView {
                id: pane_id(window, pane.tab),
                name: pane.name,
                state: pane.state,
                waiting: pane.waiting.as_ref().map(|waiting| protocol::Waiting::of(waiting).text),
                answerable: pane
                    .waiting
                    .as_ref()
                    .is_some_and(|waiting| protocol::Waiting::of(waiting).kind == "permission"),
            })
        })
        .collect()
}

/// How long after the person last touched the Mac the phone hears again (Settings → Devices).
fn quiet_after(cx: &App) -> Duration {
    workspace::all().first().map_or(quiet::QUIET_AFTER, |(_, workspace)| {
        Duration::from_secs(u64::from(workspace.read(cx).settings().phone_quiet_minutes) * 60)
    })
}

/// The panes the Mac's window in front shows; none while another app is in front.
fn shown_on_mac(cx: &App) -> Vec<String> {
    let Some(active) = cx.active_window() else { return Vec::new() };
    let mut shown = Vec::new();
    for (window, workspace) in workspace::all() {
        if window.window_id() == active.window_id() {
            shown.extend(workspace.read(cx).phone_shown_tabs().into_iter().map(|tab| pane_id(window, tab)));
        }
    }
    shown
}

/// POSTs JSON; the status, or `None` when the relay couldn't be reached.
fn post(url: &str, body: &str) -> Option<u16> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let response = agent.post(url).header("content-type", "application/json").send(body).ok()?;
    Some(response.status().as_u16())
}

/// Whether a message is about a repo's files or their changes (Machines).
fn is_about_files(message: &FromPhone) -> bool {
    matches!(
        message,
        FromPhone::ListFiles { .. }
            | FromPhone::ReadFile { .. }
            | FromPhone::WriteFile { .. }
            | FromPhone::FileOp { .. }
            | FromPhone::WatchFiles { .. }
            | FromPhone::Stage { .. }
            | FromPhone::Revert { .. }
            | FromPhone::GitState { .. }
            | FromPhone::Hunk { .. }
            | FromPhone::AutomationBook
            | FromPhone::StartAttempts { .. }
            | FromPhone::Attempts { .. }
            | FromPhone::KeepAttempt { .. }
            | FromPhone::SaveAutomation { .. }
            | FromPhone::DeleteAutomation { .. }
    )
}

/// Sends a repo's attempts with what each changed; with `keep` (a group's stem and an attempt's
/// number), keeps that one first, its group's others archived.
fn attempts(server: Rc<Server>, client: ClientId, repo: String, keep: Option<(String, usize)>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let folder = PathBuf::from(&repo);
        let read = cx.background_spawn(async move { akyba_core::agents::best_of::read(&folder) }).await;
        if let Some((stem, number)) = keep {
            let others: Vec<akyba_core::git::worktrees::Worktree> = read
                .iter()
                .find(|attempts| attempts.group.stem == stem)
                .map(|attempts| {
                    attempts
                        .group
                        .attempts
                        .iter()
                        .filter(|(other, _)| *other != number)
                        .map(|(_, worktree)| worktree.clone())
                        .collect()
                })
                .unwrap_or_default();
            cx.update(|cx| {
                if let Some((_, workspace)) = workspace_of(Path::new(&repo), cx) {
                    workspace.update(cx, |workspace, cx| workspace.keep_attempt_in(PathBuf::from(&repo), others, cx));
                }
            });
            return;
        }
        send_json(&server, client, &ToPhone::Attempts { repo, groups: read });
    })
    .detach();
}

/// A change to the automations, made off the main thread.
type BookChange = Box<dyn FnOnce(&mut akyba_core::agents::routines::Book) + Send>;

/// Sends a client every automation with its runs, after `change` when there is one (Machines).
fn automation_book(server: Rc<Server>, client: ClientId, change: Option<BookChange>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let book = cx
            .background_spawn(async move {
                if let Some(change) = change {
                    crate::agents::routines_view::change_book(change);
                }
                crate::agents::routines_view::read_book()
            })
            .await;
        cx.update(|cx| {
            // In this Mac's words, for a Mac that can't read a schedule's shape.
            let described =
                book.routines.iter().map(|routine| (routine.id.clone(), routine.schedule.describe())).collect();
            // The pane each one's last run still has open.
            let open = book
                .routines
                .iter()
                .filter_map(|routine| {
                    let run = book.runs.iter().rev().find(|run| run.routine == routine.id && run.ran.is_some())?;
                    crate::workspace::all().into_iter().find_map(|(window, workspace)| {
                        let tab = workspace.read(cx).pane_of_run(&routine.id, run.due)?;
                        Some((routine.id.clone(), pane_id(window, tab)))
                    })
                })
                .collect();
            let book = book.with_newest_runs(20);
            let message = ToPhone::AutomationBook { book, described, open };
            // A spike plays a newer Mac (`AKYBA_FAKE_NEWER_SCHEDULE=1`): its first schedule in a shape
            // this version doesn't know.
            if std::env::var_os("AKYBA_FAKE_NEWER_SCHEDULE").is_some()
                && let Ok(mut json) = serde_json::to_value(&message)
            {
                json["book"]["routines"][0]["schedule"] = serde_json::json!({ "phase": "full" });
                let first = json["book"]["routines"][0]["id"].as_str().unwrap_or_default().to_owned();
                json["described"][first] = serde_json::json!("Mondays and Thursdays at 07:30");
                server.send_text(client, json.to_string());
                return;
            }
            send_json(&server, client, &message);
        });
    })
    .detach();
}

/// Sends a client this Mac's plans' usage, at once and again each time it changes (Machines).
fn watch_usage(server: Rc<Server>, client: ClientId, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let mut last: Option<Vec<akyba_core::agents::usage::Plan>> = None;
        loop {
            let plans = cx.update(|cx| {
                let settings = crate::settings::load();
                crate::agents::usage::plans(&settings, cx)
                    .into_iter()
                    .map(|plan| akyba_core::agents::usage::Plan {
                        agent: protocol::agent_name(plan.agent).to_owned(),
                        account: plan.account,
                        name: plan.name,
                        limits: plan.limits,
                    })
                    .collect::<Vec<_>>()
            });
            if last.as_ref() != Some(&plans) {
                send_json(&server, client, &ToPhone::Usage { plans: plans.clone() });
                last = Some(plans);
            }
            cx.background_executor().timer(std::time::Duration::from_secs(15)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn other_macs_know_akyba_by_its_page() {
        assert!(super::PAGE.starts_with(akyba_phone::GREETING));
    }
}
