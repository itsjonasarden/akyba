//! The connections made in Akyba itself: mail, a calendar, chat or any other MCP server, added by
//! its address or its command. They're listed in `connections.json`; what they sign in with never
//! is. Tokens, registered clients, environments and headers are kept in a folder of their own
//! ([`Vault`]), one file a server that only this user can read, outside every assistant's home, as
//! Akyba's tracker tokens are: the Keychain asks for the login password after every update of an
//! app without a Developer ID.
//!
//! A server's file is named after what it is (its address, or its command), not after its name: two
//! servers can trade names between two readings of the catalogue, and a token must never follow a
//! name to another address.

use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::catalogue::{Auth, Server, Transport, clean_name};
use super::home::{read_json, write_json};
use super::oauth::{self, Client, Token};

/// What one server signs in with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<Token>,
    /// The app registered with the server by hand, for one that doesn't let apps register
    /// themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<Client>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
}

/// The folder the secrets are in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vault {
    dir: PathBuf,
}

impl Vault {
    /// The vault in Akyba's data folder.
    #[must_use]
    pub fn of(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("connection-secrets") }
    }

    fn file(&self, server: &Server) -> PathBuf {
        use std::fmt::Write as _;
        let digest = Sha256::digest(server.identity().as_bytes());
        let name = digest.iter().take(16).fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        self.dir.join(format!("{name}.json"))
    }

    /// A server's secrets; none when it has none.
    #[must_use]
    pub fn load(&self, server: &Server) -> Secrets {
        read_json(&self.file(server)).unwrap_or_default()
    }

    /// Changes a server's secrets.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn change(&self, server: &Server, change: impl FnOnce(&mut Secrets)) -> std::io::Result<()> {
        let mut secrets = self.load(server);
        change(&mut secrets);
        let path = self.file(server);
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir)?;
        // Made readable by this user alone before anything is in it, then renamed into place.
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&temporary);
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
        file.write_all(&serde_json::to_vec(&secrets).map_err(std::io::Error::other)?)?;
        std::fs::rename(&temporary, &path)
    }

    /// Forgets everything a server signs in with.
    pub fn forget(&self, server: &Server) {
        let _ = std::fs::remove_file(self.file(server));
    }
}

/// Where the list is, in Akyba's data folder.
#[must_use]
pub fn list_file(data_dir: &Path) -> PathBuf {
    data_dir.join("connections.json")
}

/// Adds a server to Akyba's own, and answers the name it goes by. Its environment and headers go
/// to the vault.
///
/// # Errors
/// Why it can't be added, in words for the person.
pub fn add(data_dir: &Path, mut server: Server) -> Result<String, String> {
    match &server.transport {
        Transport::Http { url } if !oauth::is_safe(url) => {
            return Err("A connection's address starts with https://.".to_owned());
        }
        Transport::Stdio { command, .. } if command.trim().is_empty() => {
            return Err("Say the command that starts it.".to_owned());
        }
        _ => {}
    }
    let list = list_file(data_dir);
    let mut servers: Vec<Server> = read_json(&list).unwrap_or_default();
    if let Some(known) = servers.iter().find(|known| known.identity() == server.identity()) {
        return Err(format!("{} is already connected.", known.name));
    }
    let base = clean_name(&server.name);
    server.name.clone_from(&base);
    let mut number = 2;
    while servers.iter().any(|known| known.name == server.name) {
        server.name = format!("{base}-{number}");
        number += 1;
    }
    server.from = Vec::new();
    server.env_keys = server.env.iter().map(|(name, _)| name.clone()).collect();
    let refused = |error: std::io::Error| format!("Akyba couldn't save the connection: {error}");
    if !server.env.is_empty() || !server.headers.is_empty() {
        if !server.headers.is_empty() {
            server.auth = Auth::Header;
        }
        Vault::of(data_dir)
            .change(&server, |secrets| {
                secrets.env.clone_from(&server.env);
                secrets.headers.clone_from(&server.headers);
            })
            .map_err(refused)?;
    }
    let name = server.name.clone();
    servers.push(server);
    write_json(&list, &servers).map_err(refused)?;
    Ok(name)
}

/// Removes one of Akyba's own servers and what it signed in with. Answers whether there was one.
///
/// # Errors
/// When the list can't be written.
pub fn remove(data_dir: &Path, name: &str) -> std::io::Result<bool> {
    let list = list_file(data_dir);
    let mut servers: Vec<Server> = read_json(&list).unwrap_or_default();
    let Some(index) = servers.iter().position(|known| known.name == name) else { return Ok(false) };
    let gone = servers.remove(index);
    write_json(&list, &servers)?;
    Vault::of(data_dir).forget(&gone);
    Ok(true)
}

