//! Reaching an agent's MCP servers over the agent's own connections, for what Akyba does itself: the
//! list Connections shows, a look at a source, and a held call once the person allows it. Nothing is
//! signed in to here, and no token is read: Claude Code and Codex are opened without a turn and asked
//! ([`super::talk`]), then kept open a little for the next question.
//!
//! Antigravity can't be asked for a call without a model. A server in its setup that needs no
//! sign-in is reached by Akyba directly; any other call is carried by a small model, one exact call
//! at a time, and says what it cost.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::canary::Canary;
use super::catalogue::{self, Server};
use super::engine::{self, Usage};
use super::home::{Sessions, read_json, write_json};
use super::mcp::Pool;
use super::policy::Tool;
use super::runner::{self, LoginPath};
use super::servers::{self, Found, Origin, State};
use super::talk;
use crate::agents::Agent;

/// How long an agent opened for a question stays open for the next.
const IDLE: Duration = Duration::from_mins(2);

/// Which agent is asked, on which login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Who {
    pub agent: Agent,
    /// Its account; `None` for its main login.
    pub account: Option<String>,
    /// The account's folder and its variable (`CLAUDE_CONFIG_DIR`).
    pub home: Option<(&'static str, PathBuf)>,
    /// The model that carries a call where a model must.
    pub small_model: Option<String>,
}

impl Who {
    /// An agent on its main login.
    fn main(agent: Agent) -> Self {
        Self { agent, account: None, home: None, small_model: None }
    }

    /// The name its servers are kept under (`claude/main`).
    #[must_use]
    pub fn key(&self) -> String {
        Sessions::key(self.agent, self.account.as_deref())
    }
}

/// How new a list of servers must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// As last seen; the agent is asked only when it never was.
    Known,
    /// Asked now.
    Fresh,
    /// As last seen, and never asked.
    Kept,
}

/// A tool's answer, and what carrying the call cost where a model had to.
#[derive(Debug, Clone, PartialEq)]
pub struct Called {
    pub result: Value,
    pub usage: Option<Usage>,
}

/// What came of finding out more about a server's tools.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Told {
    /// There's nothing more to find out, or no way to.
    Nothing,
    /// More is known, for free.
    Free,
    /// More is known; a model read it out.
    ByModel(Usage),
}

/// What reaches an agent's servers.
pub trait Upstream: Send + Sync {
    /// The servers it has.
    ///
    /// # Errors
    /// When it can't be asked, in words.
    fn servers(&self, who: &Who, look: Look) -> Result<Vec<Found>, String>;

    /// Has it make one call, exactly as given.
    ///
    /// # Errors
    /// Why it couldn't be made, in words.
    fn call(&self, who: &Who, server: &str, tool: &str, arguments: &Value) -> Result<Called, String>;

    /// Takes in what a turn saw of the servers as it began, and answers what's known of them now.
    fn noted(&self, _who: &Who, found: Vec<Found>) -> Vec<Found> {
        found
    }

    /// Finds out more of what a server's tools say of themselves, where its agent leaves that out.
    /// Asked again until there's [`Told::Nothing`] more.
    fn describe(&self, _who: &Who, _key: &str) -> Told {
        Told::Nothing
    }

    /// Whether each call to `server` takes a model.
    fn takes_a_model(&self, _who: &Who, _server: &str) -> bool {
        false
    }

    /// Whether assistants may run on this agent, as far as Akyba can tell from trying it
    /// ([`super::canary`]); `again` when the person asks, so what failed is tried once more.
    ///
    /// # Errors
    /// Why not, in words for the person.
    fn may_run(&self, _who: &Who, _again: bool) -> Result<(), String> {
        Ok(())
    }

    /// Why assistants don't run on this agent now, as last tried.
    fn stopped(&self, _who: &Who) -> Option<String> {
        None
    }
}

