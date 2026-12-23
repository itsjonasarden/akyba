//! Assistants in the app: the service starts with Akyba and runs in the background, with no
//! window of its own yet. Each minute every assistant's due work starts off the main thread (fetch,
//! triage, the digest, the status, tasks); its runs' tool calls come back on a socket of their own;
//! what needs the person becomes a Mac notification, and a push to their phone when they're away.
//! The rest of the app reaches it through the functions here, as phones and linked Macs do
//! (`phone/assistants.rs`). Its window is [`window`], and those you want on screen ([`on_screen`]) stand
//! in the main window from its corner ([`corner`]), each with a small chat of its own ([`chat`]).

pub mod chat;
pub mod connections;
pub mod conversation;
pub mod corner;
pub mod drag_debug;
pub mod floating;
pub mod http;
pub mod jobs;
pub mod learned;
pub mod on_screen;
pub mod pictures;
pub mod sounds;
pub mod sprites;
pub mod versions;
pub mod window;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::shell::notify::Chime;
use akyba_bridge::{Bridge, HookCall};
use akyba_core::assistants::bundle::{Arriving, Part};
use akyba_core::assistants::catalogue::{Server, Transport};
use akyba_core::assistants::engine::Usage;
use akyba_core::assistants::job_runs::Ran;
use akyba_core::assistants::jobs::Job;
use akyba_core::assistants::learning::{Change, Fact, Rule};
use akyba_core::assistants::length::Length;
use akyba_core::assistants::mcp::{self, Connection, Pool};
use akyba_core::assistants::on_screen::{Said, quiet_now, said};
use akyba_core::assistants::personality::Personality;
use akyba_core::assistants::reach::{Look, Places, Reach};
use akyba_core::assistants::runner::{self, LoginPath};
use akyba_core::assistants::service::{Act, Connection as Connected, Event, Listed, Row, Service, Setup};
use akyba_core::assistants::thread::Message;
use akyba_core::assistants::{Assistant, Engine};
use gpui_kit::{App, AppContext as _, Global, Task};

/// How often each assistant's due work runs.
const TICK_EVERY: Duration = Duration::from_mins(1);

/// The running assistants.
pub struct Assistants {
    pub service: Arc<Service>,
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
    // Asked each time: Akyba opens before the login shell has answered, and an agent may be installed later.
    let path_env = LoginPath::asked(crate::awaited_login_path);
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
    let connect_path = path_env.clone();
    let pool = Arc::new(Pool::new(Vec::new(), Box::new(move |server: &Server| connect(server, &connect_path.now()))));
    let root = akyba_core::assistants::home::root(&data_dir);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let places = Places {
        root: root.clone(),
        path_env: path_env.clone(),
        // Claude Code keeps its servers in .claude.json beside its folder, or in it when moved.
        claude: std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| home.clone()),
        antigravity: home.map(|home| home.join(".gemini")),
    };
    let setup = Setup {
        root,
        accounts: data_dir.join("accounts"),
        path_env,
        gateway: program.filter(|_| bridge.is_some()).map(|program| (program, socket)),
        antigravity: places.antigravity.clone(),
    };
    let reach = Arc::new(Reach::new(places, pool));
    let service = Arc::new(Service::new(setup, reach.clone()));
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
        leaving: HashMap::new(),
        arriving: HashMap::new(),
        _bridge: bridge,
    });
    // Once their events are heard: one missed while Akyba was closed comes at once.
    service.keep_reminders();
    let events = service.clone();
    cx.spawn(async move |cx| {
        while woken.recv().await.is_ok() {
            cx.update(|cx| tell(&events.take_events(), cx));
        }
    })
    .detach();
    refresh(cx);
    cx.spawn(async move |cx| {
        let mut named = false;
        loop {
            let (service, reach) = (service.clone(), reach.clone());
            // Nothing is read or asked of the agents until there's an assistant to run.
            let any = cx.background_spawn(async move {
                reach.close_idle(Instant::now());
                let any = !service.list().is_empty();
                if any && !named {
                    service.set_me(&me());
                }
                service.tick_all(now());
                any
            });
            named |= any.await;
            // Moods move with the clock too: asleep after hours, awake in the morning.
            cx.update(refresh);
            cx.background_executor().timer(TICK_EVERY).await;
        }
    })
    .detach();
}

