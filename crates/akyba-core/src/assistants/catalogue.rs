//! The MCP servers an assistant can be given: those the person already set up for Claude Code,
//! Codex or Antigravity, and those added in Akyba itself (`connections.json`). Read, never
//! written. The same server found in two places is one, by its command and arguments or its URL.
//!
//! Secrets stay where they are: a stdio server's environment and an HTTP server's headers are read
//! from its own config each time the catalogue is read, held in memory, and only their names are
//! ever written. Connections an agent's online account attaches can't be listed or gated, so they
//! aren't here: a person adds such a server in Akyba instead.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::connections::{Vault, list_file};
use super::home::read_json;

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
    /// MCP's OAuth sign-in, done once in Akyba; the token is in the vault ([`super::connections`]).
    Oauth,
}

/// One server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// Its name, unique in the catalogue, without the gateway's separator.
    pub name: String,
    pub transport: Transport,
    /// Where it was found: "Claude Code", "Claude Code (acme-web)", "Codex", "Antigravity", "Akyba".
    #[serde(default)]
    pub from: Vec<String>,
    #[serde(default)]
    pub auth: Auth,
    /// The names of its environment variables; their values are never kept.
    #[serde(default)]
    pub env_keys: Vec<String>,
    /// What signing in asks to be allowed; empty for what the server itself says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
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
            scopes: Vec::new(),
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

    /// What makes two entries the same server.
    pub(super) fn identity(&self) -> String {
        match &self.transport {
            Transport::Stdio { command, args } => format!("{command} {}", args.join(" ")),
            Transport::Http { url } => url.trim_end_matches('/').to_owned(),
        }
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
    value
        .and_then(Value::as_object)
        .map(|fields| {
            fields.iter().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned()))).collect()
        })
        .unwrap_or_default()
}

/// One entry of a Claude Code `mcpServers` object (`~/.claude.json`, `.mcp.json`).
fn claude_entry(name: &str, entry: &Value, from: &str) -> Option<Server> {
    let kind = entry.get("type").and_then(Value::as_str).unwrap_or("stdio");
    if let Some(url) = entry.get("url").and_then(Value::as_str).filter(|_| kind != "stdio") {
        return Some(
            Server::new(name, Transport::Http { url: url.to_owned() }, from).with_headers(pairs(entry.get("headers"))),
        );
    }
    let command = entry.get("command")?.as_str()?.to_owned();
    let args = entry
        .get("args")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    Some(Server::new(name, Transport::Stdio { command, args }, from).with_env(pairs(entry.get("env"))))
}

fn claude_servers(servers: Option<&Value>, from: &str) -> Vec<Server> {
    servers
        .and_then(Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .filter(|(name, _)| !is_akybas(name))
                .filter_map(|(name, entry)| claude_entry(name, entry, from))
                .collect()
        })
        .unwrap_or_default()
}

/// The servers in Claude Code's `~/.claude.json`: the person's own, and each project's (named with
/// the project's folder).
#[must_use]
pub fn from_claude(text: &str) -> Vec<Server> {
    let Ok(config) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut servers = claude_servers(config.get("mcpServers"), "Claude Code");
    for (path, project) in config.get("projects").and_then(Value::as_object).into_iter().flatten() {
        let folder = Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        servers.extend(claude_servers(project.get("mcpServers"), &format!("Claude Code ({folder})")));
    }
    servers
}

/// The servers in a project's `.mcp.json`.
#[must_use]
pub fn from_project(text: &str, folder: &str) -> Vec<Server> {
    serde_json::from_str::<Value>(text)
        .map(|config| claude_servers(config.get("mcpServers"), &format!("Claude Code ({folder})")))
        .unwrap_or_default()
}

