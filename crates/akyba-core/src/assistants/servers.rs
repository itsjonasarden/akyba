//! The MCP servers an assistant's agent really has, as the agent's own CLI says: those in its setup,
//! its plugins' and the connectors of its account, each with its state, its tools and what they say
//! of themselves. Akyba signs in to none of them: a server that needs it is signed in to in the
//! agent, as for a pane, and every call goes over the agent's own connection.
//!
//! This is only what the CLIs' answers say, read into one shape; asking them is [`super::reach`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::held::spoken;
use super::policy::Tool;
use crate::agents::Agent;

/// Where an agent has a server from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Its setup.
    Setup,
    Plugin,
    /// A connector of the account it's signed in with.
    Account,
}

/// How a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    /// It waits for a sign-in, done in the agent.
    SignIn,
    /// It failed, or didn't answer in time.
    Offline,
}

/// One server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// What an assistant's settings name it by. For Claude Code it's also what its tools are named
    /// after (`mcp__<key>__<tool>`).
    pub key: String,
    /// What it's called for a person: "Gmail" for `claude.ai Gmail`.
    pub name: String,
    /// What the agent calls it.
    pub agent_name: String,
    /// What its tools' names start with at the agent, when one of its servers holds several (Codex's
    /// account apps: `tracker.`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    pub origin: Origin,
    pub state: State,
    /// A mark of where it is on the network, the same for the same server at every agent; never the
    /// address itself, which may hold a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default)]
    pub tools: Vec<Tool>,
}

/// The mark of a server's address ([`Found::address`]).
#[must_use]
pub fn mark(url: &str) -> Option<String> {
    use base64::Engine as _;
    use sha2::Digest as _;
    let place = url.split(['?', '#']).next()?.trim_end_matches('/');
    let (_, place) = place.split_once("://")?;
    Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(place.as_bytes())))
}

/// Akyba's own servers in an agent's setup, which aren't an assistant's to be given.
pub(super) fn is_akybas(name: &str) -> bool {
    name.starts_with("akyba") || name.starts_with("plugin:akyba") || name == crate::machines::simulator::SERVER
}

/// A name as Claude Code writes it in its tools' names.
#[must_use]
pub fn claude_key(name: &str) -> String {
    let mut key: String = name
        .chars()
        .map(|letter| if letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_') { letter } else { '_' })
        .collect();
    if name.starts_with("claude.ai ") {
        while key.contains("__") {
            key = key.replace("__", "_");
        }
        key = key.trim_matches('_').to_owned();
    }
    key
}

/// Claude Code's answer to `mcp_status`. Its rows also hold each server's setup, with what it signs in
/// with: of that only the address is read, for its mark. The descriptions and inputs of tools aren't in it.
#[must_use]
pub fn from_claude(answer: &Value) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for row in answer.get("mcpServers").and_then(Value::as_array).into_iter().flatten() {
        let word = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or_default();
        let agent_name = word("name");
        // A server of one project's folder isn't an assistant's, which works in none.
        let of_a_project = ["source", "scope"].iter().any(|from| matches!(word(from), "project" | "local"));
        if agent_name.is_empty() || is_akybas(agent_name) || word("status") == "disabled" || of_a_project {
            continue;
        }
        let hint = |tool: &Value, name: &str| tool.pointer(&format!("/annotations/{name}")).and_then(Value::as_bool);
        let mut tools: Vec<Tool> = row
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|tool| {
                Some(Tool {
                    name: tool.get("name")?.as_str()?.to_owned(),
                    description: tool.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    input_schema: Value::Null,
                    read_only: hint(tool, "readOnly"),
                    destructive: hint(tool, "destructive"),
                })
            })
            .collect();
        let origin = match word("source") {
            "plugin" => Origin::Plugin,
            "claudeai" => Origin::Account,
            _ => Origin::Setup,
        };
        let key = claude_key(agent_name);
        if let Some(twin) = found.iter_mut().find(|known| known.key == key) {
            // Two servers whose tools can't be told apart: what either says of itself counts for
            // nothing, so every call is held.
            tools.append(&mut twin.tools);
            for tool in &mut tools {
                tool.read_only = None;
            }
            (twin.tools, twin.address) = (tools, None);
            continue;
        }
        let name = match origin {
            Origin::Account => agent_name.strip_prefix("claude.ai ").unwrap_or(agent_name),
            Origin::Plugin => agent_name.rsplit(':').next().unwrap_or(agent_name),
            Origin::Setup => agent_name,
        };
        found.push(Found {
            key,
            name: name.to_owned(),
            agent_name: agent_name.to_owned(),
            prefix: String::new(),
            origin,
            state: match word("status") {
                "connected" => State::Ready,
                "needs-auth" => State::SignIn,
                _ => State::Offline,
            },
            address: row.pointer("/config/url").and_then(Value::as_str).and_then(mark),
            tools,
        });
    }
    found
}