/// An assistant's Connections, as last read.
pub fn connections(id: &str, cx: &App) -> Task<Result<Vec<Connected>, String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.connections(&id, Look::Known) })
}

/// An assistant's Connections as its agent has them now, or as last read with why: seconds, off the
/// main thread.
pub fn connections_now(id: &str, cx: &App) -> Task<Result<Listed, String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    let id = id.to_owned();
    cx.background_spawn(async move {
        let agent = service.get(&id).map(|assistant| assistant.engine.agent);
        if agent.is_some_and(|agent| runner::find(agent.program(), &crate::awaited_login_path()).is_none()) {
            // Installed since, perhaps, in a folder the login shell didn't name before.
            crate::read_login_path();
        }
        service.connections_now(&id)
    })
}

/// Tries again whether assistants may run on this one's agent. A thread of its own: it takes some
/// seconds.
pub fn try_again(id: &str, cx: &App) -> Task<Result<(), String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    let id = id.to_owned();
    let (tell, told) = async_channel::bounded(1);
    let _ = std::thread::Builder::new().name("akyba-assistant-try".into()).spawn(move || {
        let _ = tell.send_blocking(service.try_again(&id));
    });
    cx.background_spawn(async move { told.recv().await.unwrap_or_else(|_| Err("That didn't finish.".to_owned())) })
}

/// Changes something in an assistant's Connections, off the main thread.
pub fn change_connections(
    change: impl FnOnce(&Service) -> Result<(), String> + Send + 'static,
    cx: &App,
) -> Task<Result<(), String>> {
    let Some(service) = service(cx) else { return Task::ready(Err("Assistants aren't running.".to_owned())) };
    cx.background_spawn(async move { change(&service) })
}

/// Finds out what a server's tools are for, where its agent doesn't say at once. The channel hears each
/// time more is known, and closes at the end. A thread of its own: it can take half a minute.
pub fn describe(id: &str, server: &str, cx: &App) -> async_channel::Receiver<()> {
    let (tell, told) = async_channel::unbounded();
    if let Some(service) = service(cx) {
        let (id, server) = (id.to_owned(), server.to_owned());
        let _ = std::thread::Builder::new().name("akyba-assistant-tools".into()).spawn(move || {
            service.describe(&id, &server, now(), &|| {
                let _ = tell.send_blocking(());
            });
        });
    }
    told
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
fn connect(server: &Server, path_env: &str) -> Result<Box<dyn Connection>, String> {
    match server.transport {
        Transport::Stdio { .. } => mcp::connect_stdio(server, path_env),
        Transport::Http { .. } => Ok(Box::new(http::HttpConnection::open(server)?)),
    }
}

/// The person's address, as their git has it, for a source's `{me}`. Blocks.
fn me() -> String {
    let output = std::process::Command::new("git").args(["config", "--global", "user.email"]).output();
    output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).unwrap_or_default()
}

