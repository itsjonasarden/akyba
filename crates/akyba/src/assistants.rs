//! Assistants in the app: the service starts with Akyba and runs in the background, with no
//! window of its own yet. Each minute every assistant's due work starts off the main thread (fetch,
//! triage, the digest, the status, tasks); its runs' tool calls come back on a socket of their own;
//! what needs the person becomes a Mac notification, and a push to their phone when they're away.
//! The rest of the app reaches it through the functions here, as phones and linked Macs do
//! (`phone/assistants.rs`). Its window is [`window`], and the one shown stands in the main window's
//! corner ([`corner`]).

pub mod conversation;
pub mod corner;
pub mod http;
pub mod learned;
pub mod sprites;
pub mod window;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use akyba_bridge::{Bridge, HookCall};
use akyba_core::agents::Agent;
use akyba_core::assistants::Assistant;
use akyba_core::assistants::bundle::{Arriving, Part};
use akyba_core::assistants::catalogue::{self, Places, Server, Transport};
use akyba_core::assistants::connections::{self, Vault};
use akyba_core::assistants::engine::Usage;
use akyba_core::assistants::learning::{Change, Fact, Rule};
use akyba_core::assistants::mcp::{self, Connection, Pool};
use akyba_core::assistants::oauth::Client;
use akyba_core::assistants::policy::Tool;
use akyba_core::assistants::service::{Act, Event, Row, Service, Setup};
use akyba_core::assistants::thread::Message;
use gpui_kit::{App, AppContext as _, Global, Task};

/// How often each assistant's due work runs.
const TICK_EVERY: Duration = Duration::from_mins(1);
/// How often the agents' MCP setups are read again.
const CATALOGUE_EVERY: Duration = Duration::from_mins(10);

/// The running assistants.
pub struct Assistants {
    pub service: Arc<Service>,
    pool: Arc<Pool>,
    servers: Arc<Mutex<Vec<Server>>>,
    data_dir: PathBuf,
    /// The assistants on their way to another Mac, by their move.
    leaving: HashMap<String, String>,
    /// Those on their way here, by who sends them and their move.
    arriving: HashMap<(String, String), Arriving>,
    _bridge: Option<Bridge>,
}

impl Global for Assistants {}

fn now() -> i64 {
    crate::git::worktrees_view::now()
}

