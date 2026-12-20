//! Assistants in the app: the service starts with Akyba and runs in the background, with no
//! window of its own yet. Each minute every assistant's due work starts off the main thread (fetch,
//! triage, the digest, the status, tasks); its runs' tool calls come back on a socket of their own;
//! what needs the person becomes a Mac notification, and a push to their phone when they're away.
//! The rest of the app reaches it through [`service`], [`servers`], [`say`], [`act`] and
//! [`sign_in`]; the views come with the new design system.

pub mod http;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use akyba_bridge::{Bridge, HookCall};
use akyba_core::agents::Agent;
use akyba_core::assistants::catalogue::{self, Places, Server, Transport};
use akyba_core::assistants::connections::{self, Vault};
use akyba_core::assistants::mcp::{self, Connection, Pool};
use akyba_core::assistants::oauth::Client;
use akyba_core::assistants::service::{Act, Event, Service, Setup};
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
    let socket = std::env::temp_dir().join(format!("akyba-assistants-{}.sock", std::process::id()));
    let (bridge, calls) = match Bridge::start(&socket) {
        Ok((bridge, calls)) => (Some(bridge), Some(calls)),
        Err(error) => {
            eprintln!("Assistants: no socket for their tools: {error}");
            (None, None)
        }
    };
    let program = crate::machines::simulator::mcp_path();
    let installed = program.as_ref().is_some_and(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"));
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
        _bridge: bridge,
    });
    let events = service.clone();
    cx.spawn(async move |cx| {
        while woken.recv().await.is_ok() {
            cx.update(|cx| tell(&events.take_events(), cx));
        }
    })
    .detach();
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
            crate::shell::notify::post(&akyba_core::phone::push::assistant_key(assistant), &title, body, true);
        }
        crate::phone::push_assistant(&akyba_core::phone::push::assistant_alert(assistant, &title, body), cx);
    }
    if !events.is_empty() {
        cx.refresh_windows();
    }
}

/// The assistants' service, once started.
pub fn service(cx: &App) -> Option<Arc<Service>> {
    cx.try_global::<Assistants>().map(|assistants| assistants.service.clone())
}

/// The MCP servers an assistant can be given, as last read.
pub fn servers(cx: &App) -> Vec<Server> {
    cx.try_global::<Assistants>()
        .map(|assistants| assistants.servers.lock().expect("the servers aren't poisoned").clone())
        .unwrap_or_default()
}

/// The person writes to an assistant: their message goes in its thread, and its answer follows,
/// off the main thread.
#[expect(dead_code, reason = "the phone protocol asks for it next")]
pub fn say(id: &str, text: &str, reply_to: Option<u64>, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    crate::phone::assistant_seen(id, cx);
    let (id, text) = (id.to_owned(), text.to_owned());
    // A thread of its own: a turn takes minutes, and the background's threads are few.
    let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
        if let Ok(message) = service.say(&id, &text, reply_to, now()) {
            service.answer(&id, &message, now());
        }
    });
}

/// The person has read an assistant's thread up to `message`: it may notify their phone again.
#[expect(dead_code, reason = "the phone protocol asks for it next")]
pub fn read(id: &str, message: u64, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let owned = id.to_owned();
    cx.background_spawn(async move { drop(service.mark_read(&owned, message)) }).detach();
    crate::phone::assistant_seen(id, cx);
}

/// The person presses a card's button; `done` hears how it went.
#[expect(dead_code, reason = "the phone protocol asks for it next")]
pub fn act(
    id: &str,
    card: u64,
    act: Act,
    text: Option<String>,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(service) = service(cx) else { return };
    let id = id.to_owned();
    let acting = cx.background_spawn(async move { service.act(&id, card, act, text.as_deref(), now()) });
    cx.spawn(async move |cx| {
        let outcome = acting.await;
        cx.update(|cx| done(outcome, cx));
    })
    .detach();
}

/// Signs in to a server that needs it, in the person's browser; `done` hears how it went.
#[expect(dead_code, reason = "its button comes with the interface")]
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
#[expect(dead_code, reason = "its button comes with the interface")]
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
#[expect(dead_code, reason = "its button comes with the interface")]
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
#[expect(dead_code, reason = "its button comes with the interface")]
pub fn remove_connection(name: &str, cx: &App) {
    let Some(assistants) = cx.try_global::<Assistants>() else { return };
    assistants.pool.close(name);
    let _ = connections::remove(&assistants.data_dir, name);
    reload(cx).detach();
}