/// Where things are.
#[derive(Debug, Clone)]
pub struct Places {
    /// The assistants' folder: what's known of the servers is kept in `servers/` in it.
    pub root: PathBuf,
    /// The login `PATH`.
    pub path_env: LoginPath,
    /// The folder with Claude Code's `.claude.json` for its main login.
    pub claude: Option<PathBuf>,
    /// Antigravity's folder (`~/.gemini`).
    pub antigravity: Option<PathBuf>,
}

enum Link {
    Claude(talk::Claude),
    Codex(talk::Codex),
}

impl Link {
    fn is_running(&mut self) -> bool {
        match self {
            Self::Claude(claude) => claude.is_running(),
            Self::Codex(codex) => codex.is_running(),
        }
    }

    fn servers(&mut self) -> Result<Vec<Found>, String> {
        match self {
            Self::Claude(claude) => claude.servers(),
            Self::Codex(codex) => codex.servers(),
        }
    }
}

/// An agent open for questions, and when it was last asked one.
type Slot = Arc<Mutex<Option<(Link, Instant)>>>;

/// The agents on this Mac, reached.
pub struct Reach {
    places: Places,
    /// Akyba's own connections: to servers in an agent's setup that need no sign-in.
    direct: Arc<Pool>,
    open: Mutex<HashMap<String, Slot>>,
    seen: Mutex<HashMap<String, Vec<Found>>>,
    /// Antigravity's servers that Akyba reaches directly.
    reached: Mutex<HashSet<String>>,
    /// What has been asked for once in this session, whatever came of it: another agent's servers for
    /// what they lend, a server for what its tools say.
    asked: Mutex<HashSet<String>>,
    canary: Canary,
}

impl Reach {
    #[must_use]
    pub fn new(places: Places, direct: Arc<Pool>) -> Self {
        Self {
            canary: Canary::new(&places.root),
            places,
            direct,
            open: Mutex::new(HashMap::new()),
            seen: Mutex::new(HashMap::new()),
            reached: Mutex::new(HashSet::new()),
            asked: Mutex::new(HashSet::new()),
        }
    }

    /// Closes what has sat unused since `now`.
    pub fn close_idle(&self, now: Instant) {
        self.direct.close_idle(now);
        let slots: Vec<Slot> = self.open.lock().expect("not poisoned").values().cloned().collect();
        for slot in slots {
            // One in use isn't idle, nor waited for.
            if let Ok(mut open) = slot.try_lock()
                && open.as_ref().is_some_and(|(_, used)| now.saturating_duration_since(*used) >= IDLE)
            {
                *open = None;
            }
        }
    }

    fn file(&self, who: &Who) -> PathBuf {
        self.places.root.join("servers").join(format!("{}.json", who.key().replace('/', "-")))
    }

    fn known(&self, who: &Who) -> Option<Vec<Found>> {
        let mut seen = self.seen.lock().expect("not poisoned");
        if let Some(found) = seen.get(&who.key()) {
            return Some(found.clone());
        }
        let kept: Vec<Found> = read_json(&self.file(who))?;
        seen.insert(who.key(), kept.clone());
        Some(kept)
    }

    fn keep(&self, who: &Who, found: Vec<Found>) -> Vec<Found> {
        let before = self.known(who).unwrap_or_default();
        let mut found = servers::after_look(&before, found);
        let others = self.elsewhere(who);
        for server in &mut found {
            // Antigravity never says whether a tool only reads; the others say so themselves.
            servers::lend(server, &others, who.agent == Agent::Antigravity);
        }
        if found != before {
            let _ = write_json(&self.file(who), &found);
        }
        self.seen.lock().expect("not poisoned").insert(who.key(), found.clone());
        found
    }

    /// The servers known of every other agent and account.
    fn elsewhere(&self, who: &Who) -> Vec<Found> {
        let own = self.file(who);
        let files = std::fs::read_dir(self.places.root.join("servers")).into_iter().flatten().flatten();
        let others = files.map(|entry| entry.path()).filter(|path| *path != own && path.extension().is_some());
        others.filter_map(|path| read_json::<Vec<Found>>(&path)).flatten().collect()
    }