/// Tells the person what needs them: a Mac notification, and a push when they're away.
fn tell(events: &[Event], cx: &mut App) {
    let settings = crate::settings::load();
    let wanted = settings.notify_needs_you;
    for event in events {
        let (title, body) = match event {
            Event::Urgent { name, title, body, .. } => (format!("{name}: {title}"), body),
            Event::Action { name, title, .. } => (name.clone(), title),
            _ => continue,
        };
        let assistant = event.assistant();
        let sound = cx.try_global::<Shown>().and_then(|shown| {
            let whose = shown.list.iter().find(|each| each.id == assistant)?;
            let quiet = quiet_now(&whose.notify);
            let sound = akyba_core::assistants::sounds::of_event(event)?;
            akyba_core::assistants::sounds::of_assistant(whose, settings.assistant_sounds, sound, quiet)
        });
        if wanted {
            let opens = akyba_core::notification::Opens::Assistant(assistant.to_owned());
            let key = akyba_core::phone::push::assistant_key(assistant);
            let named = sound.map(|(persona, sound)| sound.file(persona));
            crate::shell::notify::post_opening(&key, &title, body, Chime::from(named.as_deref()), Some(&opens));
        }
        let alert = akyba_core::phone::push::assistant_alert(assistant, &title, body, sound);
        crate::phone::push_assistant(&alert, cx);
    }
    if cx.active_window().is_some() {
        sounds::news(events, cx);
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
    /// What each has for you now, by its id.
    pub said: HashMap<String, Said>,
}

impl Global for Shown {}

/// Reads the assistants again, off the main thread, for whoever shows them; windows are drawn again
/// once they're in.
pub fn refresh(cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let reading = cx.background_spawn(async move {
        let (rows, list) = (service.rows(now()), service.list());
        let said = what_they_said(&service, &rows, &list);
        (Shown { rows, list, said }, service.next_nap())
    });
    cx.spawn(async move |cx| {
        let (shown, next_nap) = reading.await;
        cx.update(|cx| {
            let ids: Vec<String> = shown.list.iter().map(|assistant| assistant.id.clone()).collect();
            on_screen::settle(&ids, cx);
            cx.set_global(shown);
            cx.refresh_windows();
            if let Some(at) = next_nap {
                read_again_at(at, cx);
            }
        });
    })
    .detach();
}

/// When the assistants are next read for one falling asleep, once that's asked for.
#[derive(Default)]
struct NapRead(Option<i64>);

impl Global for NapRead {}

/// Reads the assistants again at `at`, when one caught up falls asleep: a nap is shorter than the
/// minute between ticks. One read is waited for at a time, the soonest.
fn read_again_at(at: i64, cx: &mut App) {
    let waiting = cx.default_global::<NapRead>();
    if waiting.0.is_some_and(|waits| waits <= at) {
        return;
    }
    waiting.0 = Some(at);
    let wait = Duration::from_secs(u64::try_from(at - now()).unwrap_or(0).max(1));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(|cx| {
            let waiting = cx.default_global::<NapRead>();
            if waiting.0 == Some(at) {
                waiting.0 = None;
                refresh(cx);
            }
        });
    })
    .detach();
}

/// What each assistant has for you: read from its thread where there's something unread, held or being
/// answered. Blocks.
fn what_they_said(service: &Service, rows: &[Row], list: &[Assistant]) -> HashMap<String, Said> {
    // Held calls expire within a day, so the newest few hundred messages hold them all.
    const NEWEST: usize = 500;
    rows.iter()
        .map(|row| {
            let quiet =
                |assistant: &Assistant| assistant.id == row.id && quiet_now(&service.in_force(assistant).notify);
            let quiet = list.iter().any(quiet);
            let messages = if row.unread > 0 || row.waiting > 0 || row.working {
                service.thread(&row.id, None, NEWEST.max(row.unread)).0
            } else {
                Vec::new()
            };
            (row.id.clone(), said(&messages, row.unread, row.on, quiet))
        })
        .collect()
}

/// What an assistant has for you, as last read.
pub fn has_said(id: &str, cx: &App) -> Said {
    cx.try_global::<Shown>().and_then(|shown| shown.said.get(id).cloned()).unwrap_or_default()
}

/// Opens an assistant's small chat for a click on a notification it posted, where its news, digest or
/// held reply waits; Assistants when the chat can't open.
pub fn open_clicked(id: &str, cx: &mut App) {
    let known = cx.try_global::<Shown>().map(|shown| shown.list.iter().map(|assistant| assistant.id.as_str()));
    let picked = akyba_core::notification::assistant_to_open(id, known);
    // One on the Mac opens its chat there, whether or not a window of Akyba's is open.
    if picked.as_ref().is_some_and(|id| floating::open_chat(id, cx)) {
        return;
    }
    let Some(front) = crate::workspace::front_window(cx) else { return };
    let _ = front.update(cx, |_, window, cx| open_chat_or_window(picked, window, cx));
}

fn open_chat_or_window(picked: Option<String>, window: &mut gpui_kit::Window, cx: &mut App) {
    if !picked.as_ref().is_some_and(|id| corner::open_clicked(id, window, cx)) {
        window::open(picked, window, cx);
    }
}

/// The assistants as last read: none until they have been.
pub fn shown(cx: &App) -> (&[Row], &[Assistant]) {
    cx.try_global::<Shown>().map_or((&[], &[]), |shown| (shown.rows.as_slice(), shown.list.as_slice()))
}

/// Runs `change` off the main thread, reads the assistants again, and has `done` hear how it went.
pub fn changing<T: Send + 'static>(
    change: impl FnOnce(&Service) -> Result<T, String> + Send + 'static,
    done: impl FnOnce(Result<T, String>, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(service) = service(cx) else { return done(Err("Assistants aren't running.".to_owned()), cx) };
    let changing = cx.background_spawn(async move { change(&service) });
    cx.spawn(async move |cx| {
        let outcome = changing.await;
        cx.update(|cx| {
            refresh(cx);
            done(outcome, cx);
        });
    })
    .detach();
}