/// The servers in Codex's `config.toml` (`[mcp_servers.<name>]`), the turned-off ones left out.
#[must_use]
pub fn from_codex(text: &str) -> Vec<Server> {
    let Ok(config) = text.parse::<toml_edit::DocumentMut>() else { return Vec::new() };
    let Some(servers) = config.get("mcp_servers").and_then(toml_edit::Item::as_table_like) else { return Vec::new() };
    servers
        .iter()
        .filter(|(name, _)| !is_akybas(name))
        .filter_map(|(name, entry)| {
            let entry = entry.as_table_like()?;
            let string = |key: &str| entry.get(key).and_then(toml_edit::Item::as_str).map(str::to_owned);
            let table = |key: &str| -> Vec<(String, String)> {
                entry
                    .get(key)
                    .and_then(toml_edit::Item::as_table_like)
                    .map(|table| {
                        table
                            .iter()
                            .filter_map(|(name, value)| Some((name.to_owned(), value.as_str()?.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            if entry.get("enabled").and_then(toml_edit::Item::as_bool) == Some(false) {
                return None;
            }
            if let Some(url) = string("url") {
                let mut headers = table("http_headers");
                if let Some(variable) = string("bearer_token_env_var") {
                    // The token is in the environment Codex is started with; read for now only.
                    let token = std::env::var(&variable).unwrap_or_default();
                    headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
                }
                return Some(Server::new(name, Transport::Http { url }, "Codex").with_headers(headers));
            }
            let args = entry
                .get("args")
                .and_then(toml_edit::Item::as_array)
                .map(|args| args.iter().filter_map(|arg| arg.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            Some(
                Server::new(name, Transport::Stdio { command: string("command")?, args }, "Codex")
                    .with_env(table("env")),
            )
        })
        .collect()
}

/// The servers `agy mcp list` prints: a table with a header, a row each (`NAME TYPE STATUS
/// COMMAND/URL`). Disabled ones and Akyba's own aren't offered. Its listing has no environment or
/// headers, so such a server is added in Akyba instead.
#[must_use]
pub fn from_antigravity(listing: &str) -> Vec<Server> {
    listing
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("NAME"))
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (name, kind, status) = (words.next()?, words.next()?, words.next()?);
            let rest: Vec<String> = words.map(str::to_owned).collect();
            if status != "enabled" || is_akybas(name) || rest.is_empty() {
                return None;
            }
            let transport = if kind == "stdio" {
                Transport::Stdio { command: rest[0].clone(), args: rest[1..].to_vec() }
            } else {
                Transport::Http { url: rest[0].clone() }
            };
            Some(Server::new(name, transport, "Antigravity"))
        })
        .collect()
}

/// Akyba's own servers in an agent's setup (its simulator tools, the assistants' gateway).
fn is_akybas(name: &str) -> bool {
    name.starts_with("akyba") || name == crate::machines::simulator::SERVER
}

/// The servers added in Akyba (`connections.json` in its data folder), with the environment and
/// headers its vault keeps for them.
#[must_use]
pub fn from_akyba(data_dir: &Path) -> Vec<Server> {
    let servers: Vec<Server> = read_json(&list_file(data_dir)).unwrap_or_default();
    let vault = Vault::of(data_dir);
    servers
        .into_iter()
        .map(|mut server| {
            server.name = clean_name(&server.name);
            server.from = vec!["Akyba".to_owned()];
            let secrets = vault.load(&server);
            (server.env, server.headers) = (secrets.env, secrets.headers);
            server
        })
        .collect()
}

/// Every server, the same one found twice kept once (the first found, with both places), and
/// names made unique.
#[must_use]
pub fn merged(found: impl IntoIterator<Item = Vec<Server>>) -> Vec<Server> {
    let mut servers: Vec<Server> = Vec::new();
    for server in found.into_iter().flatten() {
        if let Some(known) = servers.iter_mut().find(|known| known.identity() == server.identity()) {
            for place in server.from {
                if !known.from.contains(&place) {
                    known.from.push(place);
                }
            }
            continue;
        }
        let mut server = server;
        let base = server.name.clone();
        let mut number = 2;
        while servers.iter().any(|known| known.name == server.name) {
            server.name = format!("{base}-{number}");
            number += 1;
        }
        servers.push(server);
    }
    servers
}

/// Where the agents' setups are.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// Each Claude Code account's `.claude.json`.
    pub claude: Vec<PathBuf>,
    /// Each Codex account's `config.toml`.
    pub codex: Vec<PathBuf>,
    /// The repositories open in Akyba, whose `.mcp.json` may name servers.
    pub repositories: Vec<PathBuf>,
    /// What `agy mcp list` printed, when it was asked.
    pub antigravity: Option<String>,
    /// Akyba's data folder, where its own connections are.
    pub data_dir: PathBuf,
}

/// Every server: Akyba's own first, then Claude Code's, the open repositories', Codex's and
/// Antigravity's. A setup that isn't there has none.
#[must_use]
pub fn read(places: &Places) -> Vec<Server> {
    let text = |path: &PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    let folder = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut found = vec![from_akyba(&places.data_dir)];
    found.extend(places.claude.iter().map(|path| from_claude(&text(path))));
    found.extend(places.repositories.iter().map(|path| from_project(&text(&path.join(".mcp.json")), &folder(path))));
    found.extend(places.codex.iter().map(|path| from_codex(&text(path))));
    found.extend(places.antigravity.as_deref().map(from_antigravity));
    merged(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{
        "numStartups": 3,
        "mcpServers": {
            "mail": {"command": "npx", "args": ["-y", "@acme/mail-mcp"], "env": {"MAIL_TOKEN": "secret-1"}},
            "tracker": {"type": "http", "url": "https://mcp.example.com/tracker", "headers": {"Authorization": "Bearer secret-2"}}
        },
        "projects": {"/Users/sam/code/acme-web": {"mcpServers": {"db": {"command": "db-mcp", "args": ["--read-only"]}}}}
    }"#;

    const CODEX: &str = r#"
model = "gpt-6.2-sol"
[mcp_servers.mail]
command = "npx"
args = ["-y", "@acme/mail-mcp"]
env = { MAIL_TOKEN = "secret-1" }

[mcp_servers.calendar]
url = "https://mcp.example.com/calendar"

[mcp_servers.old]
command = "old-mcp"
enabled = false

[mcp_servers.simulator]
command = "/Applications/Akyba.app/Contents/MacOS/akyba-mcp"
"#;

    const AGY: &str = "NAME             TYPE   STATUS    COMMAND/URL\n\
                       akyba-simulator  stdio  enabled   /Applications/Akyba.app/Contents/MacOS/akyba-mcp\n\
                       chat             http   enabled   https://mcp.example.com/chat\n\
                       notes            stdio  disabled  notes-mcp\n";

    fn names(servers: &[Server]) -> Vec<&str> {
        servers.iter().map(|server| server.name.as_str()).collect()
    }

    #[test]
    fn lists_every_agents_servers_once_and_keeps_no_secret() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("connections.json"), r#"[{"name": "team chat", "transport": {"type": "http", "url": "https://mcp.example.com/chat/"}, "auth": "oauth"}]"#)
            .expect("written");
        let repository = dir.path().join("acme-api");
        std::fs::create_dir_all(&repository).expect("a repository");
        for (path, text) in [
            (dir.path().join("claude.json"), CLAUDE),
            (dir.path().join("config.toml"), CODEX),
            (repository.join(".mcp.json"), r#"{"mcpServers": {"logs": {"command": "logs-mcp"}}}"#),
        ] {
            std::fs::write(path, text).expect("written");
        }
        let servers = read(&Places {
            claude: vec![dir.path().join("claude.json"), dir.path().join("no-such-account.json")],
            codex: vec![dir.path().join("config.toml")],
            repositories: vec![repository],
            antigravity: Some(AGY.to_owned()),
            data_dir: dir.path().to_owned(),
        });
        assert_eq!(names(&servers), ["team_chat", "mail", "tracker", "db", "logs", "calendar"]);
        assert_eq!(servers[4].from, ["Claude Code (acme-api)"], "an open repository's own");
        let chat = &servers[0];
        assert_eq!(chat.from, ["Akyba", "Antigravity"], "the same URL is one server");
        assert_eq!(chat.auth, Auth::Oauth);
        let mail = &servers[1];
        assert_eq!(mail.from, ["Claude Code", "Codex"]);
        assert_eq!(mail.env_keys, ["MAIL_TOKEN"]);
        assert_eq!(mail.env, [("MAIL_TOKEN".to_owned(), "secret-1".to_owned())], "held for starting it");
        assert_eq!(servers[2].auth, Auth::Header);
        assert_eq!(servers[3].from, ["Claude Code (acme-web)"], "a project's server, by its folder");
        // What goes to disk names the secrets but never holds them.
        let saved = serde_json::to_string(&servers).expect("JSON");
        assert!(!saved.contains("secret-1") && !saved.contains("secret-2"), "{saved}");
        assert!(saved.contains("MAIL_TOKEN"));
    }

    #[test]
    fn names_never_hold_the_gateways_separator_and_stay_unique() {
        assert_eq!(clean_name("acme__mail"), "acme_mail");
        assert_eq!(clean_name("Team Chat!"), "Team_Chat");
        assert_eq!(clean_name("__"), "server");
        let one = Server::new("mail", Transport::Stdio { command: "a".into(), args: Vec::new() }, "Codex");
        let two = Server::new("mail", Transport::Stdio { command: "b".into(), args: Vec::new() }, "Claude Code");
        assert_eq!(names(&merged([vec![one, two]])), ["mail", "mail-2"]);
        assert!(from_claude("not json").is_empty() && from_codex("[[[").is_empty() && from_antigravity("").is_empty());
    }
}