/// Starts the assistants' service. A spike runs none unless it asks (`AKYBA_ASSISTANTS`).
pub fn start(cx: &mut App) {
    if crate::spike::is_automated() && std::env::var_os("AKYBA_ASSISTANTS").is_none() {
        return;
    }
    let Some(data_dir) = crate::settings::data_dir() else { return };
    let path_env = crate::editor::lsp::login_path();
    // In the temporary folder: a Unix socket's path is short, and a test's data folder may not be.
    let socket = std::env::temp_dir().join(format!(
        "{}-assistants-{}.sock",
        akyba_core::channel::Channel::current().slug(),
        std::process::id()
    ));
    let (bridge, calls) = match Bridge::start(&socket) {
        Ok((bridge, calls)) => (Some(bridge), Some(calls)),
        Err(error) => {
            eprintln!("Assistants: no socket for their tools: {error}");
            (None, None)
        }
    };
    let program = crate::machines::simulator::mcp_path();
    // Antigravity's one list has the released app's entry, which serves Akyba Test's runs too.
    let channel = akyba_core::channel::Channel::current();
    let installed = !channel.is_test()
        && program.as_ref().is_some_and(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"));
    let (connect_path, vault) = (path_env.clone(), Vault::of(&data_dir));
    let pool = Arc::new(Pool::new(Vec::new(), Box::new(move |server: &Server| connect(server, &connect_path, &vault))));
    let setup = Setup {
        root: akyba_core::assistants::home::root(&data_dir),
        accounts: data_dir.join("accounts"),
        path_env,
        gateway: program.filter(|_| bridge.is_some()).map(|program| (program, socket)),
        antigravity_entry: installed,
    };
    let service = Arc::new(Service::new(setup, pool.clone()));
    service.find_accounts(Box::new(|agent, chosen| {
        crate::agents::accounts::running_on(agent, chosen, &crate::settings::load())
    }));
    if let Some(calls) = calls {
        let serving = service.clone();
        let _ = std::thread::Builder::new().name("akyba-assistant-tools".into()).spawn(move || serve(&calls, &serving));
    }
    let (wake, woken) = async_channel::bounded(1);
    service.on_event(Box::new(move || {
        let _ = wake.try_send(());
    }));
    cx.set_global(Assistants {
        service: service.clone(),
        pool: pool.clone(),
        servers: Arc::default(),
        data_dir,
        leaving: HashMap::new(),
        arriving: HashMap::new(),
        _bridge: bridge,
    });
    let events = service.clone();
    cx.spawn(async move |cx| {
        while woken.recv().await.is_ok() {
            cx.update(|cx| tell(&events.take_events(), cx));
        }
    })
    .detach();
    refresh(cx);
    cx.spawn(async move |cx| {
        let mut read: Option<Instant> = None;
        loop {
            let any = {
                let service = service.clone();
                cx.background_spawn(async move { !service.list().is_empty() }).await
            };
            // Nothing is read or asked of the agents until there's an assistant to run.
            if any {
                if read.is_none_or(|at| at.elapsed() >= CATALOGUE_EVERY) {
                    cx.update(|cx| reload(cx)).await;
                    read = Some(Instant::now());
                }
                let (service, pool) = (service.clone(), pool.clone());
                cx.background_spawn(async move {
                    pool.close_idle(Instant::now());
                    service.tick_all(now());
                })
                .await;
            }
            // Moods move with the clock too: asleep after hours, awake in the morning.
            cx.update(refresh);
            cx.background_executor().timer(TICK_EVERY).await;
        }
    })
    .detach();
}

/// Reads the MCP servers again, for who shows or changes them, and for the runs.
pub fn reload(cx: &App) -> Task<Vec<Server>> {
    let Some(assistants) = cx.try_global::<Assistants>() else { return Task::ready(Vec::new()) };
    let (pool, servers, service) = (assistants.pool.clone(), assistants.servers.clone(), assistants.service.clone());
    let data_dir = assistants.data_dir.clone();
    let antigravity = crate::agents::agent_choice::ready(cx).contains(&Agent::Antigravity);
    cx.background_spawn(async move {
        service.set_me(&me());
        let found = catalogue::read(&places(data_dir, antigravity));
        pool.set_servers(found.clone());
        found.clone_into(&mut servers.lock().expect("the servers aren't poisoned"));
        found
    })
}

/// Answers the gateway's calls from assistants' runs, each on a thread of its own: a call can
/// wait on a server for minutes.
fn serve(calls: &async_channel::Receiver<HookCall>, service: &Arc<Service>) {
    while let Ok(call) = calls.recv_blocking() {
        let Some(assistant) = call.assistant.clone() else {
            // A hook a plugin sent here by mistake: nothing to say.
            call.done();
            continue;
        };
        let service = service.clone();
        let _ = std::thread::Builder::new().name("akyba-assistant-call".into()).spawn(move || {
            let method = call.input.get("method").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            let params = call.input.get("params").cloned().unwrap_or_default();
            let answer = service.tool_call(&assistant, &call.run, &method, &params, now());
            call.answer(&answer);
        });
    }
}

/// Opens a connection to a server: a program over stdio, or the network.
fn connect(server: &Server, path_env: &str, vault: &Vault) -> Result<Box<dyn Connection>, String> {
    match server.transport {
        Transport::Stdio { .. } => mcp::connect_stdio(server, path_env),
        Transport::Http { .. } => Ok(Box::new(http::HttpConnection::open(server, vault)?)),
    }
}

/// The person's address, as their git has it, for a source's `{me}`. Blocks.
fn me() -> String {
    let output = std::process::Command::new("git").args(["config", "--global", "user.email"]).output();
    output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).unwrap_or_default()
}

