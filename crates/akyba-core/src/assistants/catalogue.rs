//! The MCP servers an agent has in its setup files, for those Akyba may reach itself: to read what
//! Claude Code doesn't say of a tool, and to call an Antigravity server without a model
//! ([`super::reach`]). Read, never written. What an agent really has, its connectors and plugins
//! included, comes from its CLI ([`super::servers`]).
//!
//! Secrets stay where they are: a server's environment and headers are read from its own setup, held
//! in memory, and only their names are ever written.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a server is reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Transport {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Http {
        url: String,
    },
}

/// How a server signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    #[default]
    None,
    /// A header from its config (a token).
    Header,
    /// A sign-in the agent holds; Akyba has none of it.
    Oauth,
}

/// One server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// Its name, without the gateway's separator.
    pub name: String,
    pub transport: Transport,
    /// Which agent has it: "Claude Code", "Codex", "Antigravity".
    #[serde(default)]
    pub from: Vec<String>,
    #[serde(default)]
    pub auth: Auth,
    /// The names of its environment variables; their values are never kept.
    #[serde(default)]
    pub env_keys: Vec<String>,
    /// Its environment, read from its config for this session only.
    #[serde(skip)]
    pub env: Vec<(String, String)>,
    /// Its HTTP headers, read from its config for this session only.
    #[serde(skip)]
    pub headers: Vec<(String, String)>,
}

impl Server {
    #[must_use]
    pub fn new(name: &str, transport: Transport, from: &str) -> Self {
        Self {
            name: clean_name(name),
            transport,
            from: vec![from.to_owned()],
            auth: Auth::None,
            env_keys: Vec::new(),
            env: Vec::new(),
            headers: Vec::new(),
        }
    }

    fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env_keys = env.iter().map(|(name, _)| name.clone()).collect();
        self.env = env;
        self
    }

    fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        if headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("authorization")) {
            self.auth = Auth::Header;
        }
        self.headers = headers;
        self
    }
}

/// A server in an agent's setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What its agent calls it.
    pub name: String,
    pub server: Server,
    /// The only tools its agent uses, when it says so.
    enabled: Option<Vec<String>>,
    /// Those its agent doesn't.
    disabled: Vec<String>,
}

impl Entry {
    /// Whether its agent uses `tool`: one the person turned off there stays off here.
    #[must_use]
    pub fn uses(&self, tool: &str) -> bool {
        let named = |tools: &[String]| tools.iter().any(|known| known == tool);
        self.enabled.as_deref().is_none_or(named) && !named(&self.disabled)
    }
}

/// A server's name as tools are named after it: letters, digits, `-` and `_`, never two `_`
/// together (the gateway's separator).
#[must_use]
pub fn clean_name(name: &str) -> String {
    let mut clean: String =
        name.chars().map(|letter| if letter.is_ascii_alphanumeric() || letter == '-' { letter } else { '_' }).collect();
    while clean.contains("__") {
        clean = clean.replace("__", "_");
    }
    let clean = clean.trim_matches('_').to_owned();
    if clean.is_empty() { "server".to_owned() } else { clean }
}

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    let fields = value.and_then(Value::as_object).into_iter().flatten();
    fields.filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned()))).collect()
}

fn words(value: Option<&Value>) -> Option<Vec<String>> {
    let words = value?.as_array()?;
    Some(words.iter().filter_map(|word| word.as_str().map(str::to_owned)).collect())
}

/// The servers under `mcpServers` in a setup file. One Akyba can't reach as written (its values are
/// filled in by the agent, or it's of a kind Akyba doesn't speak) is left out.
fn entries(text: &str, from: &str) -> Vec<Entry> {
    let Ok(config) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let servers = config.get("mcpServers").and_then(Value::as_object).into_iter().flatten();
    servers
        .filter(|(_, entry)| !entry.to_string().contains("${"))
        .filter_map(|(name, entry)| {
            let word = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
            let server = if let Some(command) = word("command") {
                let args = words(entry.get("args")).unwrap_or_default();
                Server::new(name, Transport::Stdio { command, args }, from).with_env(pairs(entry.get("env")))
            } else if word("type").as_deref() == Some("sse") {
                return None;
            } else {
                let url = ["serverUrl", "httpUrl", "url"].into_iter().find_map(word)?;
                Server::new(name, Transport::Http { url }, from).with_headers(pairs(entry.get("headers")))
            };
            Some(Entry {
                name: name.clone(),
                server,
                enabled: words(entry.get("enabledTools")),
                disabled: words(entry.get("disabledTools")).unwrap_or_default(),
            })
        })
        .collect()
}

/// The person's own servers in Claude Code's `.claude.json`.
#[must_use]
pub fn from_claude(text: &str) -> Vec<Entry> {
    entries(text, "Claude Code")
}

/// The servers in Antigravity's `config/mcp_config.json`.
#[must_use]
pub fn from_antigravity(text: &str) -> Vec<Entry> {
    entries(text, "Antigravity")
}

/// The names in what `agy mcp list` prints, each with its URL or command: a table with a header, a row
/// each (`NAME TYPE STATUS COMMAND/URL`). Disabled ones and Akyba's own are left out.
#[must_use]
pub fn antigravity_rows(listing: &str) -> Vec<(String, String)> {
    let rows = listing.lines().skip_while(|line| !line.trim_start().starts_with("NAME")).skip(1);
    rows.filter_map(|line| {
        let mut words = line.split_whitespace();
        let (name, _, status) = (words.next()?, words.next()?, words.next()?);
        (status == "enabled" && !super::servers::is_akybas(name))
            .then(|| (name.to_owned(), words.next().unwrap_or_default().to_owned()))
    })
    .collect()
}