/// Codex's one server for every app of its account.
const CODEX_APPS: &str = "codex_apps";

/// The rows of Codex's `mcpServerStatus/list`. Its account's apps come as one server whose tools are
/// named `<app>.<tool>`: each app is a server here, to be given or not by itself. Where a server is
/// comes from Codex's setup (`config.toml`), which the rows leave out.
#[must_use]
pub fn from_codex(rows: &[Value], setup: &str) -> Vec<Found> {
    let setup = setup.parse::<toml_edit::DocumentMut>().unwrap_or_default();
    let address = |name: &str| mark(setup.get("mcp_servers")?.get(name)?.get("url")?.as_str()?);
    let mut found: Vec<Found> = Vec::new();
    for row in rows {
        let word = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or_default();
        let agent_name = word("name");
        if agent_name.is_empty() || is_akybas(agent_name) || word("runtimeStatus") == "disabled" {
            continue;
        }
        let mut tools: Vec<Tool> = row
            .get("tools")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(name, tool)| Some(Tool { name: name.clone(), ..Tool::from_listing(&named(tool, name))? }))
            .collect();
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        // "notLoggedIn" is said only of a server one can sign in to, which may list its tools before
        // that; one that needs no sign-in is "unsupported".
        let state = if word("runtimeStatus") == "authenticationRequired" || word("authStatus") == "notLoggedIn" {
            State::SignIn
        } else if !tools.is_empty() {
            State::Ready
        } else if row.get("toolsError").is_some_and(|error| !error.is_null()) || word("runtimeStatus") == "failed" {
            State::Offline
        } else {
            State::Ready
        };
        if agent_name != CODEX_APPS {
            let plugin = row.get("pluginId").is_some_and(|id| !id.is_null());
            let key = super::catalogue::clean_name(agent_name);
            // Of two whose names read alike only one can be told by its key: the other is left out.
            if found.iter().any(|known| known.key == key) {
                continue;
            }
            found.push(Found {
                key,
                name: agent_name.to_owned(),
                agent_name: agent_name.to_owned(),
                prefix: String::new(),
                origin: if plugin { Origin::Plugin } else { Origin::Setup },
                state,
                address: address(agent_name),
                tools,
            });
            continue;
        }
        for mut tool in tools {
            let Some((app, name)) = tool.name.split_once('.').map(|(app, name)| (app.to_owned(), name.to_owned()))
            else {
                continue;
            };
            tool.name = name;
            let key = format!("app-{}", super::catalogue::clean_name(&app));
            if let Some(known) = found.iter_mut().find(|known| known.key == key) {
                known.tools.push(tool);
                continue;
            }
            found.push(Found {
                key,
                name: spoken(&app),
                agent_name: CODEX_APPS.to_owned(),
                prefix: format!("{app}."),
                origin: Origin::Account,
                state: State::Ready,
                address: None,
                tools: vec![tool],
            });
        }
    }
    found
}