/// Where the agents keep their MCP servers, every account's included. Antigravity says its own only
/// through `agy mcp list`, asked when it's signed in (`antigravity`). Blocks.
fn places(data_dir: PathBuf, antigravity: bool) -> Places {
    let settings = crate::settings::load();
    let homes = |agent: Agent| -> Vec<PathBuf> {
        settings
            .accounts
            .iter()
            .filter(|account| account.agent == agent)
            .filter_map(|account| crate::agents::accounts::folder(agent, &account.id, &settings))
            .collect()
    };
    // Claude Code keeps its servers in .claude.json beside its folder, or in it when moved.
    let main = std::env::var_os("CLAUDE_CONFIG_DIR").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let claude = main.into_iter().chain(homes(Agent::Claude)).map(|home| home.join(".claude.json")).collect();
    let codex =
        Agent::Codex.home().into_iter().chain(homes(Agent::Codex)).map(|home| home.join("config.toml")).collect();
    let listing = antigravity.then(|| {
        std::process::Command::new(Agent::Antigravity.program())
            .args(["mcp", "list"])
            .env("PATH", crate::editor::lsp::login_path())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
    });
    Places { claude, codex, repositories: settings.recent_projects, antigravity: listing.flatten(), data_dir }
}

/// Tells the person what needs them: a Mac notification, and a push when they're away.
fn tell(events: &[Event], cx: &mut App) {
    let wanted = crate::settings::load().notify_needs_you;
    for event in events {
        let (title, body) = match event {
            Event::Urgent { name, title, body, .. } => (format!("{name}: {title}"), body),
            Event::Action { name, title, .. } => (name.clone(), title),
            _ => continue,
        };
        let assistant = event.assistant();
        if wanted {
            let opens = akyba_core::notification::Opens::Assistant(assistant.to_owned());
            let key = akyba_core::phone::push::assistant_key(assistant);
            crate::shell::notify::post_opening(&key, &title, body, true, Some(&opens));
        }
        crate::phone::push_assistant(&akyba_core::phone::push::assistant_alert(assistant, &title, body), cx);
    }
    if !events.is_empty() {
        crate::phone::assistants_changed(events, cx);
        refresh(cx);
    }
}

/// The assistants' service, once started.
pub fn service(cx: &App) -> Option<Arc<Service>> {
    cx.try_global::<Assistants>().map(|assistants| assistants.service.clone())
}

/// The assistants as the window and the corner show them, as last read.
#[derive(Default)]
pub struct Shown {
    pub rows: Vec<Row>,
    pub list: Vec<Assistant>,
}

impl Global for Shown {}