/// Changes who an assistant is and what runs it; `done` hears why when it couldn't.
pub fn dress(
    id: &str,
    (name, persona): (String, String),
    engine: Engine,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    cx: &mut App,
) {
    let id = id.to_owned();
    changing(move |service| service.dress(&id, &name, &persona, &engine), done, cx);
}

/// Pauses an assistant, or has it go on.
pub fn pause(id: &str, on: bool, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let id = id.to_owned();
    changing(move |service| service.pause(&id, on), done, cx);
}

/// Makes a new assistant that does what `words` ask, and nothing else: it's there at once, and answers with
/// what it set up. `done` hears the assistant, or why it couldn't be made.
pub fn begin(
    assistant: Assistant,
    words: String,
    talks: Personality,
    done: impl FnOnce(Result<Assistant, String>, &mut App) + 'static,
    cx: &mut App,
) {
    changing(
        move |service| service.begin(assistant, &talks, now()),
        move |made, cx| {
            if let Ok(made) = &made {
                rewrite(&made.id, &words, |_, _| {}, cx);
            }
            done(made, cx);
        },
        cx,
    );
}

/// The person says anew what an assistant does: it's kept, and the assistant takes it in with one turn,
/// off the main thread. `kept` hears that it was kept, or why it couldn't be.
pub fn rewrite(id: &str, words: &str, kept: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    crate::phone::assistant_seen(id, cx);
    let (id, words) = (id.to_owned(), words.to_owned());
    let (tell, told) = async_channel::bounded(1);
    // A thread of its own, as an answer to a message has.
    let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
        let message = service.rewrite(&id, &words, now());
        let _ = tell.send_blocking(message.as_ref().map(|_| ()).map_err(Clone::clone));
        if let Ok(Some(message)) = message {
            service.take_in(&id, &message, now());
        }
    });
    cx.spawn(async move |cx| {
        let outcome = told.recv().await.unwrap_or_else(|_| Err("That didn't finish.".to_owned()));
        cx.update(|cx| {
            refresh(cx);
            kept(outcome, cx);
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

/// What an assistant was told it does, how it talks, how long it writes and whether it asks weekly what to
/// remember, read off the main thread.
pub fn told(id: &str, cx: &App) -> Task<(String, Personality, Length, bool)> {
    let Some(service) = service(cx) else { return Task::ready(<_>::default()) };
    let id = id.to_owned();
    cx.background_spawn(async move {
        (service.instructions(&id), service.personality(&id), service.length(&id), service.asks_weekly(&id))
    })
}

/// Chooses how long an assistant's messages are; `done` hears why when it couldn't be kept.
pub fn write_as(id: &str, chosen: Length, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let id = id.to_owned();
    changing(move |service| service.set_length(&id, &chosen, now()), done, cx);
}

/// Turns an assistant's sounds on or off, or has them follow Settings (`None`).
pub fn sound(id: &str, on: Option<bool>, cx: &mut App) {
    let id = id.to_owned();
    changing(move |service| service.set_sounds(&id, on), |_, _| {}, cx);
}

/// Has an assistant ask once a week what to remember, or not.
pub fn ask_weekly(id: &str, on: bool, cx: &mut App) {
    let id = id.to_owned();
    changing(move |service| service.set_asks_weekly(&id, on), |_, _| {}, cx);
}

/// Chooses how an assistant talks; `done` hears why when it couldn't be kept.
pub fn talk_as(id: &str, chosen: Personality, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let id = id.to_owned();
    changing(move |service| service.set_personality(&id, &chosen, now()), done, cx);
}

/// What could be asked of `assistant`, one not made yet too, read off the main thread.
pub fn examples(assistant: Assistant, cx: &App) -> Task<Vec<&'static str>> {
    let Some(service) = service(cx) else { return Task::ready(Vec::new()) };
    cx.background_spawn(async move { service.examples(&assistant) })
}

/// What's typed in an assistant's settings and not saved, by the assistant (a new one is "") and the box. It
/// outlives the window: closing it loses nothing.
#[derive(Default)]
pub struct Unsaved(pub HashMap<(String, Words), String>);

impl Global for Unsaved {}

/// A box of an assistant's settings that waits for Save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Words {
    Does,
    Talks,
    /// How long it writes, in the person's words.
    Length,
    /// The commands it may run without asking, a line each.
    Allowed,
    /// The commands it never runs, a line each.
    Never,
}

/// The person sets the commands an assistant may run, never runs, and where.
pub fn set_commands(
    id: &str,
    commands: akyba_core::assistants::commands::Commands,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    cx: &mut App,
) {
    let id = id.to_owned();
    changing(move |service| service.set_commands(&id, commands), done, cx);
}

/// The commands an assistant ran last, the newest first.
pub fn command_history(id: &str, cx: &App) -> Task<Vec<akyba_core::assistants::commands::Line>> {
    let Some(service) = service(cx) else { return Task::ready(Vec::new()) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.command_history(&id) })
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

/// The person looked at an assistant: pointed at it, or opened its chat or card, here or on the phone.
/// One that napped wakes at once, the phone's picture too; one awake counts again from now.
pub fn stir(id: &str, cx: &mut App) {
    if let Some(service) = service(cx) {
        service.stir(id, now());
    }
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

/// A job as Settings shows it.
#[derive(Clone)]
pub struct ShownJob {
    pub job: Job,
    /// What came of its last runs, the newest first.
    pub runs: Vec<Ran>,
    /// What it's called of the server it waits for, and its key.
    pub waits_for: Option<(String, String)>,
    pub can_try: bool,
    /// Since when, for one asked for in the conversation, in words.
    pub asked: Option<String>,
}

/// Everything an assistant does on its own, read off the main thread.
pub fn jobs(id: &str, cx: &App) -> Task<Vec<ShownJob>> {
    let Some(service) = service(cx) else { return Task::ready(Vec::new()) };
    let id = id.to_owned();
    cx.background_spawn(async move {
        let Some(assistant) = service.get(&id) else { return Vec::new() };
        let shown = service.jobs(&id).into_iter().map(|job| ShownJob {
            runs: service.job_runs(&id, &job.id),
            asked: service.asked_words(&id, &job),
            waits_for: job.waits_for(&assistant).map(|need| (need.name.clone(), need.key.clone())),
            can_try: job.can_be_tried(&assistant),
            job,
        });
        shown.collect()
    })
}

/// An assistant's versions and how it is now, read off the main thread.
pub fn versions(id: &str, cx: &App) -> Task<versions::Shown> {
    let Some(service) = service(cx) else { return Task::ready(versions::Shown::default()) };
    let id = id.to_owned();
    cx.background_spawn(async move {
        versions::Shown {
            versions: service.versions(&id),
            text: service.instructions(&id),
            personality: service.personality(&id),
            length: service.length(&id),
            jobs: service.jobs(&id),
        }
    })
}

/// Runs a job once, now; what comes of it is said in the conversation. `done` hears why when it couldn't run.
pub fn try_job(id: &str, job: &str, done: impl FnOnce(Result<(), String>, &mut App) + 'static, cx: &mut App) {
    let Some(service) = service(cx) else { return };
    let (id, job) = (id.to_owned(), job.to_owned());
    let (tell, told) = async_channel::bounded(1);
    // A thread of its own, as an answer to a message has.
    let _ = std::thread::Builder::new().name("akyba-assistant".into()).spawn(move || {
        let _ = tell.send_blocking(service.try_job(&id, &job, now()));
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

/// Stops what an assistant does now.
pub fn stop(id: &str, cx: &mut App) {
    if service(cx).is_some_and(|service| service.stop(id)) {
        refresh(cx);
    }
}

/// Changes a job by hand; the task ends once it's kept, with why when it couldn't be.
pub fn change_job(id: &str, job: Job, cx: &App) -> Task<Result<(), String>> {
    let Some(service) = service(cx) else { return Task::ready(Ok(())) };
    let id = id.to_owned();
    cx.background_spawn(async move { service.change_job(&id, &job, now()) })
}

/// Stops a job by hand.
pub fn stop_job(id: &str, job: &str, cx: &App) -> Task<Result<(), String>> {
    let Some(service) = service(cx) else { return Task::ready(Ok(())) };
    let (id, job) = (id.to_owned(), job.to_owned());
    cx.background_spawn(async move { service.stop_job(&id, &job, now()).map(drop) })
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