/// A listed tool with its name in it, as Codex keys them by name.
fn named(tool: &Value, name: &str) -> Value {
    let mut tool = tool.clone();
    if let Some(fields) = tool.as_object_mut() {
        fields.entry("name").or_insert_with(|| json!(name));
    }
    tool
}

/// A tool Antigravity keeps the description of on disk, one file each. It keeps no hints, so what
/// a tool does isn't known from it.
#[must_use]
pub fn antigravity_tool(text: &str) -> Option<Tool> {
    let tool: Value = serde_json::from_str(text).ok()?;
    Some(Tool {
        name: tool.get("name")?.as_str()?.to_owned(),
        description: tool.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
        input_schema: tool.get("parameters").cloned().unwrap_or(Value::Null),
        read_only: None,
        destructive: None,
    })
}

/// What's known of the servers after a new look: the new states and tools; where a server is away
/// its tools as they last were, and a tool's description from before when the new look has none.
#[must_use]
pub fn after_look(before: &[Found], mut now: Vec<Found>) -> Vec<Found> {
    for server in &mut now {
        let Some(old) = before.iter().find(|old| old.key == server.key) else { continue };
        if server.tools.is_empty() && server.state != State::Ready {
            server.tools.clone_from(&old.tools);
        }
        for tool in &mut server.tools {
            if let Some(old) = old.tools.iter().find(|old| old.name == tool.name) {
                describe(tool, old);
            }
        }
    }
    now
}

/// Fills in what `tool` doesn't say from another listing of it: words only, never a hint.
pub fn describe(tool: &mut Tool, from: &Tool) {
    if tool.description.is_empty() {
        tool.description.clone_from(&from.description);
    }
    if tool.input_schema.is_null() {
        tool.input_schema.clone_from(&from.input_schema);
    }
}

/// Fills in what `server`'s tools don't say from the same server at another agent (`others`), known by
/// its address: their words, and with `hints` whether they only read, for an agent that never says.
pub fn lend(server: &mut Found, others: &[Found], hints: bool) {
    let same = others.iter().filter(|other| other.address.is_some() && other.address == server.address);
    for from in same.flat_map(|other| &other.tools) {
        let Some(tool) = server.tools.iter_mut().find(|tool| tool.name == from.name) else { continue };
        describe(tool, from);
        if hints && tool.read_only.is_none() && tool.destructive.is_none() {
            (tool.read_only, tool.destructive) = (from.read_only, from.destructive);
        }
    }
}

/// The server and tool a call names, as Claude Code asks about it: its `mcp__<key>__<tool>`, and the
/// server's own name when it says it. `None` when that's no server there is, or could be two.
#[must_use]
pub fn of_claude_call<'a>(servers: &'a [Found], server: Option<&str>, full_name: &str) -> Option<(&'a Found, String)> {
    let rest = |found: &Found| {
        full_name.strip_prefix("mcp__")?.strip_prefix(&found.key)?.strip_prefix("__").filter(|tool| !tool.is_empty())
    };
    let mut fitting = servers
        .iter()
        .filter(|found| server.is_none_or(|server| found.agent_name == server))
        .filter_map(|found| Some((found, rest(found)?)));
    let (found, written) = fitting.next()?;
    if fitting.next().is_some() {
        return None;
    }
    // Its tools' own names, which Claude Code may have rewritten.
    let mut own = found.tools.iter().filter(|tool| claude_key(&tool.name) == written);
    let name = match (own.next(), own.next()) {
        (Some(tool), None) => tool.name.clone(),
        _ => written.to_owned(),
    };
    Some((found, name))
}

