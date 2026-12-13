//! Akyba's own Tailscale node, inside Akyba (libtailscale): it signs in to the person's own
//! Tailscale account, apart from any Tailscale the Mac already runs (which may be an employer's),
//! and phones on that account reach Akyba through it.
//!
//! The node keeps its keys in a folder of its own. Signing in is a page in the browser; until then
//! the node is `NeedsLogin` with the page's address.

use serde::Deserialize;

/// Where the node stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Starting,
    /// Waiting for someone to sign in, at this page.
    NeedsLogin {
        url: Option<String>,
    },
    Running {
        tailnet: String,
        name: String,
        ips: Vec<String>,
    },
    Stopped,
}

impl State {
    /// Reads the node's status (Tailscale's own `ipnstate.Status` as JSON).
    pub fn from_status(json: &str) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Status {
            backend_state: String,
            #[serde(rename = "AuthURL", default)]
            auth_url: Option<String>,
            // Tailscale writes null, not [], before the node has an address.
            #[serde(rename = "TailscaleIPs", default)]
            tailscale_ips: Option<Vec<String>>,
            #[serde(rename = "Self", default)]
            me: Option<Peer>,
            #[serde(default)]
            current_tailnet: Option<Tailnet>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Peer {
            #[serde(rename = "DNSName", default)]
            dns_name: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Tailnet {
            #[serde(default)]
            name: Option<String>,
        }
        let Ok(status) = serde_json::from_str::<Status>(json) else { return Self::Starting };
        match status.backend_state.as_str() {
            "Running" => Self::Running {
                tailnet: status.current_tailnet.and_then(|tailnet| tailnet.name).unwrap_or_default(),
                name: status
                    .me
                    .and_then(|me| me.dns_name)
                    .map(|name| name.trim_end_matches('.').to_owned())
                    .unwrap_or_default(),
                ips: status.tailscale_ips.unwrap_or_default(),
            },
            "NeedsLogin" | "NeedsMachineAuth" => {
                Self::NeedsLogin { url: status.auth_url.filter(|url| !url.is_empty()) }
            }
            "Stopped" => Self::Stopped,
            _ => Self::Starting,
        }
    }
}

/// A host name Tailscale accepts, from the Mac's name: `akyba-` and lowercase letters, digits and
/// dashes.
pub fn host_name(mac: &str) -> String {
    let mut name = String::from("akyba-");
    let mut dash = false;
    for c in mac.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
            dash = false;
        } else if !dash && !name.ends_with('-') {
            name.push('-');
            dash = true;
        }
    }
    let name = name.trim_end_matches('-');
    name.chars().take(63).collect()
}

/// Hands every connection the node accepts on to `to`, a server on this Mac, byte for byte both
/// ways, on threads of its own until the listener closes. The server itself listens only on
/// loopback: the node is its one way in from the tailnet.
pub fn forward(listener: Listener, to: std::net::SocketAddr) -> std::io::Result<()> {
    forward_while(listener, to, || true)
}

/// The same, but each connection only while `open` says so; the rest are closed at once. For a
/// port that comes and goes: its listener stays, and stops passing anything on when it's gone.
pub fn forward_while(
    listener: Listener,
    to: std::net::SocketAddr,
    open: impl Fn() -> bool + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new().name("akyba-tailscale".into()).spawn(move || {
        while let Ok(phone) = listener.accept() {
            if !open() {
                continue;
            }
            let Ok(server) = std::net::TcpStream::connect(to) else { continue };
            let (Ok(mut phone_reading), Ok(mut server_writing)) = (phone.try_clone(), server.try_clone()) else {
                continue;
            };
            let (mut phone_writing, mut server_reading) = (phone, server);
            let _ = std::thread::Builder::new().name("akyba-tailscale-in".into()).spawn(move || {
                let _ = std::io::copy(&mut phone_reading, &mut server_writing);
                let _ = server_writing.shutdown(std::net::Shutdown::Write);
            });
            let _ = std::thread::Builder::new().name("akyba-tailscale-out".into()).spawn(move || {
                let _ = std::io::copy(&mut server_reading, &mut phone_writing);
                let _ = phone_writing.shutdown(std::net::Shutdown::Write);
            });
        }
    })?;
    Ok(())
}

#[cfg(feature = "embedded")]
mod embedded;

#[cfg(feature = "embedded")]
pub use embedded::{Listener, Node};

#[cfg(not(feature = "embedded"))]
mod absent {
    use std::io;
    use std::os::unix::net::UnixStream;
    use std::path::Path;

    use super::State;

    fn absent() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "this Akyba was built without Tailscale")
    }

    /// A node, in an Akyba built without Tailscale: none starts.
    pub struct Node;

    impl Node {
        pub fn start(_state: &Path, _host_name: &str) -> io::Result<Self> {
            Err(absent())
        }

        pub fn state(&self) -> State {
            State::Stopped
        }

        pub fn listen(&self, _port: u16) -> io::Result<Listener> {
            Err(absent())
        }

        pub fn dial(&self, _host: &str, _port: u16) -> io::Result<UnixStream> {
            Err(absent())
        }
    }

    pub struct Listener;

    impl Listener {
        pub fn accept(&self) -> io::Result<UnixStream> {
            Err(absent())
        }
    }
}

#[cfg(not(feature = "embedded"))]
pub use absent::{Listener, Node};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_nodes_state() {
        assert_eq!(
            State::from_status(r#"{"BackendState":"NeedsLogin","AuthURL":"https://login.tailscale.com/a/abc"}"#),
            State::NeedsLogin { url: Some("https://login.tailscale.com/a/abc".into()) }
        );
        assert_eq!(
            State::from_status(r#"{"BackendState":"NeedsLogin","AuthURL":""}"#),
            State::NeedsLogin { url: None }
        );
        assert_eq!(
            State::from_status(
                r#"{"BackendState":"Running","TailscaleIPs":["100.64.0.7","fd7a:115c:a1e0::7"],
                   "Self":{"DNSName":"akyba-studio.tail1234.ts.net."},"CurrentTailnet":{"Name":"someone@example.com"}}"#
            ),
            State::Running {
                tailnet: "someone@example.com".into(),
                name: "akyba-studio.tail1234.ts.net".into(),
                ips: vec!["100.64.0.7".into(), "fd7a:115c:a1e0::7".into()],
            }
        );
        assert_eq!(State::from_status("{}"), State::Starting);
        assert_eq!(State::from_status("not json"), State::Starting);
    }

    #[test]
    fn reads_a_node_that_has_no_address_yet() {
        let json = r#"{"BackendState":"NeedsLogin","AuthURL":"https://login.example/a/1","TailscaleIPs":null,"Self":{"DNSName":"","TailscaleIPs":null},"CurrentTailnet":null}"#;
        assert_eq!(State::from_status(json), State::NeedsLogin { url: Some("https://login.example/a/1".into()) });
    }

    #[test]
    fn makes_a_host_name_tailscale_takes() {
        assert_eq!(host_name("Sam’s MacBook Pro"), "akyba-sam-s-macbook-pro");
        assert_eq!(host_name("Studio"), "akyba-studio");
        assert_eq!(host_name("  !!  "), "akyba");
        assert!(host_name(&"x".repeat(200)).len() <= 63);
    }
}
