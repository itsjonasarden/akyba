//! Where phones reach Akyba (the Phone feature): a small HTTP and WebSocket server on the Mac's
//! Tailscale address. It answers a browser at `/` with a line saying what it is, and runs a WebSocket
//! per phone at `/socket`;
//! what goes over the socket is the app's business.
//!
//! Plain threads, like the bridge: one accepting, and for each phone one reading and one writing,
//! so a phone that reads slowly never holds up a pane or another phone.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

pub mod client;

/// The port Akyba listens on, the same every time, so a phone's home-screen app keeps finding it.
pub const DEFAULT_PORT: u16 = 7377;

/// How the line a browser gets at `/` starts, on every Akyba: how one Mac knows another runs it.
pub const GREETING: &str = "Akyba listens here";

/// How many messages may wait for one phone. A phone further behind is let go; it reconnects and
/// starts again from a fresh copy of the screen, which is cheaper than buffering without end.
const QUEUE: usize = 1024;
/// Phones at once: more is someone trying, not someone using.
const MAX_CLIENTS: usize = 8;
/// A request's head is a few hundred bytes; anything near this isn't a browser.
const MAX_HEAD: usize = 16 * 1024;
/// The largest message a phone may send: a pasted prompt, not a file.
const MAX_MESSAGE: usize = 1024 * 1024;
/// How long a request may take to arrive, so a connection that never finishes doesn't hold a
/// thread.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a quiet connection is pinged, so a phone that went away (asleep, out of signal) is
/// noticed when the write fails.
const PING_EVERY: Duration = Duration::from_secs(25);

/// One phone's connection, numbered from 1 for as long as the server runs.
pub type ClientId = u64;

/// What happened on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Connected(ClientId),
    Text(ClientId, String),
    Binary(ClientId, Vec<u8>),
    /// The phone went away, or was let go.
    Closed(ClientId),
}

/// The running server; it stops, and lets every phone go, when dropped.
pub struct Server {
    address: SocketAddr,
    shared: Arc<Shared>,
}

/// What the threads share.
struct Shared {
    /// Each phone's queue of messages to send; dropping one ends that phone's connection.
    clients: Mutex<HashMap<ClientId, SyncSender<Message>>>,
    next: AtomicU64,
    stopped: AtomicBool,
    page: &'static str,
}

impl Shared {
    fn clients(&self) -> std::sync::MutexGuard<'_, HashMap<ClientId, SyncSender<Message>>> {
        profiling::scope!("lock wait: phone clients");
        self.clients.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Server {
    /// Listens on the Mac's Tailscale address; fails when Tailscale isn't connected.
    pub fn on_tailscale(port: u16, page: &'static str) -> io::Result<(Self, async_channel::Receiver<Event>)> {
        let interfaces = if_addrs::get_if_addrs()?;
        let ip = akyba_core::phone::tailscale_address(
            interfaces.iter().map(|interface| (interface.name.as_str(), interface.ip())),
        )
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Tailscale isn't connected on this Mac"))?;
        Self::start(SocketAddr::new(ip, port), page)
    }

    /// Listens on `address` and serves `page` as the web app. The receiver delivers what phones do.
    pub fn start(address: SocketAddr, page: &'static str) -> io::Result<(Self, async_channel::Receiver<Event>)> {
        let listener = TcpListener::bind(address)?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            clients: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            stopped: AtomicBool::new(false),
            page,
        });
        // Bounded: a phone sending faster than the app reads waits, and TCP slows it down.
        let (events, receiver) = async_channel::bounded(256);
        let accepting = Arc::clone(&shared);
        thread::Builder::new().name("akyba-phone".into()).spawn(move || {
            for stream in listener.incoming() {
                if accepting.stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (shared, events) = (Arc::clone(&accepting), events.clone());
                let _ =
                    thread::Builder::new().name("akyba-phone".into()).spawn(move || serve(stream, &shared, &events));
            }
        })?;
        Ok((Self { address, shared }, receiver))
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Sends text to a phone. False when it's gone, or was too far behind and has been let go.
    pub fn send_text(&self, client: ClientId, text: impl Into<String>) -> bool {
        self.send(client, Message::text(text.into()))
    }

    /// Sends bytes to a phone, as [`Server::send_text`].
    pub fn send_binary(&self, client: ClientId, bytes: impl Into<Vec<u8>>) -> bool {
        self.send(client, Message::binary(bytes.into()))
    }

    /// Ends a phone's connection.
    pub fn disconnect(&self, client: ClientId) {
        self.shared.clients().remove(&client);
    }