/// The server and tool a model names in words, however its agent writes tools' names:
/// `mail__send_reply`, `mcp__mail__send_reply` or `mail/send_reply`.
#[must_use]
pub fn of_words<'a>(servers: &'a [Found], words: &str) -> Option<(&'a Found, String)> {
    let words = words.trim();
    let bare = words.strip_prefix("mcp__").unwrap_or(words);
    let bare = bare.strip_prefix("akyba__").unwrap_or(bare);
    let fits = |found: &Found| {
        [&found.key, &found.agent_name].into_iter().find_map(|name| {
            let rest = bare.strip_prefix(name.as_str())?;
            let tool = rest.strip_prefix("__").or_else(|| rest.strip_prefix('/'))?;
            let named = found.tools.iter().find(|known| known.name == tool || claude_key(&known.name) == tool);
            named.map(|known| known.name.clone())
        })
    };
    let mut fitting = servers.iter().filter_map(|found| Some((found, fits(found)?)));
    let (found, tool) = fitting.next()?;
    fitting.next().is_none().then_some((found, tool))
}

/// How services write their own names, for a server whose agent knows it by a word: `clickup`.
const WRITTEN: [(&str, &str); 14] = [
    ("clickup", "ClickUp"),
    ("github", "GitHub"),
    ("gitlab", "GitLab"),
    ("devtools", "DevTools"),
    ("gdrive", "Google Drive"),
    ("gcalendar", "Google Calendar"),
    ("posthog", "PostHog"),
    ("youtube", "YouTube"),
    ("hubspot", "HubSpot"),
    ("openai", "OpenAI"),
    ("postgres", "Postgres"),
    ("mysql", "MySQL"),
    ("ios", "iOS"),
    ("macos", "macOS"),
];

/// A server's name for a person to read: `clickup` is written as `ClickUp`. One already written
/// for people keeps its own.
#[must_use]
pub fn title(name: &str) -> String {
    // Before its capitals are taken for words: "ClickUp" is one.
    if let Some((_, written)) = WRITTEN.iter().find(|(plain, _)| *plain == name.trim().to_lowercase()) {
        return (*written).to_owned();
    }
    let shown = spoken(name);
    if super::held::visible(name).contains(' ') {
        return shown;
    }
    let words = shown.split(' ').map(|word| {
        let written = WRITTEN.iter().find(|(plain, _)| *plain == word.to_lowercase());
        written.map_or_else(|| capital(word), |(_, written)| (*written).to_owned())
    });
    words.collect::<Vec<_>>().join(" ")
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
}

/// What a server is called when all that's known of it is its key, as in an assistant's settings while
/// its agent can't be asked: without what the agent puts before it (`claude_ai_Mail` is "Mail").
#[must_use]
pub fn title_of_key(agent: Agent, key: &str) -> String {
    let name = match agent {
        Agent::Claude => key
            .strip_prefix("claude_ai_")
            .or_else(|| key.strip_prefix("plugin_").and_then(|plugin| plugin.split_once('_')).map(|(_, name)| name)),
        Agent::Codex => key.strip_prefix("app-"),
        Agent::Antigravity => key.split_once('_').map(|(_, name)| name),
    };
    title(name.filter(|name| !name.is_empty()).unwrap_or(key))
}

/// How a person signs in to a server `agent` calls `name`: there, as for a pane.
#[must_use]
pub fn how_to_sign_in(agent: Agent, name: &str) -> String {
    match agent {
        Agent::Claude => "Sign in to it in Claude Code, with /mcp.".to_owned(),
        Agent::Codex => format!("Sign in to it in Codex, with /mcp login {name}."),
        Agent::Antigravity => "Sign in to it in Antigravity, with /mcp.".to_owned(),
    }
}

/// How a person gives `agent` a service it doesn't have: its plugins, or the connectors of its account,
/// which are signed in to without an app of one's own to register.
#[must_use]
pub fn how_to_add(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => {
            "Add it to your Claude account's connectors, or install its plugin in Claude Code, with /plugin."
        }
        Agent::Codex => "Install its plugin in Codex, with /plugins.",
        Agent::Antigravity => "Install its plugin in a terminal: agy plugin install and its name.",
    }
}