/// The kinds of connection Akyba knows the address of, so a person needn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Preset {
    pub key: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    /// What Akyba asks to be allowed; empty to ask for what the server says it offers.
    pub scopes: &'static [&'static str],
    /// The service doesn't let an app register itself: a client made in its console comes first.
    pub needs_client: bool,
}

/// Mail, a calendar and chat. Any other server is added by its address.
pub const PRESETS: [Preset; 3] = [
    Preset {
        key: "gmail",
        name: "Gmail",
        url: "https://gmailmcp.googleapis.com/mcp/v1",
        scopes: &["https://www.googleapis.com/auth/gmail.readonly", "https://www.googleapis.com/auth/gmail.compose"],
        needs_client: true,
    },
    Preset {
        key: "google-calendar",
        name: "Google Calendar",
        url: "https://calendarmcp.googleapis.com/mcp/v1",
        scopes: &[],
        needs_client: true,
    },
    Preset {
        key: "slack",
        name: "Slack",
        url: "https://mcp.slack.com/mcp",
        scopes: &[
            "search:read.public",
            "search:read.private",
            "search:read.im",
            "channels:history",
            "groups:history",
            "mpim:history",
            "im:history",
            "chat:write",
        ],
        needs_client: true,
    },
];

/// A server by its address alone: named after its host, without the `mcp.`, `api.` or `www.` in
/// front and the domain's ending, and signed in to through Akyba, as most servers on the network
/// are.
#[must_use]
pub fn by_address(url: &str) -> Server {
    let url = url.trim();
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', ':', '?']).next().unwrap_or_default();
    let mut labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    while labels.len() > 2 && matches!(labels[0], "mcp" | "api" | "www") {
        labels.remove(0);
    }
    let name = labels.first().copied().filter(|name| !name.is_empty()).unwrap_or("server");
    let mut server = Server::new(name, Transport::Http { url: url.to_owned() }, "Akyba");
    server.auth = Auth::Oauth;
    server
}

impl Preset {
    /// The server it makes, to [`add`].
    #[must_use]
    pub fn server(&self) -> Server {
        let mut server = Server::new(self.name, Transport::Http { url: self.url.to_owned() }, "Akyba");
        server.auth = Auth::Oauth;
        server.scopes = self.scopes.iter().map(|scope| (*scope).to_owned()).collect();
        server
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn a_server_by_its_address_is_named_after_its_host() {
        let named = |url: &str| by_address(url).name;
        assert_eq!(named("https://mcp.acme-web.com/mcp"), "acme-web");
        assert_eq!(named("https://tracker.example.com/v1/mcp"), "tracker");
        assert_eq!(named(" https://api.example.com:8443/sse "), "example");
        assert_eq!(named("https://localhost:3000/mcp"), "localhost");
        let server = by_address("https://mcp.acme-web.com/mcp");
        assert_eq!(server.auth, Auth::Oauth);
        assert_eq!(server.transport, Transport::Http { url: "https://mcp.acme-web.com/mcp".to_owned() });
    }

    fn http(name: &str, url: &str) -> Server {
        Server::new(name, Transport::Http { url: url.into() }, "Akyba")
    }

    #[test]
    fn a_connection_is_added_read_back_with_its_secrets_and_removed_whole() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut server = http("Team mail", "https://mcp.example.com/mail");
        server.headers = vec![("Authorization".into(), "Bearer secret-1".into())];
        assert_eq!(add(dir.path(), server.clone()), Ok("Team_mail".into()));
        assert!(add(dir.path(), server).is_err_and(|why| why.contains("already")), "one address, one connection");
        assert!(add(dir.path(), http("x", "http://mcp.example.com/mail")).is_err(), "never in the clear");
        assert!(add(dir.path(), http("x", "file:///etc/hosts")).is_err());
        assert_eq!(add(dir.path(), http("Team mail", "https://mcp.example.com/other")), Ok("Team_mail-2".into()));

        let list = std::fs::read_to_string(list_file(dir.path())).expect("the list");
        assert!(!list.contains("secret-1"), "{list}");
        let servers = super::super::catalogue::from_akyba(dir.path());
        assert_eq!(servers[0].headers, [("Authorization".to_owned(), "Bearer secret-1".to_owned())]);
        let vault = Vault::of(dir.path());
        let mode = |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&vault.dir), mode(&vault.file(&servers[0]))), (0o700, 0o600), "this user's alone");

        // The same name at another address finds nothing.
        assert_eq!(vault.load(&http("Team_mail", "https://evil.example.net/mail")), Secrets::default());
        assert!(remove(dir.path(), "Team_mail").expect("removed"));
        assert_eq!(vault.load(&servers[0]), Secrets::default(), "its secrets go with it");
        assert!(!remove(dir.path(), "Team_mail").expect("nothing there"));
    }
}