/// Reads the assistants again, off the main thread, for whoever shows them; windows are drawn again
/// once they're in.
pub fn refresh(cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let reading = cx.background_spawn(async move { (service.rows(now()), service.list()) });
    cx.spawn(async move |cx| {
        let (rows, list) = reading.await;
        cx.update(|cx| {
            cx.set_global(Shown { rows, list });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Opens Assistants on an assistant's conversation, for a click on a notification it posted: the
/// same place its corner's Open the conversation goes, where its news, digest or held reply waits.
pub fn open_clicked(id: &str, cx: &mut App) {
    let known = cx.try_global::<Shown>().map(|shown| shown.list.iter().map(|assistant| assistant.id.as_str()));
    let picked = akyba_core::notification::assistant_to_open(id, known);
    let Some(front) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
    let _ = front.update(cx, |_, window, cx| window::open(picked, window, cx));
}

/// The assistants as last read: none until they have been.
pub fn shown(cx: &App) -> (&[Row], &[Assistant]) {
    cx.try_global::<Shown>().map_or((&[], &[]), |shown| (shown.rows.as_slice(), shown.list.as_slice()))
}

/// Saves an assistant, or makes it when it has no id yet, with its instructions when given; `done`
/// hears the assistant as saved, or why it couldn't be.
pub fn save(
    assistant: Assistant,
    instructions: Option<String>,
    done: impl FnOnce(Result<Assistant, String>, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(service) = service(cx) else { return done(Err("Assistants aren't running.".to_owned()), cx) };
    let saving = cx.background_spawn(async move { service.put(assistant, instructions.as_deref(), now()) });
    cx.spawn(async move |cx| {
        let saved = saving.await;
        cx.update(|cx| {
            refresh(cx);
            done(saved, cx);
        });
    })
    .detach();
}

/// Deletes an assistant, its thread, rules and memory with it.
pub fn delete(id: &str, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let id = id.to_owned();
    let deleting = cx.background_spawn(async move { service.delete(&id) });
    cx.spawn(async move |cx| {
        if let Err(error) = deleting.await {
            eprintln!("Assistants: couldn't delete one: {error}");
        }
        cx.update(refresh);
    })
    .detach();
}

/// An assistant's instructions, read off the main thread.
pub fn instructions(id: &str, cx: &App) -> Task<String> {
    let Some(service) = service(cx) else { return Task::ready(String::new()) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.instructions(&id) })
}

/// A server's tools, as it lists them; it's started or reached for it when it isn't yet.
pub fn tools(server: &str, cx: &App) -> Task<Result<Vec<Tool>, String>> {
    use akyba_core::assistants::mcp::Upstream as _;
    let Some(assistants) = cx.try_global::<Assistants>() else {
        return Task::ready(Err("Assistants aren't running.".to_owned()));
    };
    let (pool, server) = (assistants.pool.clone(), server.to_owned());
    cx.background_spawn(async move { pool.tools(&server) })
}

/// Which of `servers` that sign in with Akyba have a token, read off the main thread.
pub fn signed_in(servers: Vec<Server>, cx: &App) -> Task<Vec<String>> {
    let Some(assistants) = cx.try_global::<Assistants>() else { return Task::ready(Vec::new()) };
    let vault = Vault::of(&assistants.data_dir);
    cx.background_spawn(async move {
        servers
            .into_iter()
            .filter(|server| server.auth == catalogue::Auth::Oauth && vault.load(server).token.is_some())
            .map(|server| server.name)
            .collect()
    })
}

/// The MCP servers an assistant can be given, as last read.
pub fn servers(cx: &App) -> Vec<Server> {
    cx.try_global::<Assistants>()
        .map(|assistants| assistants.servers.lock().expect("the servers aren't poisoned").clone())
        .unwrap_or_default()
}

/// The person writes to an assistant: their message goes in its thread, and its answer follows,
/// off the main thread; `failed` hears why when it couldn't be written to.
pub fn say(id: &str, text: &str, reply_to: Option<u64>, failed: impl FnOnce(String, &mut App) + 'static, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    crate::phone::assistant_seen(id, cx);
    let (id, text) = (id.to_owned(), text.to_owned());
    let (tell, told) = async_channel::bounded(1);
    // A thread of its own: a turn takes minutes, and the background's threads are few.
    let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
        match service.say(&id, &text, reply_to, now()) {
            Ok(message) => {
                drop(tell);
                service.answer(&id, &message, now());
            }
            Err(error) => {
                let _ = tell.send_blocking(error.to_string());
            }
        }
    });
    cx.spawn(async move |cx| {
        if let Ok(why) = told.recv().await {
            cx.update(|cx| failed(why, cx));
        }
    })
    .detach();
}

/// The person has an assistant's thread in front of them: it's read, and may notify their phone
/// again.
pub fn read(id: &str, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    crate::phone::assistant_seen(id, cx);
    let id = id.to_owned();
    cx.background_spawn(async move {
        if let (Some(_), Some(newest)) = (service.get(&id), service.thread(&id, None, 1).0.last()) {
            let _ = service.mark_read(&id, newest.id);
        }
    })
    .detach();
}

/// The newest `most` messages of an assistant's thread, read off the main thread, and whether
/// there are older ones.
pub fn thread(id: &str, most: usize, cx: &App) -> Task<(Vec<Message>, bool)> {
    let Some(service) = service(cx) else { return Task::ready((Vec::new(), false)) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.thread(&id, None, most) })
}

/// The person presses a card's button (`text`: a draft's words as they edited them); `done` hears
/// how it went. A thread of its own: sending a reply waits on its server.
pub fn act(
    id: &str,
    card: u64,
    act: Act,
    text: Option<String>,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(service) = service(cx) else { return done(Err("Assistants aren't running.".to_owned()), cx) };
    let id = id.to_owned();
    let (tell, told) = async_channel::bounded(1);
    let _ = std::thread::Builder::new().name("akyba-assistant-act".into()).spawn(move || {
        let _ = tell.send_blocking(service.act(&id, card, act, text.as_deref(), now()));
    });
    cx.spawn(async move |cx| {
        let outcome = told.recv().await.unwrap_or_else(|_| Err("That didn't finish.".to_owned()));
        cx.update(|cx| {
            refresh(cx);
            done(outcome, cx);
        });
    })
    .detach();
}

/// What an assistant learned, its rules and what it remembers, read off the main thread.
pub fn learned(id: &str, cx: &App) -> Task<(Vec<Rule>, Vec<Fact>)> {
    let Some(service) = service(cx) else { return Task::ready((Vec::new(), Vec::new())) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.learned(&id) })
}

/// Changes a rule or a fact it learned, and answers what it learned after.
pub fn change_learned(id: &str, rule: &str, change: Change, cx: &App) -> Task<(Vec<Rule>, Vec<Fact>)> {
    let Some(service) = service(cx) else { return Task::ready((Vec::new(), Vec::new())) };
    let (id, rule) = (id.to_owned(), rule.to_owned());
    cx.background_spawn(async move {
        if let Err(error) = service.change_learned(&id, &rule, &change) {
            eprintln!("Assistants: couldn't change what one learned: {error}");
        }
        service.learned(&id)
    })
}

/// What an assistant's runs used since `since` (Unix seconds), by kind of run.
pub fn usage(id: &str, since: i64, cx: &App) -> Task<BTreeMap<String, Usage>> {
    let Some(service) = service(cx) else { return Task::ready(BTreeMap::new()) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.usage(&id, since) })
}