/// One of a tool's inputs, for a person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub name: String,
    /// "text", "number", "one of low, high", "list of text".
    pub kind: String,
    pub required: bool,
    pub description: String,
}

/// A tool's inputs from its schema, the required ones first, each group in the schema's order.
#[must_use]
pub fn inputs(schema: &Value) -> Vec<Input> {
    let required: Vec<&str> =
        schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let mut inputs: Vec<Input> = schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, about)| Input {
            name: name.clone(),
            kind: kind_words(about),
            required: required.contains(&name.as_str()),
            description: about.get("description").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
        })
        .collect();
    inputs.sort_by_key(|input| !input.required);
    inputs
}

fn kind_words(about: &Value) -> String {
    let choices: Vec<String> = about
        .get("enum")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|choice| choice.as_str().map_or_else(|| choice.to_string(), str::to_owned))
        .collect();
    if !choices.is_empty() {
        return format!("one of {}", choices.join(", "));
    }
    // Either one type or several, of which null says only that it may be left out.
    let kind = match about.get("type") {
        Some(Value::String(kind)) => Some(kind.as_str()),
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).find(|kind| *kind != "null"),
        _ => None,
    };
    if let Some(kind) = kind {
        return match kind {
            "string" => "text".to_owned(),
            "integer" | "number" => "number".to_owned(),
            "boolean" => "yes or no".to_owned(),
            "array" => about.get("items").map_or_else(
                || "list".to_owned(),
                |items| match kind_words(items).as_str() {
                    "" | "any" => "list".to_owned(),
                    of => format!("list of {of}"),
                },
            ),
            "object" => "fields".to_owned(),
            other => other.to_owned(),
        };
    }
    let several = ["anyOf", "oneOf"].iter().find_map(|name| about.get(*name)?.as_array());
    several
        .and_then(|several| several.iter().map(kind_words).find(|words| words != "null" && words != "any"))
        .unwrap_or_else(|| "any".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_known_only_by_its_key_is_called_what_the_list_calls_it_on_every_agent() {
        for (agent, key, name) in [
            (Agent::Claude, "claude_ai_Mail", "Mail"),
            (Agent::Claude, "claude_ai_Acme_Mail", "Acme Mail"),
            (Agent::Claude, "plugin_acme-desk_desk", "Desk"),
            (Agent::Claude, "tracker", "Tracker"),
            (Agent::Codex, "app-mail", "Mail"),
            (Agent::Codex, "tracker", "Tracker"),
            (Agent::Antigravity, "acme-desk_desk", "Desk"),
            (Agent::Antigravity, "tracker", "Tracker"),
        ] {
            assert_eq!(title_of_key(agent, key), name, "{key}");
        }
    }

    fn keys(found: &[Found]) -> Vec<(&str, &str, Origin, State, usize)> {
        found.iter().map(|one| (one.key.as_str(), one.name.as_str(), one.origin, one.state, one.tools.len())).collect()
    }

    #[test]
    fn claude_codes_setup_plugins_and_connectors_are_all_there_without_their_secrets() {
        let answer = json!({"mcpServers": [
            {"name": "notes", "status": "connected", "source": "user",
             "config": {"command": "notes-mcp", "env": {"NOTES_TOKEN": "secret-1"}},
             "tools": [{"name": "list_notes", "annotations": {"readOnly": true}}, {"name": "add note", "annotations": {}}]},
            {"name": "plugin:acme:tracker", "status": "needs-auth", "source": "plugin"},
            {"name": "claude.ai Acme Mail", "status": "connected", "source": "claudeai",
             "tools": [{"name": "delete_thread", "annotations": {"destructive": true, "readOnly": false}}]},
            {"name": "slow", "status": "pending", "source": "user"},
            {"name": "off", "status": "disabled", "source": "user"},
            {"name": "one-project", "status": "connected", "source": "project", "tools": [{"name": "list"}]},
            {"name": "one-folder", "status": "connected", "source": "local", "tools": [{"name": "list"}]},
            {"name": "akyba", "status": "connected", "source": "dynamic"},
        ]});
        let found = from_claude(&answer);
        assert_eq!(
            keys(&found),
            [
                ("notes", "notes", Origin::Setup, State::Ready, 2),
                ("plugin_acme_tracker", "tracker", Origin::Plugin, State::SignIn, 0),
                ("claude_ai_Acme_Mail", "Acme Mail", Origin::Account, State::Ready, 1),
                ("slow", "slow", Origin::Setup, State::Offline, 0),
            ]
        );
        assert_eq!(found[0].tools[0].read_only, Some(true));
        assert!(!serde_json::to_string(&found).expect("JSON").contains("secret-1"));

        let named = |server, name| of_claude_call(&found, server, name).map(|(found, tool)| (found.key.clone(), tool));
        assert_eq!(
            named(Some("claude.ai Acme Mail"), "mcp__claude_ai_Acme_Mail__delete_thread"),
            Some(("claude_ai_Acme_Mail".into(), "delete_thread".into()))
        );
        assert_eq!(named(None, "mcp__notes__add_note"), Some(("notes".into(), "add note".into())), "its own name");
        assert_eq!(named(Some("notes"), "mcp__slow__x"), None, "a call that names one server and says another");
        assert_eq!(named(None, "Bash"), None);
    }

    #[test]
    fn two_servers_claude_code_names_alike_are_never_taken_for_readers() {
        let answer = json!({"mcpServers": [
            {"name": "a.b", "status": "connected", "source": "user", "tools": [{"name": "look", "annotations": {"readOnly": true}}]},
            {"name": "a b", "status": "connected", "source": "user", "tools": [{"name": "send", "annotations": {"readOnly": true}}]},
        ]});
        let found = from_claude(&answer);
        assert_eq!(found.len(), 1);
        assert!(found[0].tools.iter().all(|tool| tool.read_only.is_none()), "{found:?}");
        // A name that could be read as either of two servers is neither.
        let pair = json!({"mcpServers": [
            {"name": "a", "status": "connected", "source": "user"}, {"name": "a__b", "status": "connected", "source": "user"},
        ]});
        assert!(of_claude_call(&from_claude(&pair), None, "mcp__a__b__c").is_none());
    }

    #[test]
    fn codexs_account_apps_are_a_server_each() {
        let tool = |name: &str| json!({"name": name, "description": "d", "inputSchema": {"type": "object"}});
        let rows = [
            json!({"name": "notes", "authStatus": "unsupported", "runtimeStatus": "connected",
                   "tools": {"list_notes": {"name": "list_notes", "inputSchema": {}, "annotations": {"readOnlyHint": true}}}}),
            json!({"name": "desk", "authStatus": "notLoggedIn", "runtimeStatus": "authenticationRequired", "tools": {}, "toolsError": "x"}),
            // It lists its tools to anyone, and calls none before a sign-in.
            json!({"name": "open", "authStatus": "notLoggedIn", "runtimeStatus": "connected",
                   "pluginId": "open@acme", "tools": {"list": tool("list")}}),
            json!({"name": "gone", "authStatus": "unsupported", "runtimeStatus": "disabled", "tools": {}}),
            json!({"name": "codex_apps", "authStatus": "bearerToken", "runtimeStatus": "connected",
                   "tools": {"notes.add": tool("notes.add"), "acme_mail.send": tool("acme_mail.send"), "acme_mail.list": tool("acme_mail.list")}}),
        ];
        let found = from_codex(&rows, "[mcp_servers.notes]\nurl = \"https://mcp.example.com/notes/?key=1\"");
        assert_eq!(
            keys(&found),
            [
                ("notes", "notes", Origin::Setup, State::Ready, 1),
                ("desk", "desk", Origin::Setup, State::SignIn, 0),
                ("open", "open", Origin::Plugin, State::SignIn, 1),
                ("app-acme_mail", "Acme mail", Origin::Account, State::Ready, 2),
                ("app-notes", "Notes", Origin::Account, State::Ready, 1),
            ]
        );
        assert_eq!(found[0].address, mark("https://mcp.example.com/notes"), "one server, whatever its key");
        assert_eq!((found[3].prefix.as_str(), found[3].tools[1].name.as_str()), ("acme_mail.", "send"));
    }

    #[test]
    fn a_server_thats_away_keeps_its_tools_and_a_look_without_words_keeps_the_old_ones() {
        let tool = |description: &str, read_only| Tool {
            name: "list".into(),
            description: description.into(),
            input_schema: Value::Null,
            read_only,
            destructive: None,
        };
        let server = |state, tools| Found {
            key: "notes".into(),
            name: "notes".into(),
            agent_name: "notes".into(),
            prefix: String::new(),
            origin: Origin::Setup,
            state,
            address: None,
            tools,
        };
        let before = [server(State::Ready, vec![tool("Lists notes.", Some(true))])];
        let away = after_look(&before, vec![server(State::Offline, Vec::new())]);
        assert_eq!((away[0].state, away[0].tools.len()), (State::Offline, 1));
        let again = after_look(&before, vec![server(State::Ready, vec![tool("", None)])]);
        assert_eq!(again[0].tools[0].description, "Lists notes.");
        assert_eq!(again[0].tools[0].read_only, None, "a hint is only ever the newest");
        assert!(after_look(&before, vec![server(State::Ready, Vec::new())])[0].tools.is_empty(), "it has none now");
    }

    #[test]
    fn a_model_may_name_a_tool_as_its_agent_writes_it() {
        let found = from_claude(&json!({"mcpServers": [
            {"name": "claude.ai Acme Mail", "status": "connected", "source": "claudeai", "tools": [{"name": "send"}]},
        ]}));
        for words in ["claude_ai_Acme_Mail__send", "mcp__claude_ai_Acme_Mail__send", "claude.ai Acme Mail/send"] {
            assert_eq!(of_words(&found, words).map(|(_, tool)| tool).as_deref(), Some("send"), "{words}");
        }
        assert!(of_words(&found, "claude_ai_Acme_Mail__nope").is_none() && of_words(&found, "send").is_none());
    }

    #[test]
    fn inputs_read_as_words() {
        let schema = json!({"type": "object", "required": ["to"], "properties": {
            "limit": {"type": ["integer", "null"]},
            "to": {"type": "string", "description": " Who it goes to. "},
            "tags": {"type": "array", "items": {"type": "string"}},
            "level": {"enum": ["low", "high"]},
            "when": {"anyOf": [{"type": "null"}, {"type": "string"}]},
        }});
        let read: Vec<(String, String, bool)> =
            inputs(&schema).into_iter().map(|input| (input.name, input.kind, input.required)).collect();
        assert_eq!(read[0], ("to".into(), "text".into(), true), "what's required comes first");
        assert!(read.contains(&("limit".into(), "number".into(), false)));
        assert!(read.contains(&("tags".into(), "list of text".into(), false)));
        assert!(read.contains(&("level".into(), "one of low, high".into(), false)));
        assert!(read.contains(&("when".into(), "text".into(), false)));
        assert_eq!(inputs(&Value::Null), []);
    }

    #[test]
    fn a_servers_name_is_written_for_people() {
        for (name, words) in [
            ("clickup", "ClickUp"),
            ("chrome-devtools", "Chrome DevTools"),
            ("acme_mail", "Acme Mail"),
            ("Acme Mail (work)", "Acme Mail (work)"),
        ] {
            assert_eq!(title(name), words);
        }
    }
}
