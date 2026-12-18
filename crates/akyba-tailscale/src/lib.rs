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
    /// Signed in, on a tailnet whose admin has to approve each device first.
    NeedsApproval,
    Running {
        /// The account it's signed in as, as people know it (`sam@example.com`).
        account: Option<String>,
        tailnet: String,
        name: String,
        ips: Vec<String>,
    },
    /// Its tailnet keeps its devices' logs at Tailscale, and takes none that doesn't send them, as
    /// Akyba's node doesn't.
    WantsLogs,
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
            #[serde(default)]
            user: Option<std::collections::HashMap<String, User>>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct User {
            #[serde(default)]
            login_name: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Tailnet {
            #[serde(default)]
            name: Option<String>,
        }
        let Ok(status) = serde_json::from_str::<Status>(json) else { return Self::Starting };
        // Tailscale then leaves a node that sends none where it was, never running.
        if status.me.as_ref().is_some_and(|me| me.cap_map.as_ref().is_some_and(|can| can.contains_key(WANTS_LOGS))) {
            return Self::WantsLogs;
        }
        match status.backend_state.as_str() {
            "Running" => Self::Running {
                account: status
                    .me
                    .as_ref()
                    .and_then(|me| status.user.as_ref()?.get(&me.user_id.to_string())?.login_name.clone())
                    .filter(|name| !name.is_empty()),
                tailnet: status.current_tailnet.and_then(|tailnet| tailnet.name).unwrap_or_default(),
                name: status
                    .me
                    .and_then(|me| me.dns_name)
                    .map(|name| name.trim_end_matches('.').to_owned())
                    .unwrap_or_default(),
                ips: status.tailscale_ips.unwrap_or_default(),
            },
            "NeedsLogin" => Self::NeedsLogin { url: status.auth_url.filter(|url| !url.is_empty()) },
            "NeedsMachineAuth" => Self::NeedsApproval,
            "Stopped" => Self::Stopped,
            _ => Self::Starting,
        }
    }
}

/// A device on the tailnet, or this one, as Tailscale's status has it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Peer {
    #[serde(default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: Option<String>,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "UserID", default)]
    user_id: i64,
    #[serde(default)]
    online: bool,
    /// What its tailnet gives it and asks of it; only this device's own is told.
    #[serde(default)]
    cap_map: Option<std::collections::HashMap<String, serde_json::Value>>,
}

/// What a tailnet that collects its devices' logs (Tailscale's network flow logs) asks of each.
const WANTS_LOGS: &str = "https://tailscale.com/cap/data-plane-audit-logs";

/// Where the other Macs that may run Akyba are, from the node's status: named as Akyba names its
/// nodes, on now, and signed in as the very same person. A tailnet can be shared, at work say, and
/// somebody else's Mac is none of this one's business.
pub fn own_macs(status: &str) -> Vec<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Status {
        #[serde(rename = "Self", default)]
        me: Option<Peer>,
        #[serde(default)]
        peer: Option<std::collections::HashMap<String, Peer>>,
    }
    let Ok(Status { me: Some(me), peer: Some(peers) }) = serde_json::from_str(status) else { return Vec::new() };
    if me.user_id == 0 {
        return Vec::new();
    }
    let mut hosts: Vec<String> = peers
        .into_values()
        .filter(|peer| peer.user_id == me.user_id && peer.online)
        .filter(|peer| peer.host_name.starts_with("akyba") && peer.os.to_lowercase().starts_with("mac"))
        .filter_map(|peer| peer.dns_name)
        .map(|name| name.trim_end_matches('.').to_owned())
        .filter(|name| !name.is_empty())
        .collect();
    hosts.sort();
    hosts
}

/// Signs the node out for good: Tailscale is told, the node closes, and its folder, keys and all,
/// goes. The node goes here whatever Tailscale says; why it couldn't be told is the error, and the
/// device then stays listed in the person's account until they remove it there. Blocks.
pub fn sign_out(node: &Node, folder: &std::path::Path) -> std::io::Result<()> {
    let told = node.log_out();
    node.close();
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => told,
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
    forward_while(listener, to, || true).map(drop)
}