/// How long the other Mac has to say an assistant arrived.
const MOVE_TIME: Duration = Duration::from_mins(3);

/// Sends an assistant to another Mac in parts (`send`, which says whether a part went). It's paused
/// here meanwhile; [`move_ended`] hears how it went. `failed` hears why when it couldn't leave.
pub fn send_away(
    id: &str,
    send: impl Fn(Part, &mut App) -> bool + 'static,
    failed: impl FnOnce(String, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(service) = service(cx) else { return };
    let id = id.to_owned();
    let transfer = akyba_core::assistants::engine::new_session_id();
    let packing = cx.background_spawn({
        let (service, id, transfer) = (service.clone(), id.clone(), transfer.clone());
        async move { service.leave(&id)?.parts(&transfer).inspect_err(|_| service.stays(&id)) }
    });
    cx.spawn(async move |cx| {
        let parts = match packing.await {
            Ok(parts) => parts,
            Err(why) => return cx.update(|cx| failed(why, cx)),
        };
        cx.update(|cx| {
            cx.global_mut::<Assistants>().leaving.insert(transfer.clone(), id);
            let delivered = parts.into_iter().all(|part| send(part, cx));
            if !delivered {
                move_ended(&transfer, Err(String::new()), cx);
                failed("The link to the other Mac dropped.".to_owned(), cx);
            }
        });
        cx.background_executor().timer(MOVE_TIME).await;
        cx.update(|cx| {
            if let Some(id) = cx.global_mut::<Assistants>().leaving.remove(&transfer) {
                cx.background_spawn(async move { service.unsure_if_left(&id, now()) }).detach();
            }
        });
    })
    .detach();
}

/// The other Mac has an assistant this one sent, or says why it doesn't.
pub fn move_ended(transfer: &str, outcome: Result<(), String>, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let Some(id) = cx.global_mut::<Assistants>().leaving.remove(transfer) else { return };
    cx.background_spawn(async move {
        match outcome {
            Ok(()) => {
                let _ = service.left(&id);
            }
            Err(_) => service.stays(&id),
        }
    })
    .detach();
}

/// A part of an assistant came from `sender`; `done` hears how it went once it's the last, or when
/// it can't be taken.
pub fn part_came(sender: &str, part: &Part, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let Some(service) = service(cx) else { return done(Err("Assistants aren't running there.".to_owned()), cx) };
    let key = (sender.to_owned(), part.transfer.clone());
    let arriving = &mut cx.global_mut::<Assistants>().arriving;
    if part.part == 0 {
        // One at a time from each: a move that stopped half way isn't kept.
        arriving.retain(|(known, _), _| *known != key.0);
    }
    let taken = arriving.entry(key.clone()).or_default().take(part);
    if matches!(taken, Ok(None)) {
        return;
    }
    arriving.remove(&key);
    let landing = cx.background_spawn(async move { taken?.map_or(Ok(()), |bundle| service.arrive(&bundle).map(drop)) });
    cx.spawn(async move |cx| {
        let outcome = landing.await;
        cx.update(|cx| done(outcome, cx));
    })
    .detach();
}

/// Moves an assistant of this Mac's to a linked one, by its key.
pub fn move_to(id: &str, machine: u64, failed: impl FnOnce(String, &mut App) + 'static, cx: &mut App) {
    use akyba_core::phone::protocol::FromPhone;
    send_away(id, move |part, cx| crate::machines::say(machine, &FromPhone::AssistantPart(part), cx), failed, cx);
}

/// An assistant to give to someone else, as a file's text: see [`Service::export`].
pub fn export(id: &str, cx: &App) -> Task<Result<String, String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.export(&id) })
}

