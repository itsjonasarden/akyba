//! Which agents this Mac has (Claude Code, Codex: installed and logged in), found once as Akyba
//! starts, and which one a new pane starts: the one picked last, remembered in the settings. With
//! only one ready, there's nothing to pick.

use std::time::Duration;

use akyba_core::agents::{self, Agent, Found};
use akyba_core::channel::Channel;
use gpui_kit::{App, AppContext as _, Global};

use crate::settings;

/// What was found, once it has been.
#[derive(Default)]
pub struct Agents {
    pub found: Option<Vec<Found>>,
    /// Akyba's Codex profile is in place, so Codex sessions Akyba starts use it.
    pub codex_profile: bool,
    /// Looks are numbered from 1 as they start: the newest begun, and the one `found` is from.
    pub started: u64,
    pub answered: u64,
}

impl Global for Agents {}

/// Finds the agents, off the main thread, once the login shell's `PATH` is known. A spike names
/// them instead (`AKYBA_AGENTS=claude,codex`, or empty for none), without running anything.
pub fn start(cx: &mut App) {
    cx.set_global(Agents::default());
    if let Ok(names) = std::env::var("AKYBA_AGENTS") {
        let named: Vec<Agent> = names.split(',').filter_map(|name| Agent::of_program(name.trim())).collect();
        let found = Agent::ALL
            .into_iter()
            .map(|agent| Found { agent, installed: named.contains(&agent), logged_in: named.contains(&agent) })
            .collect();
        cx.global_mut::<Agents>().found = Some(found);
        // A spike's Codex home is its own (`CODEX_HOME`); the person's is never written by one.
        if std::env::var_os("CODEX_HOME").is_some() && named.contains(&Agent::Codex) {
            cx.global_mut::<Agents>().codex_profile = install_codex_profile();
        }
        return;
    }
    rescan(cx);
}

/// Finds them again, off the main thread: after an install or a login, or as setup waits for
/// one. A spike's named agents stay as named.
pub fn rescan(cx: &mut App) {
    look(false, cx);
}

/// Finds them again with the login shell's `PATH` as it is now: an installer may have added to it.
pub fn rescan_anew(cx: &mut App) {
    look(true, cx);
}

fn look(read_path: bool, cx: &mut App) {
    if std::env::var_os("AKYBA_AGENTS").is_some() {
        return;
    }
    let agents = cx.global_mut::<Agents>();
    agents.started += 1;
    let number = agents.started;
    cx.spawn(async move |cx| {
        if read_path {
            cx.background_spawn(async { crate::read_login_path() }).await;
        }
        // The login shell's PATH is read as Akyba starts; it can take a moment.
        for _ in 0..50 {
            if crate::known_login_path().is_some() {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(100)).await;
        }
        let path = crate::editor::lsp::login_path();
        let (found, codex_profile) = cx
            .background_spawn(async move {
                let found = agents::detect(&path);
                let codex = found.iter().any(|found| found.agent == Agent::Codex && found.installed);
                (found, codex && install_codex_profile())
            })
            .await;
        cx.update(|cx| {
            let agents = cx.global_mut::<Agents>();
            // One that took long says less than a later one that has answered.
            if number < agents.answered {
                return;
            }
            agents.answered = number;
            agents.found = Some(found);
            agents.codex_profile = codex_profile;
            cx.refresh_windows();
            if ready(cx).contains(&Agent::Antigravity) {
                set_antigravity_tools(settings::load().antigravity_simulator_tools, cx);
            }
        });
    })
    .detach();
}

/// The name Akyba's simulator tools go by in Antigravity's own MCP servers.
const ANTIGRAVITY_SERVER: &str = "akyba-simulator";