    #[profiling::function]
    fn send(&self, client: ClientId, message: Message) -> bool {
        let mut clients = self.shared.clients();
        let Some(queue) = clients.get(&client) else { return false };
        match queue.try_send(message) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                clients.remove(&client);
                false
            }
        }
    }

    /// Stops listening and lets every phone go. Done when dropped too; this is for when something
    /// else still holds the server for a moment (a terminal's watcher).
    pub fn stop(&self) {
        if self.shared.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        self.shared.clients().clear();
        // The accepting thread waits in accept(); a connection of our own wakes it to see it stopped.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(200));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Answers one connection: the web app, a WebSocket, or a 404.
fn serve(mut stream: TcpStream, shared: &Arc<Shared>, events: &async_channel::Sender<Event>) {
    let _ = stream.set_read_timeout(Some(HEAD_TIMEOUT));
    let Some((head, rest)) = read_head(&mut stream) else { return };
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut request = httparse::Request::new(&mut headers);
    if !matches!(request.parse(&head), Ok(httparse::Status::Complete(_))) {
        return respond(&mut stream, "400 Bad Request", "text/plain", "");
    }
    let header = |name: &str| {
        request
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .and_then(|header| std::str::from_utf8(header.value).ok())
    };
    let path = request.path.unwrap_or_default().split('?').next().unwrap_or_default();
    match (request.method, path) {
        (Some("GET"), "/") => respond(&mut stream, "200 OK", "text/plain; charset=utf-8", shared.page),
        (Some("GET"), "/socket") if header("upgrade").is_some_and(|value| value.eq_ignore_ascii_case("websocket")) => {
            let Some(key) = header("sec-websocket-key").map(str::to_owned) else {
                return respond(&mut stream, "400 Bad Request", "text/plain", "");
            };
            if shared.clients().len() >= MAX_CLIENTS {
                return respond(&mut stream, "503 Service Unavailable", "text/plain", "");
            }
            let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
            let reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if stream.write_all(reply.as_bytes()).is_ok() {
                connect(stream, rest, shared, events);
            }
        }
        _ => respond(&mut stream, "404 Not Found", "text/plain", ""),
    }
}

/// The request's head, up to its blank line, and whatever came after it.
#[profiling::function]
fn read_head(stream: &mut impl Read) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let read = stream.read(&mut chunk).ok().filter(|read| *read > 0)?;
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = buffer.split_off(end + 4);
            return Some((buffer, rest));
        }
        if buffer.len() > MAX_HEAD {
            return None;
        }
    }
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// Runs a phone's WebSocket until either side ends it: this thread reads, another writes.
fn connect(stream: TcpStream, rest: Vec<u8>, shared: &Arc<Shared>, events: &async_channel::Sender<Event>) {
    let _ = stream.set_read_timeout(None);
    // Typing should reach the phone as it happens, not when a packet fills.
    let _ = stream.set_nodelay(true);
    let Ok(writing) = stream.try_clone() else { return };
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    let client = shared.next.fetch_add(1, Ordering::Relaxed);
    let (queue, outgoing) = mpsc::sync_channel(QUEUE);
    shared.clients().insert(client, queue);
    if events.send_blocking(Event::Connected(client)).is_err() {
        shared.clients().remove(&client);
        return;
    }

    let _ = thread::Builder::new().name("akyba-phone-write".into()).spawn(move || {
        let mut socket = WebSocket::from_raw_socket(writing, Role::Server, Some(config));
        loop {
            let message = match outgoing.recv_timeout(PING_EVERY) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => Message::Ping(Vec::new().into()),
                // Let go: by the app, the server stopping, or the reader seeing the phone leave.
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if socket.send(message).is_err() {
                break;
            }
        }
        let _ = socket.close(None);
        let _ = socket.flush();
        let _ = socket.get_ref().shutdown(Shutdown::Both);
    });

    let mut socket = WebSocket::from_partially_read(ReadOnly(stream), rest, Role::Server, Some(config));
    loop {
        let event = match socket.read() {
            Ok(Message::Text(text)) => Event::Text(client, text.as_str().to_owned()),
            Ok(Message::Binary(bytes)) => Event::Binary(client, bytes.to_vec()),
            Ok(Message::Ping(data)) => {
                // Answered by the writer, which alone writes: the phone's heartbeat waits for it to
                // tell a connection that's gone quiet from one that's fine.
                if let Some(queue) = shared.clients().get(&client) {
                    let _ = queue.try_send(Message::Pong(data));
                }
                continue;
            }
            Ok(Message::Pong(_) | Message::Frame(_)) => continue,
            Ok(Message::Close(_)) | Err(_) => break,
        };
        if events.send_blocking(event).is_err() {
            break;
        }
    }
    // Dropping its queue ends the writer, which closes the connection.
    shared.clients().remove(&client);
    let _ = events.send_blocking(Event::Closed(client));
}

/// The reading side of a connection. Only the writer thread writes, so replies the WebSocket
/// library makes on its own while reading (to a ping, to a close) are dropped here rather than
/// written from two threads at once, which could interleave two frames on the wire. The reader
/// hands a ping's pong to the writer instead, and the writer closes properly.
struct ReadOnly<S>(S);

impl<S: Read> Read for ReadOnly<S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl<S> Write for ReadOnly<S> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The address phones open, for showing to the person.
pub fn url(address: SocketAddr) -> String {
    match address.ip() {
        IpAddr::V4(ip) => format!("http://{ip}:{}", address.port()),
        IpAddr::V6(ip) => format!("http://[{ip}]:{}", address.port()),
    }
}