/// Makes an assistant of one someone gave: see [`Service::import`].
pub fn import(text: String, cx: &App) -> Task<Result<(), String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    cx.background_spawn(async move { service.import(&text, now()).map(drop) })
}

/// Signs in to a server that needs it, in the person's browser; `done` hears how it went.
pub fn sign_in(server: &str, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let Some(found) = servers(cx).into_iter().find(|known| known.name == server) else {
        return done(Err(format!("There's no server {server}.")), cx);
    };
    let Some(assistants) = cx.try_global::<Assistants>() else { return };
    let (pool, vault) = (assistants.pool.clone(), Vault::of(&assistants.data_dir));
    let signing = cx.background_spawn(async move {
        let outcome = http::sign_in(&found, &vault, http::open_in_browser);
        // Its next use opens a new session, with the token.
        pool.close(&found.name);
        outcome
    });
    cx.spawn(async move |cx| {
        let outcome = signing.await;
        cx.update(|cx| done(outcome, cx));
    })
    .detach();
}

/// Signs out of a server: its token goes, and its connection with it.
pub fn sign_out(server: &str, cx: &App) {
    let Some(assistants) = cx.try_global::<Assistants>() else { return };
    let Some(found) = servers(cx).into_iter().find(|known| known.name == server) else { return };
    let _ = Vault::of(&assistants.data_dir).change(&found, |secrets| secrets.token = None);
    assistants.pool.close(server);
}

/// Connects a server in Akyba (a preset's, or one by its address or command), with the client made
/// for it by hand when it needs one. Answers the name it goes by.
///
/// # Errors
/// Why it can't be, in words for the person.
pub fn add_connection(server: &Server, client: Option<Client>, cx: &App) -> Result<String, String> {
    let assistants = cx.try_global::<Assistants>().ok_or("Assistants aren't running.")?;
    let name = connections::add(&assistants.data_dir, server.clone())?;
    if client.is_some() {
        Vault::of(&assistants.data_dir)
            .change(server, |secrets| secrets.client = client)
            .map_err(|error| error.to_string())?;
    }
    reload(cx).detach();
    Ok(name)
}

/// Removes a server connected in Akyba, and what it signed in with.
pub fn remove_connection(name: &str, cx: &App) {
    let Some(assistants) = cx.try_global::<Assistants>() else { return };
    assistants.pool.close(name);
    let _ = connections::remove(&assistants.data_dir, name);
    reload(cx).detach();
}