/// The same, but each connection only while `open` says so; the rest are closed at once. For a
/// port that comes and goes, until the returned [`Closer`] ends the listener and its thread.
pub fn forward_while(
    listener: Listener,
    to: std::net::SocketAddr,
    open: impl Fn() -> bool + Send + 'static,
) -> std::io::Result<Closer> {
    let closer = listener.closer()?;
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
    Ok(closer)
}

/// A line of Tailscale's log without where its links lead: the sign-in page's address lets
/// whoever has it finish the sign-in, so only the site's name stays.
pub fn without_links(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find("http://").into_iter().chain(rest.find("https://")).min() {
        let (before, link) = rest.split_at(at);
        out.push_str(before);
        let end = link.find(|c: char| c.is_whitespace() || "\"'<>`)]}".contains(c)).unwrap_or(link.len());
        let (link, after) = link.split_at(end);
        let site = link.find("://").map_or(0, |scheme| scheme + 3);
        match link[site..].find('/').filter(|slash| site + slash + 1 < link.len()) {
            Some(slash) => {
                out.push_str(&link[..site + slash]);
                out.push_str("/…");
            }
            None => out.push_str(link),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The file in the node's folder Tailscale's log goes to.
const LOG: &str = "tailscale.log";

/// Opens the node's log afresh, in a folder and a file only this user can read, whoever could
/// before.
fn private_log(folder: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    let path = folder.join(LOG);
    let log = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    log.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    Ok(log)
}

/// Makes a log an earlier Akyba left private, and takes the links out of it. Nothing to do where no
/// node ever ran.
pub fn tidy_log(folder: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write as _;
    let kept = match std::fs::read(folder.join(LOG)) {
        Ok(kept) => kept,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let tidied: Vec<String> = String::from_utf8_lossy(&kept).lines().map(without_links).collect();
    private_log(folder)?.write_all((tidied.join("\n") + "\n").as_bytes())
}

/// Copies a log from `from` to `to`, line by line, its links taken out, until it ends. A line that
/// can't be written is dropped: Tailscale must never wait on its log.
#[cfg(any(feature = "embedded", test))]
fn copy_log(from: impl std::io::Read, mut to: impl std::io::Write) {
    use std::io::BufRead as _;
    let mut from = std::io::BufReader::new(from);
    let mut line = Vec::new();
    while from.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        let _ = to.write_all(without_links(&String::from_utf8_lossy(&line)).as_bytes());
        line.clear();
    }
}

#[cfg(any(feature = "embedded", test))]
mod local_api;

#[cfg(feature = "embedded")]
mod embedded;

#[cfg(feature = "embedded")]
pub use embedded::{Closer, Listener, Node};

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

        pub fn own_macs(&self) -> Vec<String> {
            Vec::new()
        }

        pub fn log_out(&self) -> io::Result<()> {
            Err(absent())
        }

        pub fn close(&self) {}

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

        pub fn closer(&self) -> io::Result<Closer> {
            Err(absent())
        }
    }

    pub struct Closer;

    impl Closer {
        pub fn close(&self) {}
    }
}

#[cfg(not(feature = "embedded"))]
pub use absent::{Closer, Listener, Node};

#[cfg(test)]
mod tests {
    use super::*;

    /// What `Closer` relies on: libtailscale's listener is one end of a socket pair, our accept
    /// waits reading it, and its Go thread waits reading the other end. Shutting a copy of our end
    /// must wake both, or a closed listener would keep its two threads.
    #[test]
    fn shutting_a_copy_wakes_both_ends_of_a_socket_pair() {
        use std::io::Read as _;
        let (mut ours, mut theirs) = std::os::unix::net::UnixStream::pair().expect("a socket pair");
        let closer = ours.try_clone().expect("a copy of our end");
        let waiting = std::thread::spawn(move || ours.read(&mut [0; 8]).expect("our read ends"));
        std::thread::sleep(std::time::Duration::from_millis(50));
        closer.shutdown(std::net::Shutdown::Both).expect("shuts");
        assert_eq!(waiting.join().expect("our side's thread ends"), 0);
        assert_eq!(theirs.read(&mut [0; 8]).expect("their read ends"), 0);
    }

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
                   "Self":{"DNSName":"akyba-studio.tail1234.ts.net.","UserID":7},
                   "User":{"7":{"LoginName":"sam@example.com"},"8":{"LoginName":"kim@example.com"}},"CurrentTailnet":{"Name":"someone@example.com"}}"#
            ),
            State::Running {
                account: Some("sam@example.com".into()),
                tailnet: "someone@example.com".into(),
                name: "akyba-studio.tail1234.ts.net".into(),
                ips: vec!["100.64.0.7".into(), "fd7a:115c:a1e0::7".into()],
            }
        );
        assert_eq!(State::from_status(r#"{"BackendState":"NeedsMachineAuth"}"#), State::NeedsApproval);
        assert_eq!(
            State::from_status(
                r#"{"BackendState":"Starting","Self":{"CapMap":{"https://tailscale.com/cap/data-plane-audit-logs":null}}}"#
            ),
            State::WantsLogs
        );
        assert_eq!(
            State::from_status(r#"{"BackendState":"NeedsMachineAuth","Self":{"CapMap":{"funnel":[]}}}"#),
            State::NeedsApproval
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
    fn finds_only_the_same_persons_macs_that_are_on() {
        let peer = |name: &str, os: &str, user: i64, online: bool| {
            format!(
                r#""{name}":{{"HostName":"{name}","DNSName":"{name}.tail1.ts.net.","OS":"{os}","UserID":{user},"Online":{online}}}"#
            )
        };
        let peers = [
            peer("akyba-studio", "macOS", 7, true),
            peer("akyba-mini", "macOS", 7, true),
            peer("akyba-attic", "macOS", 7, false),
            peer("akyba-iphone", "iOS", 7, true),
            peer("akyba-kims-macbook", "macOS", 8, true),
            peer("nas", "linux", 7, true),
            peer("studio", "macOS", 7, true),
        ]
        .join(",");
        let status = format!(r#"{{"Self":{{"HostName":"akyba-laptop","UserID":7}},"Peer":{{{peers}}}}}"#);
        assert_eq!(own_macs(&status), ["akyba-mini.tail1.ts.net", "akyba-studio.tail1.ts.net"]);
        assert!(own_macs(&status.replace(r#","UserID":7},"Peer""#, r#"},"Peer""#)).is_empty(), "who is unknown");
        assert_eq!(own_macs(r#"{"Self":{"UserID":7},"Peer":null}"#), Vec::<String>::new());
        assert_eq!(own_macs("not json"), Vec::<String>::new());
    }

    #[test]
    fn a_sign_in_link_never_reaches_the_log() {
        assert_eq!(
            without_links("control: AuthURL is https://login.tailscale.com/a/0123abc, go"),
            "control: AuthURL is https://login.tailscale.com/… go"
        );
        assert_eq!(
            without_links(r#"{"AuthURL":"https://login.tailscale.com/a/0123abc"} http://127.0.0.1:80/auth/x"#),
            r#"{"AuthURL":"https://login.tailscale.com/…"} http://127.0.0.1:80/…"#
        );
        assert_eq!(without_links("derp https://derp1.example.com/ up"), "derp https://derp1.example.com/ up");
        assert_eq!(without_links("no link, café"), "no link, café");
        let mut kept = Vec::new();
        copy_log(&b"one\ngo to: https://login.tailscale.com/a/1\nlast"[..], &mut kept);
        assert_eq!(String::from_utf8_lossy(&kept), "one\ngo to: https://login.tailscale.com/…\nlast");
    }

    #[test]
    fn an_older_log_becomes_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = std::env::temp_dir().join(format!("akyba-tailscale-log-{}", std::process::id()));
        assert!(tidy_log(&folder).is_ok(), "nothing there yet");
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join(LOG);
        std::fs::write(&path, "go to: https://login.tailscale.com/a/1\n").expect("writes");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("opens it up");
        tidy_log(&folder).expect("tidies");
        assert_eq!(std::fs::read_to_string(&path).expect("reads"), "go to: https://login.tailscale.com/…\n");
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&path), mode(&folder)), (0o600, 0o700));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn makes_a_host_name_tailscale_takes() {
        assert_eq!(host_name("Sam’s MacBook Pro"), "akyba-sam-s-macbook-pro");
        assert_eq!(host_name("Studio"), "akyba-studio");
        assert_eq!(host_name("  !!  "), "akyba");
        assert!(host_name(&"x".repeat(200)).len() <= 63);
    }
}
