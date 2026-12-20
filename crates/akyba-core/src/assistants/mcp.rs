//! A small MCP client: JSON-RPC over a server's stdin and stdout, as the LSP client speaks to
//! language servers, and the reading of streamable HTTP's answers for the app's HTTP side. One
//! connection per server is shared by every assistant and by the fetcher ([`Pool`]), started on
//! first use and stopped after it sits idle.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio as Piped};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::catalogue::{Server, Transport};
use super::policy::Tool;

/// The protocol version Akyba asks for; servers answer with the one they speak.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// How long a call may take.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// How long an unused connection stays open.
pub const IDLE: Duration = Duration::from_mins(10);

/// A connection to one server, over whatever carries it.
pub trait Connection: Send {
    /// Sends a request and waits for its answer's `result`.
    ///
    /// # Errors
    /// The server's error, or why it couldn't be asked, in words.
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String>;

    /// Sends a notification, which has no answer.
    fn notify(&mut self, method: &str, params: Value);
}

/// What Akyba says as it starts a session with a server.
#[must_use]
pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {"name": "akyba", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// Starts the session: `initialize`, then `notifications/initialized`.
///
/// # Errors
/// When the server doesn't answer.
pub fn initialize(connection: &mut dyn Connection) -> Result<Value, String> {
    let answer = connection.request("initialize", initialize_params(), Duration::from_secs(30))?;
    connection.notify("notifications/initialized", json!({}));
    Ok(answer)
}

/// Every tool the server lists, page by page.
///
/// # Errors
/// When the server doesn't answer.
pub fn list_tools(connection: &mut dyn Connection) -> Result<Vec<Tool>, String> {
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    // A server that hands back its cursor forever stops after a hundred pages.
    for _ in 0..100 {
        let params = cursor.as_ref().map_or_else(|| json!({}), |cursor| json!({"cursor": cursor}));
        let page = connection.request("tools/list", params, Duration::from_secs(30))?;
        tools.extend(page.get("tools").and_then(Value::as_array).into_iter().flatten().filter_map(Tool::from_listing));
        cursor = page.get("nextCursor").and_then(Value::as_str).filter(|next| !next.is_empty()).map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(tools)
}

/// Calls one tool and answers its result as the server gave it.
///
/// # Errors
/// When the server doesn't answer, or answers with a protocol error.
pub fn call_tool(connection: &mut dyn Connection, tool: &str, arguments: &Value) -> Result<Value, String> {
    connection.request("tools/call", json!({"name": tool, "arguments": arguments}), CALL_TIMEOUT)
}

/// The text of a tool's result, for the thread and the log.
#[must_use]
pub fn result_text(result: &Value) -> String {
    let texts: Vec<&str> = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|block| block.get("text")?.as_str())
        .collect();
    if texts.is_empty() {
        result.get("structuredContent").map(Value::to_string).unwrap_or_default()
    } else {
        texts.join("\n")
    }
}

/// Whether a tool's result says the call failed.
#[must_use]
pub fn is_error(result: &Value) -> bool {
    result.get("isError").and_then(Value::as_bool) == Some(true)
}

/// The answer to request `id` among the messages a server sent, as a result or an error in words.
fn answer_of(message: &Value, id: u64) -> Option<Result<Value, String>> {
    if message.get("id").and_then(Value::as_u64) != Some(id) || message.get("method").is_some() {
        return None;
    }
    Some(match message.get("error") {
        Some(error) => Err(error.get("message").and_then(Value::as_str).unwrap_or("The server refused.").to_owned()),
        None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
    })
}

/// A server started as a program, spoken to over its stdin and stdout.
pub struct StdioConnection {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    next: u64,
}

impl StdioConnection {
    /// Starts `command` with `args`, its own environment `env` and the login `PATH`, and
    /// initialises it.
    ///
    /// # Errors
    /// When it can't be started or doesn't answer.
    pub fn start(command: &str, args: &[String], env: &[(String, String)], path_env: &str) -> Result<Self, String> {
        let mut child = Command::new(command)
            .args(args)
            .env("PATH", path_env)
            .envs(env.iter().map(|(name, value)| (name, value)))
            .stdin(Piped::piped())
            .stdout(Piped::piped())
            .stderr(Piped::null())
            .spawn()
            .map_err(|error| format!("{command} didn't start: {error}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (sender, messages) = channel();
        std::thread::Builder::new()
            .name("akyba-mcp-client".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if let Ok(message) = serde_json::from_str::<Value>(&line)
                        && sender.send(message).is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        let mut connection = Self { child, stdin, messages, next: 1 };
        initialize(&mut connection)?;
        Ok(connection)
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{message}")
            .and_then(|()| self.stdin.flush())
            .map_err(|_| "The server has stopped.".to_owned())
    }
}

impl Connection for StdioConnection {
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let message = match self.messages.recv_timeout(left) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return Err(format!("The server didn't answer {method} in time.")),
                Err(RecvTimeoutError::Disconnected) => return Err("The server has stopped.".to_owned()),
            };
            if let Some(answer) = answer_of(&message, id) {
                return answer;
            }
            // A request of the server's own (sampling, roots): Akyba offers none.
            if let (Some(asked), Some(_)) = (message.get("id").cloned(), message.get("method")) {
                let refusal = json!({"jsonrpc": "2.0", "id": asked, "error": {"code": -32601, "message": "Akyba doesn't offer that."}});
                self.send(&refusal)?;
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let _ = self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }
}

impl Drop for StdioConnection {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The JSON-RPC messages in a streamable HTTP answer: one JSON body, or server-sent events whose
/// `data` lines are messages.
#[must_use]
pub fn http_messages(content_type: &str, body: &str) -> Vec<Value> {
    if !content_type.contains("text/event-stream") {
        return match serde_json::from_str::<Value>(body) {
            Ok(Value::Array(messages)) => messages,
            Ok(message) => vec![message],
            Err(_) => Vec::new(),
        };
    }
    let mut messages = Vec::new();
    let mut data = String::new();
    for line in body.lines().chain(std::iter::once("")) {
        if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        } else if line.is_empty() && !data.is_empty() {
            if let Ok(message) = serde_json::from_str(&data) {
                messages.push(message);
            }
            data.clear();
        }
    }
    messages
}

/// The answer to request `id` among a streamable HTTP answer's messages.
///
/// # Errors
/// The server's error in words, or that it didn't answer.
pub fn http_answer(messages: &[Value], id: u64) -> Result<Value, String> {
    messages
        .iter()
        .find_map(|message| answer_of(message, id))
        .unwrap_or_else(|| Err("The server didn't answer.".to_owned()))
}

/// What reaches the servers: where the gateway's calls and the fetcher's go.
pub trait Upstream: Send + Sync {
    /// A server's tools.
    ///
    /// # Errors
    /// When it can't be reached.
    fn tools(&self, server: &str) -> Result<Vec<Tool>, String>;

    /// Calls a server's tool.
    ///
    /// # Errors
    /// When it can't be reached or answers with a protocol error.
    fn call(&self, server: &str, tool: &str, arguments: Value) -> Result<Value, String>;
}

/// Opens a connection to a server.
pub type Connect = Box<dyn Fn(&Server) -> Result<Box<dyn Connection>, String> + Send + Sync>;

struct Open {
    connection: Arc<Mutex<Box<dyn Connection>>>,
    used: Instant,
    tools: Option<Vec<Tool>>,
}

/// One open connection per server, shared, opened on first use and closed when idle.
pub struct Pool {
    servers: Mutex<Vec<Server>>,
    open: Mutex<HashMap<String, Open>>,
    connect: Connect,
}

impl Pool {
    #[must_use]
    pub fn new(servers: Vec<Server>, connect: Connect) -> Self {
        Self { servers: Mutex::new(servers), open: Mutex::new(HashMap::new()), connect }
    }

    /// The servers it knows, replaced as the catalogue is read again; connections to servers that
    /// changed or went are closed.
    pub fn set_servers(&self, servers: Vec<Server>) {
        let mut known = self.servers.lock().expect("the pool's servers aren't poisoned");
        let mut open = self.open.lock().expect("the pool isn't poisoned");
        open.retain(|name, _| {
            let before = known.iter().find(|server| &server.name == name);
            let after = servers.iter().find(|server| &server.name == name);
            before.is_some() && before == after
        });
        *known = servers;
    }

    /// Closes the connections unused since `IDLE` before `now`.
    pub fn close_idle(&self, now: Instant) {
        self.open.lock().expect("the pool isn't poisoned").retain(|_, open| now.duration_since(open.used) < IDLE);
    }

    fn connection(&self, server: &str) -> Result<Arc<Mutex<Box<dyn Connection>>>, String> {
        let mut open = self.open.lock().expect("the pool isn't poisoned");
        if let Some(found) = open.get_mut(server) {
            found.used = Instant::now();
            return Ok(found.connection.clone());
        }
        let known = self
            .servers
            .lock()
            .expect("the pool's servers aren't poisoned")
            .iter()
            .find(|known| known.name == server)
            .cloned();
        let known = known.ok_or_else(|| format!("There's no server {server} in Akyba's connections."))?;
        let connection = Arc::new(Mutex::new((self.connect)(&known)?));
        open.insert(server.to_owned(), Open { connection: connection.clone(), used: Instant::now(), tools: None });
        Ok(connection)
    }

    /// Forgets a connection that failed, so the next use opens a new one.
    fn drop_connection(&self, server: &str) {
        self.open.lock().expect("the pool isn't poisoned").remove(server);
    }
}

impl Upstream for Pool {
    fn tools(&self, server: &str) -> Result<Vec<Tool>, String> {
        if let Some(tools) =
            self.open.lock().expect("the pool isn't poisoned").get(server).and_then(|open| open.tools.clone())
        {
            return Ok(tools);
        }
        let connection = self.connection(server)?;
        let listed = list_tools(connection.lock().expect("a connection isn't poisoned").as_mut());
        match listed {
            Ok(tools) => {
                if let Some(open) = self.open.lock().expect("the pool isn't poisoned").get_mut(server) {
                    open.tools = Some(tools.clone());
                }
                Ok(tools)
            }
            Err(error) => {
                self.drop_connection(server);
                Err(error)
            }
        }
    }

    fn call(&self, server: &str, tool: &str, arguments: Value) -> Result<Value, String> {
        let connection = self.connection(server)?;
        let answer = call_tool(connection.lock().expect("a connection isn't poisoned").as_mut(), tool, &arguments);
        if answer.is_err() {
            self.drop_connection(server);
        }
        answer
    }
}

/// Opens a stdio server from the catalogue; an HTTP one needs the app's network side.
///
/// # Errors
/// When it can't be started, or isn't a stdio server.
pub fn connect_stdio(server: &Server, path_env: &str) -> Result<Box<dyn Connection>, String> {
    match &server.transport {
        Transport::Stdio { command, args } => {
            Ok(Box::new(StdioConnection::start(command, args, &server.env, path_env)?))
        }
        Transport::Http { .. } => Err(format!("{} is reached over the network.", server.name)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up inbox server in a few lines of shell: it answers `initialize`, lists two tools,
    /// and answers every call with the same two mails.
    pub(crate) fn fake_inbox(dir: &std::path::Path) -> std::path::PathBuf {
        let script = dir.join("fake-inbox.sh");
        let body = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  [ -z "$id" ] && continue
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake-inbox","version":"1"}}' ;;
    *'"tools/list"'*) result='{"tools":[{"name":"list_messages","description":"New mail","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}},{"name":"send_reply","description":"Sends a reply","inputSchema":{"type":"object"}}]}' ;;
    *'"send_reply"'*) printf '%s\n' "$line" >> "$(dirname "$0")/sent.jsonl"; result='{"content":[{"type":"text","text":"Sent."}]}' ;;
    *'"tools/call"'*) result='{"content":[{"type":"text","text":"[{\"id\":\"m1\",\"from\":\"sam@example.com\",\"subject\":\"ABC-123 is down in acme-web\"},{\"id\":\"m2\",\"subject\":\"Weekly newsletter\"}]"}]}' ;;
    *) result='{}' ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;
        std::fs::write(&script, body).expect("the script");
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        script
    }

    #[test]
    fn speaks_to_a_stdio_server_and_reads_its_tools_and_answers() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = fake_inbox(dir.path());
        let mut connection =
            StdioConnection::start(&script.to_string_lossy(), &[], &[], "/usr/bin:/bin").expect("started");
        let tools = list_tools(&mut connection).expect("listed");
        assert_eq!(
            tools.iter().map(|tool| (tool.name.as_str(), tool.read_only)).collect::<Vec<_>>(),
            [("list_messages", Some(true)), ("send_reply", None)]
        );
        let mail = call_tool(&mut connection, "list_messages", &json!({})).expect("called");
        assert!(result_text(&mail).contains("ABC-123"));
        assert!(!is_error(&mail));
        assert!(StdioConnection::start("/no/such/server", &[], &[], "/usr/bin:/bin").is_err());
    }

    #[test]
    fn reads_streamable_http_answers_as_json_or_events() {
        let events = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":4,\ndata: \"result\":{\"tools\":[]}}\n\n";
        let messages = http_messages("text/event-stream; charset=utf-8", events);
        assert_eq!(messages.len(), 2);
        assert_eq!(http_answer(&messages, 4), Ok(json!({"tools": []})));
        let error = http_messages(
            "application/json",
            r#"{"jsonrpc":"2.0","id":5,"error":{"code":-32602,"message":"Unknown tool"}}"#,
        );
        assert_eq!(http_answer(&error, 5), Err("Unknown tool".to_owned()));
        assert!(http_answer(&error, 6).is_err());
    }
}