/// A plugin's server in Antigravity, which `agy mcp list` leaves out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginServer {
    /// What Antigravity calls it in a call, and what it names the folder of its tools:
    /// `acme-desk_mail`.
    pub agent_name: String,
    /// What its plugin calls it: `mail`.
    pub name: String,
    /// The plugin's folder.
    pub folder: PathBuf,
}

/// The servers of the plugins `agy plugin list --json` says are on.
#[must_use]
pub fn antigravity_plugins(listing: &str) -> Vec<PluginServer> {
    let Ok(plugins) = serde_json::from_str::<Vec<Value>>(listing) else { return Vec::new() };
    let servers = plugins.iter().filter(|plugin| plugin["enabled"] == true).filter_map(|plugin| {
        let (plugin_name, folder) = (plugin["name"].as_str()?, plugin["path"].as_str()?);
        let named = words(plugin.get("mcpServers"))?.into_iter().map(move |name| PluginServer {
            agent_name: format!("{plugin_name}_{name}"),
            name,
            folder: PathBuf::from(folder),
        });
        Some(named.collect::<Vec<_>>())
    });
    servers.flatten().filter(|server| !super::servers::is_akybas(&server.name)).collect()
}

/// The servers in a plugin's `mcp_config.json` that Akyba can start as Antigravity does: not one
/// named from the plugin's own folder.
#[must_use]
pub fn from_antigravity_plugin(text: &str) -> Vec<Entry> {
    let mut found = entries(text, "Antigravity");
    found.retain(|entry| match &entry.server.transport {
        Transport::Stdio { command, args } => !std::iter::once(command).chain(args).any(|word| word.starts_with('.')),
        Transport::Http { .. } => true,
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETUP: &str = r#"{
        "numStartups": 3,
        "mcpServers": {
            "mail": {"command": "npx", "args": ["-y", "@acme/mail-mcp"], "env": {"MAIL_TOKEN": "secret-1"}, "disabledTools": ["purge"]},
            "tracker": {"type": "http", "url": "https://mcp.example.com/tracker", "headers": {"Authorization": "Bearer secret-2"}, "enabledTools": ["list"]},
            "chat": {"serverUrl": "https://mcp.example.com/chat"},
            "old": {"type": "sse", "url": "https://mcp.example.com/sse"},
            "filled": {"command": "db-mcp", "env": {"KEY": "${DB_KEY}"}}
        }
    }"#;

    #[test]
    fn reads_an_agents_setup_keeps_no_secret_and_leaves_out_what_it_cant_reach() {
        let found = from_claude(SETUP);
        let names: Vec<&str> = found.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["mail", "tracker", "chat"]);
        let mail = &found[0].server;
        assert_eq!(mail.env, [("MAIL_TOKEN".to_owned(), "secret-1".to_owned())], "held for starting it");
        assert_eq!(found[1].server.auth, Auth::Header);
        let servers: Vec<&Server> = found.iter().map(|entry| &entry.server).collect();
        let saved = serde_json::to_string(&servers).expect("JSON");
        assert!(!saved.contains("secret-1") && !saved.contains("secret-2"), "{saved}");
        assert!(saved.contains("MAIL_TOKEN"));
        assert!(!found[0].uses("purge") && found[0].uses("list"), "off in the agent is off here");
        assert!(found[1].uses("list") && !found[1].uses("purge"));
        assert!(from_claude("not json").is_empty() && from_antigravity("").is_empty());
    }

    #[test]
    fn antigravitys_list_leaves_out_akybas_own_and_the_disabled() {
        let listing = "NAME             TYPE   STATUS    COMMAND/URL\n\
                       akyba-simulator  stdio  enabled   /Applications/Akyba.app/Contents/MacOS/akyba-mcp\n\
                       chat             http   enabled   https://mcp.example.com/chat\n\
                       notes            stdio  disabled  notes-mcp\n";
        let chat = ("chat".to_owned(), "https://mcp.example.com/chat".to_owned());
        assert_eq!(antigravity_rows(listing), [chat]);
    }

    #[test]
    fn names_never_hold_the_gateways_separator() {
        assert_eq!(clean_name("acme__mail"), "acme_mail");
        assert_eq!(clean_name("Team Chat!"), "Team_Chat");
        assert_eq!(clean_name("__"), "server");
    }

    #[test]
    fn antigravitys_plugins_say_which_servers_they_bring() {
        let listing = r#"[
            {"name": "acme-desk", "enabled": true, "path": "/plugins/acme-desk", "mcpServers": ["mail", "akyba-simulator"]},
            {"name": "off", "enabled": false, "path": "/plugins/off", "mcpServers": ["chat"]},
            {"name": "words", "enabled": true, "path": "/plugins/words"}
        ]"#;
        let mail = PluginServer {
            agent_name: "acme-desk_mail".into(),
            name: "mail".into(),
            folder: PathBuf::from("/plugins/acme-desk"),
        };
        assert_eq!(antigravity_plugins(listing), [mail]);
        assert_eq!(antigravity_plugins("No plugins installed."), []);

        let own = r#"{"mcpServers": {
            "mail": {"command": "npx", "args": ["-y", "@acme/mail-mcp"]},
            "chat": {"serverUrl": "https://mcp.example.com/chat"},
            "here": {"command": "node", "args": ["./server.js"]}
        }}"#;
        let names: Vec<String> = from_antigravity_plugin(own).into_iter().map(|entry| entry.name).collect();
        assert_eq!(names, ["mail", "chat"], "one in the plugin's folder is Antigravity's to start");
    }
}