/// Puts Akyba's simulator tools in the person's own Antigravity setup, or takes them out, off the
/// main thread. Only an installed Akyba (Akyba.app) does: a build from source never writes its own
/// path into the person's setup. Nor does Akyba Test: Antigravity has one list, and the released
/// app's entry serves both, finding the pane it runs in by its environment. The first time it adds
/// them, it says so in the pane in front.
pub fn set_antigravity_tools(on: bool, cx: &mut App) {
    if Channel::current().is_test() {
        return;
    }
    let Some(mcp) =
        crate::machines::simulator::mcp_path().filter(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"))
    else {
        return;
    };
    let path = crate::editor::lsp::login_path();
    let synced = cx.background_spawn(async move { sync_antigravity_tools(on, &mcp, &path) });
    cx.spawn(async move |cx| {
        let Ok(true) = synced.await else { return };
        cx.update(|cx| {
            let mut saved = settings::load();
            if saved.antigravity_tools_told {
                return;
            }
            saved.antigravity_tools_told = true;
            settings::save(&saved);
            crate::workspace::in_any(cx, |workspace, _, cx| {
                workspace.note_in_front(
                    "Akyba added its simulator tools to Antigravity, so its agents can use the pane's simulator. Settings → Agents turns them off.",
                    cx,
                );
            });
        });
    })
    .detach();
}

/// Adds (`on`) or removes Akyba's server in Antigravity's own list, with `agy mcp`; whether it
/// added it just now. Adding again is harmless (agy adds or updates), but it's only done when the
/// list doesn't already name it as it should be. Blocks.
fn sync_antigravity_tools(on: bool, mcp: &std::path::Path, path: &str) -> Result<bool, String> {
    let agy = |args: &[&str]| {
        std::process::Command::new("agy")
            .args(args)
            .env("PATH", path)
            .output()
            .map_err(|error| error.to_string())
            .and_then(|output| {
                if output.status.success() {
                    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
                } else {
                    Err(String::from_utf8_lossy(&output.stderr).into_owned())
                }
            })
    };
    let listed = agy(&["mcp", "list"])?;
    let named = listed.lines().any(|line| line.split_whitespace().next() == Some(ANTIGRAVITY_SERVER));
    let program = mcp.to_string_lossy();
    if on && !(named && listed.contains(program.as_ref())) {
        agy(&["mcp", "add", ANTIGRAVITY_SERVER, program.as_ref()])?;
        return Ok(true);
    }
    if !on && named {
        agy(&["mcp", "remove", ANTIGRAVITY_SERVER])?;
    }
    Ok(false)
}

/// Writes Akyba's Codex profile (`$CODEX_HOME/akyba.config.toml`, Akyba Test's `akyba-test`) when it isn't as it should be:
/// Codex's notifications to the terminal, and Akyba's `codex-notify` as each turn ends, unless the
/// person runs a `notify` of their own, which stays theirs. Says whether the profile is there.
pub fn install_codex_profile() -> bool {
    let Some(home) = Agent::Codex.home().filter(|home| home.is_dir()) else { return false };
    let own_notify = std::fs::read_to_string(home.join("config.toml"))
        .is_ok_and(|config| config.lines().any(|line| line.trim_start().starts_with("notify")));
    let script = crate::workspace::plugin_dir().map(|dir| dir.join("bin/codex-notify"));
    let notify = script.filter(|_| !own_notify).map(|script| script.to_string_lossy().into_owned());
    let file = home.join(format!("{}.config.toml", agents::codex_profile_name(Channel::current())));
    let now = std::fs::read_to_string(&file).unwrap_or_default();
    let text = agents::codex_profile(&now, notify.as_deref(), settings::load().codex_status_line);
    let mcp = crate::machines::simulator::mcp_path().map(|path| path.to_string_lossy().into_owned());
    let text = agents::codex_with_simulator(&text, mcp.as_deref());
    now == text || std::fs::write(&file, text).is_ok()
}

/// A command as Akyba types it: Codex with Akyba's profile, once it's in place; Antigravity with
/// settings for that session, which tell Akyba what it does.
pub fn with_profile(command: &str, cx: &App) -> String {
    let ready = cx.try_global::<Agents>().is_some_and(|agents| agents.codex_profile);
    let command = if ready { agents::with_codex_profile(command) } else { command.to_owned() };
    let title = crate::workspace::plugin_dir().map(|dir| dir.join("bin/agy-title").to_string_lossy().into_owned());
    agents::with_antigravity_settings(&command, &agents::antigravity_settings(title.as_deref()))
}

/// What's typed to run `command`, written as Akyba writes agents' commands (`claude …`): the
/// agent it starts, after any setup that runs first (`setup && codex '…'`), with Akyba's Codex
/// profile and started with the person's own command for it (Settings → Agents).
pub fn as_typed(command: &str, cx: &App) -> String {
    let own = settings::load().agent_commands;
    let typed = |command: &str| {
        let command = with_profile(command, cx);
        match Agent::of_command(&command) {
            Some(agent) => agents::with_own_command(&command, own.get(agent)),
            None => command,
        }
    };
    match command.rsplit_once("&& ") {
        Some((setup, last)) => format!("{setup}&& {}", typed(last)),
        None => typed(command),
    }
}

/// The agents that can start: installed and logged in. Before they're found, Claude Code, as
/// Akyba has always started.
pub fn ready(cx: &App) -> Vec<Agent> {
    match cx.try_global::<Agents>().and_then(|agents| agents.found.as_ref()) {
        Some(found) => found.iter().filter(|found| found.ready()).map(|found| found.agent).collect(),
        None => vec![Agent::Claude],
    }
}

/// The agent a new pane starts: the one picked last when it's ready, else the first ready one.
pub fn current(cx: &App) -> Agent {
    let last = settings::load().agent;
    match cx.try_global::<Agents>().and_then(|agents| agents.found.as_ref()) {
        Some(found) => agents::pick(found, last),
        None => last.unwrap_or(Agent::Claude),
    }
}

/// Remembers `agent` as the one to start next time.
pub fn remember(agent: Agent) {
    let mut settings = settings::load();
    if settings.agent != Some(agent) {
        settings.agent = Some(agent);
        settings::save(&settings);
    }
}

/// The choice alone: a dropdown of the ready agents, each by its mark and name; picking one
/// remembers it. `None` with fewer than two agents ready.
pub fn switch(id: &'static str, cx: &App) -> Option<gpui_kit::AnyElement> {
    let ready = ready(cx);
    if ready.len() < 2 {
        return None;
    }
    let values: Vec<crate::chrome::Choice> = ready.iter().copied().map(crate::chrome::Choice::agent).collect();
    let chosen = ready.iter().position(|agent| *agent == current(cx)).unwrap_or(0);
    Some(crate::chrome::choice(id, &values, chosen, None, move |index, _, _| remember(ready[index])))
}
