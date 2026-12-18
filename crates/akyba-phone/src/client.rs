//! The other end of the server: this Mac's Akyba linking to another Mac's (Machines). It opens
//! the same WebSocket a phone does and speaks the same protocol; what it says and hears is the
//! app's business, as on the server.
//!
//! Plain threads, as the server: one reading, one writing, so a slow pane never holds up the link.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::thread;
use std::time::Duration;

use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use super::{HEAD_TIMEOUT, MAX_MESSAGE, PING_EVERY, QUEUE, ReadOnly, read_head};

/// A connection the link runs over: TCP to loopback in tests and spikes, the tailnet otherwise
/// (Akyba's own Tailscale node hands back a Unix socket).
pub trait Stream: Read + Write + Send + 'static {
    /// A second handle on the same connection, for the other thread.
    fn handle(&self) -> io::Result<Box<dyn Stream>>;
    fn set_timeout(&self, timeout: Option<Duration>) -> io::Result<()>;
    /// Ends the connection both ways, which wakes a thread waiting to read.
    fn close(&self);
}

impl Stream for TcpStream {
    fn handle(&self) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(self.try_clone()?))
    }

    fn set_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)
    }

    fn close(&self) {
        let _ = self.shutdown(Shutdown::Both);
    }
}

impl Stream for UnixStream {
    fn handle(&self) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(self.try_clone()?))
    }

    fn set_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)
    }

    fn close(&self) {
        let _ = self.shutdown(Shutdown::Both);
    }
}

impl Stream for Box<dyn Stream> {
    fn handle(&self) -> io::Result<Box<dyn Stream>> {
        (**self).handle()
    }

    fn set_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        (**self).set_timeout(timeout)
    }

    fn close(&self) {
        (**self).close();
    }
}

/// Whether Akyba answers at the other end of `stream`: the line it gives anyone at `/`, which says
/// nothing about the Mac. Blocks until it answers, or for as long as a request may take.
pub fn is_akyba(stream: impl Stream, host: &str) -> bool {
    let mut stream: Box<dyn Stream> = Box::new(stream);
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if stream.set_timeout(Some(HEAD_TIMEOUT)).is_err() || stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let Some((head, mut body)) = read_head(&mut stream) else { return false };
    let _ = stream.take(super::GREETING.len() as u64).read_to_end(&mut body);
    head.starts_with(b"HTTP/1.1 200 ") && body.starts_with(super::GREETING.as_bytes())
}

/// What the other Mac sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Text(String),
    Binary(Vec<u8>),
    /// The link ended: the other Mac went away, or the connection broke.
    Closed,
}

/// A running link; it ends, and the connection closes, when dropped.
pub struct Link {
    queue: SyncSender<Message>,
    stream: Box<dyn Stream>,
}

impl Link {
    /// Opens the WebSocket at `/socket` over `stream`, naming `host` as the address asked for.
    /// The receiver delivers what the other Mac sends, and [`Incoming::Closed`] last.
    pub fn open(stream: impl Stream, host: &str) -> io::Result<(Self, async_channel::Receiver<Incoming>)> {
        let mut stream: Box<dyn Stream> = Box::new(stream);
        stream.set_timeout(Some(HEAD_TIMEOUT))?;
        let key = tungstenite::handshake::client::generate_key();
        let request = format!(
            "GET /socket HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(request.as_bytes())?;
        let refused = || io::Error::new(io::ErrorKind::ConnectionRefused, "the other Mac didn't open the link");
        let (head, rest) = read_head(&mut stream).ok_or_else(refused)?;
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut response = httparse::Response::new(&mut headers);
        if !matches!(response.parse(&head), Ok(httparse::Status::Complete(_))) || response.code != Some(101) {
            return Err(refused());
        }
        let accept = response
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case("sec-websocket-accept"))
            .map(|header| header.value);
        if accept != Some(tungstenite::handshake::derive_accept_key(key.as_bytes()).as_bytes()) {
            return Err(refused());
        }
        stream.set_timeout(None)?;
        let writing = stream.handle()?;
        let reading = stream.handle()?;
        let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
        let (queue, outgoing) = mpsc::sync_channel(QUEUE);
        let answering = queue.clone();
        let (events, receiver) = async_channel::bounded(256);

        thread::Builder::new().name("akyba-link-write".into()).spawn(move || {
            let mut socket = WebSocket::from_raw_socket(writing, Role::Client, Some(config));
            loop {
                let message = match outgoing.recv_timeout(PING_EVERY) {
                    Ok(message) => message,
                    // Keeps the connection known to be alive, and finds out when it isn't.
                    Err(RecvTimeoutError::Timeout) => Message::Ping(Vec::new().into()),
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if socket.send(message).is_err() {
                    break;
                }
            }
            let _ = socket.close(None);
            let _ = socket.flush();
            socket.get_ref().close();
        })?;

        thread::Builder::new().name("akyba-link-read".into()).spawn(move || {
            let mut socket = WebSocket::from_partially_read(ReadOnly(reading), rest, Role::Client, Some(config));
            loop {
                let incoming = match socket.read() {
                    Ok(Message::Text(text)) => Incoming::Text(text.as_str().to_owned()),
                    Ok(Message::Binary(bytes)) => Incoming::Binary(bytes.to_vec()),
                    Ok(Message::Ping(data)) => {
                        // The writer answers it, as the server does for a phone.
                        let _ = answering.try_send(Message::Pong(data));
                        continue;
                    }
                    Ok(Message::Pong(_) | Message::Frame(_)) => continue,
                    Ok(Message::Close(_)) | Err(_) => break,
                };
                if events.send_blocking(incoming).is_err() {
                    break;
                }
            }
            socket.get_ref().0.close();
            let _ = events.send_blocking(Incoming::Closed);
        })?;

        Ok((Self { queue, stream }, receiver))
    }

    /// Sends text to the other Mac. False once the link is gone, or so far behind it was cut.
    pub fn send_text(&self, text: impl Into<String>) -> bool {
        self.send(Message::text(text.into()))
    }

    /// Sends bytes to the other Mac, as [`Link::send_text`].
    pub fn send_binary(&self, bytes: impl Into<Vec<u8>>) -> bool {
        self.send(Message::binary(bytes.into()))
    }

    fn send(&self, message: Message) -> bool {
        match self.queue.try_send(message) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.stream.close();
                false
            }
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The writer ends with its queue; closing wakes the reader, which says Closed.
        self.stream.close();
    }
}