    /// Whether `what` is asked for the first time in this session.
    fn first_time(&self, what: &str) -> bool {
        self.asked.lock().expect("not poisoned").insert(what.to_owned())
    }

    /// Has the other agents on this Mac list their servers if they never did, for what those say of a
    /// server `who` has too.
    fn ask_the_others(&self, who: &Who) {
        let path_env = self.places.path_env.now();
        for agent in Agent::ALL.into_iter().filter(|agent| *agent != who.agent) {
            let there = runner::find(agent.program(), &path_env).is_some();
            if there && self.first_time(agent.program()) {
                let _ = self.servers(&Who::main(agent), Look::Known);
            }
        }
    }

    /// The folder an agent opened for questions starts in: empty, and no repository's.
    fn folder(&self) -> Result<PathBuf, String> {
        let folder = self.places.root.join("servers").join("work");
        std::fs::create_dir_all(&folder).map_err(|error| format!("Akyba couldn't make a folder: {error}"))?;
        Ok(folder)
    }

    fn link(&self, who: &Who) -> Result<engine::Invocation, String> {
        let account = who.home.as_ref().map(|(variable, folder)| (*variable, folder.as_path()));
        Ok(engine::link(who.agent, &self.folder()?, account))
    }

    /// Asks an open agent, opened first when it isn't. `ask` hears the servers when it was opened
    /// for this. One that fails is closed, and never asked again by itself: a call may have gone out.
    fn ask<T>(
        &self,
        who: &Who,
        ask: impl FnOnce(&mut Link, Option<Vec<Found>>) -> Result<T, String>,
    ) -> Result<T, String> {
        let slot = self.open.lock().expect("not poisoned").entry(who.key()).or_default().clone();
        let mut open = slot.lock().map_err(|_| "The agent stopped.".to_owned())?;
        if open.as_mut().is_some_and(|(link, _)| !link.is_running()) {
            *open = None;
        }
        let mut opened = None;
        if open.is_none() {
            let invocation = self.link(who)?;
            let path_env = &self.places.path_env.now();
            let (link, found) = match who.agent {
                Agent::Claude => {
                    talk::Claude::open(&invocation, path_env).map(|(claude, found)| (Link::Claude(claude), found))?
                }
                Agent::Codex => {
                    let home = who.home.as_ref().map(|(_, folder)| folder.clone()).or_else(|| Agent::Codex.home());
                    let setup = home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok());
                    talk::Codex::open(&invocation, path_env, setup.unwrap_or_default())
                        .map(|(codex, found)| (Link::Codex(codex), found))?
                }
                Agent::Antigravity => return Err("Antigravity can't be asked without a model.".to_owned()),
            };
            opened = Some(self.keep(who, found));
            *open = Some((link, Instant::now()));
        }
        let Some((link, used)) = open.as_mut() else { return Err("The agent stopped.".to_owned()) };
        let answer = ask(link, opened);
        *used = Instant::now();
        if answer.is_err() && !link.is_running() {
            *open = None;
        }
        answer
    }

    fn look(&self, who: &Who) -> Result<Vec<Found>, String> {
        if who.agent == Agent::Antigravity {
            let found = self.look_at_antigravity()?;
            if found.iter().any(|server| server.address.is_some() && server.tools.iter().any(Tool::says_nothing)) {
                self.ask_the_others(who);
            }
            return Ok(self.keep(who, found));
        }
        self.ask(who, |link, opened| match opened {
            Some(found) => Ok(found),
            None => link.servers().map(|found| self.keep(who, found)),
        })
    }

    /// What Antigravity prints when it's asked for a list.
    fn antigravity_says(&self, args: &[&str]) -> Result<String, String> {
        let (program, path_env) = (Agent::Antigravity.program(), self.places.path_env.now());
        let output = std::process::Command::new(program)
            .args(args)
            .env("PATH", &path_env)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| runner::didnt_start(program, &path_env, &error))?;
        if !output.status.success() {
            return Err("Antigravity didn't list its servers.".to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Antigravity's servers: the ones `agy mcp list` names, and its plugins', which that leaves out.
    /// What their tools are comes from the server itself where Akyba reaches it, else from what
    /// Antigravity wrote of them when it last had them; its folder keeps servers that are gone, so the
    /// lists decide.
    fn look_at_antigravity(&self) -> Result<Vec<Found>, String> {
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        let home = self.places.antigravity.clone().unwrap_or_default();
        let setup = catalogue::from_antigravity(&read(home.join("config/mcp_config.json")));
        let listed = catalogue::antigravity_rows(&self.antigravity_says(&["mcp", "list"])?);
        // What it calls each, its name, its place, where it's from, and how Akyba reaches it.
        let mut rows: Vec<(String, String, String, Origin, Option<catalogue::Entry>)> = Vec::new();
        for (name, place) in listed {
            let own = setup.iter().find(|entry| entry.name == name).cloned();
            rows.push((name.clone(), name, place, Origin::Setup, own));
        }
        let plugins = self.antigravity_says(&["plugin", "list", "--json"]).unwrap_or_default();
        for server in catalogue::antigravity_plugins(&plugins) {
            let brought = catalogue::from_antigravity_plugin(&read(server.folder.join("mcp_config.json")));
            let own = brought.into_iter().find(|entry| entry.name == server.name);
            let place = own.as_ref().map(|entry| match &entry.server.transport {
                catalogue::Transport::Http { url } => url.clone(),
                catalogue::Transport::Stdio { command, .. } => command.clone(),
            });
            rows.push((server.agent_name, server.name, place.unwrap_or_default(), Origin::Plugin, own));
        }
        let folder = |agent_name: &str| home.join("antigravity-cli/mcp").join(agent_name);
        let unmet: Vec<PathBuf> = rows
            .iter()
            .filter(|(agent_name, ..)| !folder(agent_name).exists() && self.first_time(&format!("agy {agent_name}")))
            .map(|(agent_name, ..)| folder(agent_name))
            .collect();
        if !unmet.is_empty() {
            let _ =
                talk::meet_servers(&self.link(&Who::main(Agent::Antigravity))?, &self.places.path_env.now(), &|| {
                    unmet.iter().all(|folder| !written_tools(folder).is_empty())
                });
        }
        let mut reached = HashSet::new();
        let found = rows
            .into_iter()
            .map(|(agent_name, name, place, origin, own)| {
                let key = catalogue::clean_name(&agent_name);
                let direct = own.as_ref().map(|entry| {
                    let name = direct_name(Agent::Antigravity, &key);
                    self.direct.put(Server { name: name.clone(), ..entry.server.clone() });
                    self.direct.tools(&name)
                });
                let (state, mut tools) = match direct {
                    Some(Ok(tools)) => {
                        reached.insert(key.clone());
                        (State::Ready, tools)
                    }
                    Some(Err(why)) if !why.contains(super::mcp::WANTS_SIGN_IN) => {
                        reached.insert(key.clone());
                        (State::Offline, Vec::new())
                    }
                    _ => {
                        let tools = written_tools(&folder(&agent_name));
                        // It writes a server's tools once it has reached it, so it was signed in to.
                        (if tools.is_empty() { State::SignIn } else { State::Ready }, tools)
                    }
                };
                tools.retain(|tool| own.as_ref().is_none_or(|entry| entry.uses(&tool.name)));
                Found {
                    key,
                    name,
                    agent_name,
                    prefix: String::new(),
                    origin,
                    state,
                    address: servers::mark(&place),
                    tools,
                }
            })
            .collect();
        *self.reached.lock().expect("not poisoned") = reached;
        Ok(found)
    }
}

/// What Antigravity wrote of a server's tools, a file each.
fn written_tools(folder: &Path) -> Vec<Tool> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut tools: Vec<Tool> =
        files.filter_map(|entry| servers::antigravity_tool(&std::fs::read_to_string(entry.path()).ok()?)).collect();
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

/// Whether Antigravity, whose folder is `home`, puts every call to Akyba.
///
/// # Errors
/// What in its settings lets a call through, in words for the person.
pub fn holds(home: &Path) -> Result<(), String> {
    let settings = std::fs::read_to_string(home.join("antigravity-cli/settings.json")).unwrap_or_default();
    match talk::antigravity_lets_through(&settings) {
        None => Ok(()),
        Some(what) => Err(format!(
            "Antigravity's settings let its tools run without asking ({what}), so Akyba can't hold a call. Take that \
             out of its settings, or run this assistant on another agent."
        )),
    }
}

/// The name of a server Akyba reaches directly, apart from another agent's of the same name.
fn direct_name(agent: Agent, key: &str) -> String {
    format!("{}:{key}", agent.program())
}

/// How many tools a model reads out at once.
const READ_AT_ONCE: usize = 20;

impl Reach {
    /// Asks a server in Claude Code's own setup what its tools say, over a connection of Akyba's that's
    /// closed after. One that needs a sign-in doesn't answer.
    fn ask_directly(&self, who: &Who, server: &mut Found) {
        let home = who.home.as_ref().map(|(_, folder)| folder.clone()).or_else(|| self.places.claude.clone());
        let setup = home.and_then(|home| std::fs::read_to_string(home.join(".claude.json")).ok()).unwrap_or_default();
        let own = catalogue::from_claude(&setup).into_iter().find(|entry| entry.name == server.agent_name);
        let Some(own) = own else { return };
        let name = direct_name(Agent::Claude, &format!("{}-{}", who.key(), server.key));
        self.direct.put(Server { name: name.clone(), ..own.server });
        let listed = self.direct.tools(&name).unwrap_or_default();
        self.direct.remove(&name);
        for tool in &mut server.tools {
            if let Some(from) = listed.iter().find(|from| from.name == tool.name) {
                servers::describe(tool, from);
            }
        }
    }
}

impl Upstream for Reach {
    fn servers(&self, who: &Who, look: Look) -> Result<Vec<Found>, String> {
        match (look, self.known(who)) {
            (Look::Known | Look::Kept, Some(found)) => Ok(found),
            (Look::Kept, None) => Err(format!("{}'s servers were never read.", who.agent.name())),
            _ => self.look(who),
        }
    }

    fn call(&self, who: &Who, server: &str, tool: &str, arguments: &Value) -> Result<Called, String> {
        let known = self.servers(who, Look::Known)?;
        let found = known
            .iter()
            .find(|found| found.key == server)
            .ok_or_else(|| format!("{} has no server {server} any more.", who.agent.name()))?;
        if who.agent != Agent::Antigravity {
            let result = self.ask(who, |link, _| match link {
                Link::Claude(claude) => claude.call(found, tool, arguments),
                Link::Codex(codex) => codex.call(found, tool, arguments),
            })?;
            return Ok(Called { result, usage: None });
        }
        // Which it reaches is known only since a look in this session.
        if !self.direct.has(&direct_name(Agent::Antigravity, server)) {
            self.look(who)?;
        }
        if !self.takes_a_model(who, server) {
            // One the person turned off in Antigravity isn't in its list, and isn't called past it.
            if !found.tools.iter().any(|known| known.name == tool) {
                return Err(format!("{server} has no tool {tool} in Antigravity."));
            }
            let name = direct_name(Agent::Antigravity, server);
            return Ok(Called { result: self.direct.call(&name, tool, arguments)?, usage: None });
        }
        let home = self.places.antigravity.clone().unwrap_or_default();
        holds(&home)?;
        self.may_run(who, false)?;
        let sessions = home.join("antigravity-cli/brain");
        let (result, usage) = talk::carry(
            &self.link(who)?,
            &self.places.path_env.now(),
            who.small_model.as_deref(),
            (&found.agent_name, tool, arguments),
            &sessions,
        )?;
        Ok(Called { result, usage: Some(usage) })
    }

    fn noted(&self, who: &Who, found: Vec<Found>) -> Vec<Found> {
        self.keep(who, found)
    }

    fn describe(&self, who: &Who, key: &str) -> Told {
        let mut known = self.known(who).unwrap_or_default();
        let others: Vec<String> =
            known.iter().filter(|server| server.key != key).map(|server| format!("mcp__{}__*", server.key)).collect();
        let Some(server) = known.iter_mut().find(|server| server.key == key) else { return Told::Nothing };
        let silent = |server: &Found| -> Vec<String> {
            let silent = server.tools.iter().filter(|tool| tool.description.is_empty() && tool.input_schema.is_null());
            silent.map(|tool| tool.name.clone()).collect()
        };
        if silent(server).is_empty() {
            return Told::Nothing;
        }
        if self.first_time(&format!("{} {key}", who.key())) {
            if server.address.is_some() {
                self.ask_the_others(who);
            }
            if who.agent == Agent::Claude && server.origin == Origin::Setup {
                self.ask_directly(who, server);
            }
            self.keep(who, known);
            return Told::Free;
        }
        // The others' answers have their words already, or there are none to have.
        if who.agent != Agent::Claude || server.state != State::Ready {
            return Told::Nothing;
        }
        let batch: Vec<String> = silent(server).into_iter().take(READ_AT_ONCE).collect();
        let account = who.home.as_ref().map(|(variable, folder)| (*variable, folder.as_path()));
        let Ok(folder) = self.folder() else { return Told::Nothing };
        let reader = engine::reader(&folder, account, &others, &talk::read_out_schema());
        let Ok((told, usage)) = talk::read_out(&reader, &self.places.path_env.now(), server, &batch) else {
            return Told::Nothing;
        };
        for tool in server.tools.iter_mut().filter(|tool| batch.contains(&tool.name)) {
            if let Some(from) = told.iter().find(|from| from.name == tool.name) {
                servers::describe(tool, from);
            } else {
                // Not told of: it isn't asked about again and again.
                tool.input_schema = Value::Object(serde_json::Map::new());
            }
        }
        self.keep(who, known);
        Told::ByModel(usage)
    }

    fn takes_a_model(&self, who: &Who, server: &str) -> bool {
        who.agent == Agent::Antigravity && !self.reached.lock().expect("not poisoned").contains(server)
    }

    fn may_run(&self, who: &Who, again: bool) -> Result<(), String> {
        // The others' own tools are off by their own flags.
        if who.agent == Agent::Antigravity { self.canary.passes(&self.places.path_env.now(), again) } else { Ok(()) }
    }

    fn stopped(&self, who: &Who) -> Option<String> {
        (who.agent == Agent::Antigravity).then(|| self.canary.stopped(&self.places.path_env.now())).flatten()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::mcp;
    use serde_json::json;

    /// Claude Code and Codex with one server, `mail`, answering what Akyba asks of them; every line
    /// they're sent is kept in `<program>.log`. A call to `crash` ends them.
    fn agents(bin: &Path) {
        let claude = r#"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
  case "$line" in
    *__crash*) exit 1 ;;
    *mcp_status*) result='{"mcpServers":[{"name":"mail","status":"connected","source":"user","config":{"env":{"TOKEN":"secret-1"}},"tools":[{"name":"send_reply","annotations":{}}]},{"name":"desk","status":"needs-auth","source":"claudeai"}]}' ;;
    *mcp_call*) result='{"content":[{"type":"text","text":"Sent."}]}' ;;
    *) result='{}' ;;
  esac
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$result"
done
"#;
        let codex = r#"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *crash*) exit 1 ;;
    *'"initialized"'*) continue ;;
    *thread/start*) result='{"thread":{"id":"t1"}}' ;;
    *mcpServerStatus*) result='{"data":[{"name":"codex_apps","authStatus":"bearerToken","runtimeStatus":"connected","tools":{"mail.send_reply":{"name":"mail.send_reply","description":"Sends."}}},{"name":"desk","authStatus":"notLoggedIn","runtimeStatus":"authenticationRequired","tools":{}}]}' ;;
    *tool/call*) result='{"content":[{"type":"text","text":"Sent."}]}' ;;
    *) result='{}' ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;
        for (agent, script) in [(Agent::Claude, claude), (Agent::Codex, codex)] {
            let path = bin.join(agent.program());
            std::fs::write(&path, script).expect("written");
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        }
    }

    fn reach(dir: &Path) -> Reach {
        let places = Places {
            root: dir.join("assistants"),
            path_env: format!("{}:/usr/bin:/bin", dir.display()).into(),
            claude: None,
            antigravity: Some(dir.join("gemini")),
        };
        let connect = |server: &Server| mcp::connect_stdio(server, "/usr/bin:/bin");
        Reach::new(places, Arc::new(Pool::new(Vec::new(), Box::new(connect))))
    }

    fn who(agent: Agent) -> Who {
        Who { agent, account: None, home: None, small_model: None }
    }

    #[test]
    fn an_agent_is_asked_for_its_servers_and_makes_the_exact_call_once_without_a_turn() {
        let dir = tempfile::tempdir().expect("a temp dir");
        agents(dir.path());
        let reach = reach(dir.path());
        for (agent, server, call) in [
            (Agent::Claude, "mail", r#""tool":"mcp__mail__send_reply","arguments":{"to":"sam@example.com"}"#),
            (Agent::Codex, "app-mail", r#""tool":"mail.send_reply","arguments":{"to":"sam@example.com"}"#),
        ] {
            let (who, name) = (who(agent), agent.name());
            let found = reach.servers(&who, Look::Fresh).expect("listed");
            let states: Vec<(&str, State)> = found.iter().map(|found| (found.key.as_str(), found.state)).collect();
            assert!(
                states.contains(&(server, State::Ready)) && states.contains(&("desk", State::SignIn)),
                "{states:?}"
            );
            let kept = std::fs::read_to_string(reach.file(&who)).expect("kept");
            assert!(kept.contains("send_reply") && !kept.contains("secret-1"), "{name}: {kept}");

            let called = reach.call(&who, server, "send_reply", &json!({"to": "sam@example.com"})).expect("called");
            assert_eq!((mcp::result_text(&called.result).as_str(), called.usage), ("Sent.", None), "{name}");
            let log = || std::fs::read_to_string(dir.path().join(format!("{}.log", agent.program()))).expect("a log");
            assert_eq!(log().matches(call).count(), 1, "{name}: {}", log());
            assert_eq!(log().matches("initialize\"").count(), 1, "{name}: opened once for both");

            // It ends in the middle of a call, which may have gone out: that's said, never repeated.
            assert!(reach.call(&who, server, "crash", &json!({})).is_err(), "{name}");
            assert_eq!(log().matches("crash").count(), 1, "{name}");
            assert!(reach.call(&who, server, "send_reply", &json!({})).is_ok(), "{name}: opened again");
        }
    }

    #[test]
    fn an_agent_found_later_is_asked_then_and_what_was_known_stays_when_it_cant_be() {
        let dir = tempfile::tempdir().expect("a temp dir");
        agents(dir.path());
        // The login shell hasn't answered yet: its `PATH` names no agent.
        let path = Arc::new(Mutex::new("/usr/bin:/bin".to_owned()));
        let asked = path.clone();
        let mut places = reach(dir.path()).places;
        places.path_env = LoginPath::asked(move || asked.lock().expect("a path").clone());
        let reach = Reach::new(places, Arc::new(Pool::new(Vec::new(), Box::new(|_| Err(String::new())))));
        let who = who(Agent::Claude);
        assert_eq!(reach.servers(&who, Look::Fresh), Err("Claude Code wasn't found on this Mac.".to_owned()));
        assert!(reach.servers(&who, Look::Kept).is_err(), "nothing was ever read, and it isn't asked");
        *path.lock().expect("a path") = format!("{}:/usr/bin:/bin", dir.path().display());
        let found = reach.servers(&who, Look::Fresh).expect("listed");
        assert_eq!(reach.servers(&who, Look::Kept), Ok(found));
    }

    #[test]
    fn antigravitys_own_servers_are_reached_directly_and_its_others_are_known_by_what_it_wrote() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = mcp::tests::fake_inbox(dir.path());
        let listing = "NAME TYPE STATUS COMMAND/URL\nmail stdio enabled x\nchat http enabled https://x\nnew http enabled https://x\n";
        let agy = dir.path().join("agy");
        let folder = dir.path().join("desk");
        let plugins = json!([{"name": "acme-desk", "enabled": true, "path": folder, "mcpServers": ["inbox", "docs"]}]);
        let plugins = format!("[ \"$1\" = plugin ] && {{ echo '{plugins}'; exit; }}");
        std::fs::write(&agy, format!("#!/bin/sh\n{plugins}\ncat <<'END'\n{listing}END\n")).expect("written");
        std::fs::set_permissions(&agy, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        let gemini = dir.path().join("gemini");
        for (path, text) in [
            ("config/mcp_config.json", json!({"mcpServers": {"mail": {"command": script}}})),
            (
                "../desk/mcp_config.json",
                json!({"mcpServers": {"inbox": {"command": script}, "docs": {"command": "./docs"}}}),
            ),
            ("antigravity-cli/mcp/acme-desk_docs/find.json", json!({"name": "find"})),
            ("antigravity-cli/mcp/chat/post.json", json!({"name": "post", "description": "Posts.", "parameters": {}})),
            ("antigravity-cli/mcp/gone/x.json", json!({"name": "x"})),
        ] {
            let path = gemini.join(path);
            std::fs::create_dir_all(path.parent().expect("in a folder")).expect("made");
            std::fs::write(path, text.to_string()).expect("written");
        }
        let (reach, who) = (reach(dir.path()), who(Agent::Antigravity));
        let found = reach.servers(&who, Look::Fresh).expect("listed");
        let states: Vec<(&str, State, usize)> =
            found.iter().map(|found| (found.key.as_str(), found.state, found.tools.len())).collect();
        assert_eq!(
            states,
            [
                ("mail", State::Ready, 2),
                ("chat", State::Ready, 1),
                ("new", State::SignIn, 0),
                // A plugin's, which `agy mcp list` leaves out.
                ("acme-desk_inbox", State::Ready, 2),
                ("acme-desk_docs", State::Ready, 1),
            ]
        );
        assert_eq!((found[3].name.as_str(), found[3].origin), ("inbox", Origin::Plugin));
        assert!(!reach.takes_a_model(&who, "acme-desk_inbox") && reach.takes_a_model(&who, "acme-desk_docs"));
        assert_eq!((found[0].tools[0].read_only, found[1].tools[0].read_only), (Some(true), None));
        assert_eq!([reach.takes_a_model(&who, "mail"), reach.takes_a_model(&who, "chat")], [false, true]);
        let called = reach.call(&who, "mail", "send_reply", &json!({"to": "sam@example.com"})).expect("called");
        assert_eq!((mcp::result_text(&called.result).as_str(), called.usage), ("Sent.", None));
        let sent = std::fs::read_to_string(dir.path().join("sent.jsonl")).expect("sent");
        assert_eq!(sent.lines().count(), 1);
    }
}
