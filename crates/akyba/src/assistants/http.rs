//! Servers in an agent's setup reached over the network: MCP's streamable HTTP, with the headers the
//! setup gives. One that wants a sign-in is left to its agent. Everything here blocks; callers run it
//! off the main thread.

use std::io::{BufRead as _, BufReader, Read as _};
use std::time::Duration;

use akyba_core::assistants::catalogue::{Server, Transport};
use akyba_core::assistants::mcp::{self, Connection};
use serde_json::{Value, json};

/// The most of one answer that's read.
const MOST_ANSWER: u64 = 16 * 1024 * 1024;

fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// A session with a server over streamable HTTP.
pub struct HttpConnection {
    agent: ureq::Agent,
    server: Server,
    url: String,
    session: Option<String>,
    next: u64,
}

impl HttpConnection {
    /// Opens a session with `server`, with the headers in its agent's setup.
    ///
    /// # Errors
    /// When it can't be reached, needs a sign-in, or doesn't answer.
    pub fn open(server: &Server) -> Result<Self, String> {
        let Transport::Http { url } = &server.transport else {
            return Err(format!("{} isn't reached over the network.", server.name));
        };
        let mut connection =
            Self { agent: agent(mcp::CALL_TIMEOUT), url: url.clone(), server: server.clone(), session: None, next: 1 };
        mcp::initialize(&mut connection)?;
        Ok(connection)
    }

    /// Posts a message; its status, and the messages that came back, read until the answer to `id`
    /// is among them: a server may hold its stream open after it.
    fn post(&mut self, message: &Value, id: Option<u64>, timeout: Duration) -> Result<(u16, Vec<Value>), String> {
        let mut request = self
            .agent
            .post(&self.url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", mcp::PROTOCOL_VERSION);
        for (name, value) in &self.server.headers {
            request = request.header(name, value);
        }
        if let Some(session) = &self.session {
            request = request.header("Mcp-Session-Id", session);
        }
        let mut response =
            request.send(message.to_string()).map_err(|error| format!("Couldn't reach {}: {error}", self.url))?;
        let header = |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
        if let Some(session) = header("mcp-session-id") {
            self.session = Some(session);
        }
        let content_type = header("content-type").unwrap_or_default();
        let status = response.status().as_u16();
        let mut body = BufReader::new(response.body_mut().as_reader().take(MOST_ANSWER));
        if !content_type.contains("text/event-stream") {
            let mut text = String::new();
            body.read_to_string(&mut text).map_err(|error| error.to_string())?;
            return Ok((status, mcp::http_messages(&content_type, &text)));
        }
        let (mut messages, mut event) = (Vec::new(), String::new());
        loop {
            let mut line = String::new();
            let read = body.read_line(&mut line).map_err(|error| error.to_string())?;
            event.push_str(&line);
            if read == 0 || line.trim().is_empty() {
                messages.extend(mcp::http_messages(&content_type, &event));
                event.clear();
                let answered = id.is_none_or(|id| {
                    messages.iter().any(|message: &Value| {
                        message.get("id").and_then(Value::as_u64) == Some(id) && message.get("method").is_none()
                    })
                });
                if read == 0 || answered {
                    return Ok((status, messages));
                }
            }
        }
    }
}

impl Connection for HttpConnection {
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let (status, messages) = self.post(&message, Some(id), timeout)?;
        match status {
            401 | 403 => Err(format!("{} {}.", self.server.name, mcp::WANTS_SIGN_IN)),
            200..=299 => mcp::http_answer(&messages, id),
            _ => Err(format!("{} answered {status}.", self.server.name)),
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let _ = self.post(&message, None, Duration::from_secs(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::time::Instant;

    /// A made-up server on `::1` that takes `Bearer token-1` and leaves its streams open after its answer.
    fn fake() -> String {
        let listener = TcpListener::bind("[::1]:0").expect("a port");
        let url = format!("http://[::1]:{}/mcp", listener.local_addr().expect("its address").port());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || serve(stream));
            }
        });
        url
    }

    fn serve(mut stream: std::net::TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().expect("a copy"));
        let (mut length, mut signed) = (0, false);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').unwrap_or_default();
            match name.to_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "authorization" => signed = value.trim() == "Bearer token-1",
                _ => {}
            }
        }
        let mut body = vec![0; length];
        let _ = reader.read_exact(&mut body);
        if !signed {
            let _ = write!(stream, "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
        let message: Value = serde_json::from_slice(&body).unwrap_or_default();
        let result = match message["method"].as_str() {
            Some("tools/list") => json!({"tools": [{"name": "list_messages"}]}),
            _ => json!({}),
        };
        let answer = json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {answer}\n\n"
        );
        std::thread::sleep(Duration::from_secs(20));
    }

    #[test]
    fn a_header_in_the_setup_opens_a_server_and_one_that_wants_a_sign_in_says_so() {
        let mut server = Server::new("mail", Transport::Http { url: fake() }, "Antigravity");
        assert!(HttpConnection::open(&server).is_err_and(|why| why.contains(mcp::WANTS_SIGN_IN)));
        server.headers = vec![("Authorization".to_owned(), "Bearer token-1".to_owned())];
        let began = Instant::now();
        let mut connection = HttpConnection::open(&server).expect("open");
        assert_eq!(mcp::list_tools(&mut connection).expect("tools").len(), 1);
        assert!(began.elapsed() < Duration::from_secs(10), "it doesn't wait for the stream to close");
    }
}
