//! Servers reached over the network: MCP's streamable HTTP, and its sign-in. What they sign in with
//! is in the vault (`connections.rs`). Everything here blocks; callers run it off the main thread.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use akyba_core::assistants::catalogue::{Server, Transport};
use akyba_core::assistants::connections::Vault;
use akyba_core::assistants::mcp::{self, Connection};
use akyba_core::assistants::oauth::{self, Client, Endpoints, Pkce, Token};
use serde_json::{Value, json};

/// How long the person has to finish signing in in their browser.
const SIGN_IN_TIME: Duration = Duration::from_mins(5);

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

fn now() -> i64 {
    crate::git::worktrees_view::now()
}

/// Trades a server's refresh token for a new token and keeps it.
fn refresh(server: &Server, url: &str, vault: &Vault) -> Option<String> {
    let token = vault.load(server).token?;
    let body = oauth::refresh_form(token.refresh.as_deref()?, &token.client, url);
    let answer = post_form(&token.token_endpoint, &body).ok()?;
    let mut renewed = Token::from_answer(&answer, &token.client, &token.token_endpoint, now())?;
    // A server that gives no new refresh token means the old one to go on.
    renewed.refresh = renewed.refresh.or(token.refresh);
    let access = renewed.access.clone();
    let _ = vault.change(server, |secrets| secrets.token = Some(renewed));
    Some(access)
}

/// A server's token, refreshed first when it's about to end.
fn fresh_token(server: &Server, url: &str, vault: &Vault) -> Option<String> {
    let token = vault.load(server).token?;
    if token.is_stale(now()) { refresh(server, url, vault) } else { Some(token.access) }
}

fn post_form(url: &str, body: &str) -> Result<Value, String> {
    let mut response = agent(Duration::from_secs(30))
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .send(body)
        .map_err(|error| format!("Couldn't reach {url}: {error}"))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|error| error.to_string())?;
    let answer: Value = serde_json::from_str(&text).map_err(|_| format!("{url} answered {status} without JSON."))?;
    if (200..300).contains(&status) {
        Ok(answer)
    } else {
        Err(answer
            .get("error_description")
            .or_else(|| answer.get("error"))
            .map_or_else(|| format!("{url} answered {status}."), Value::to_string))
    }
}

fn get_json(url: &str) -> Option<Value> {
    let mut response = agent(Duration::from_secs(15)).get(url).header("Accept", "application/json").call().ok()?;
    if !(200..300).contains(&response.status().as_u16()) {
        return None;
    }
    serde_json::from_str(&response.body_mut().read_to_string().ok()?).ok()
}

/// A session with a server over streamable HTTP.
pub struct HttpConnection {
    agent: ureq::Agent,
    server: Server,
    url: String,
    vault: Vault,
    token: Option<String>,
    session: Option<String>,
    next: u64,
}

impl HttpConnection {
    /// Opens a session with `server`, signed in with its saved token when it has one.
    ///
    /// # Errors
    /// When it can't be reached, needs a sign-in, or doesn't answer.
    pub fn open(server: &Server, vault: &Vault) -> Result<Self, String> {
        let Transport::Http { url } = &server.transport else {
            return Err(format!("{} isn't reached over the network.", server.name));
        };
        let mut connection = Self {
            agent: agent(mcp::CALL_TIMEOUT),
            url: url.clone(),
            token: fresh_token(server, url, vault),
            server: server.clone(),
            vault: vault.clone(),
            session: None,
            next: 1,
        };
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
            if self.token.is_none() || !name.eq_ignore_ascii_case("authorization") {
                request = request.header(name, value);
            }
        }
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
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
        let (mut status, mut messages) = self.post(&message, Some(id), timeout)?;
        if status == 401
            && self.token.is_some()
            && let Some(token) = refresh(&self.server, &self.url, &self.vault)
        {
            // The token ended before it said it would. A refused request did nothing, so it's
            // asked again.
            self.token = Some(token);
            (status, messages) = self.post(&message, Some(id), timeout)?;
        }
        match status {
            401 | 403 => Err(format!("{} wants you to sign in to it in Akyba.", self.server.name)),
            200..=299 => mcp::http_answer(&messages, id),
            _ => Err(format!("{} answered {status}.", self.server.name)),
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let _ = self.post(&message, None, Duration::from_secs(30));
    }
}

/// Opens a page in the person's browser.
pub fn open_in_browser(page: &str) {
    let _ = std::process::Command::new("open").arg(page).spawn();
}

/// Signs in to a server with MCP's OAuth: finds its authorisation server, registers Akyba as a
/// client (or uses the one made for it by hand), has `open` show the sign-in page, takes the code
/// back on a loopback address and keeps the token. Blocks until the person is done, or for five
/// minutes.
///
/// # Errors
/// What stopped it, in words for the person.
pub fn sign_in(server: &Server, vault: &Vault, open: impl FnOnce(&str)) -> Result<(), String> {
    let Transport::Http { url } = &server.transport else {
        return Err("Only a server on the network signs in.".to_owned());
    };
    if !oauth::is_safe(url) {
        return Err("Akyba signs in only over https.".to_owned());
    }
    // Its 401 names where its metadata is, when it says.
    let probe = agent(Duration::from_secs(15))
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .send(
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": mcp::initialize_params()}).to_string(),
        );
    let challenge = probe.ok().and_then(|response| {
        response.headers().get("www-authenticate").and_then(|value| value.to_str().ok()).map(str::to_owned)
    });
    let metadata = oauth::resource_metadata_url(challenge.as_deref(), url);
    let resource = Some(metadata).filter(|url| oauth::is_safe(url)).and_then(|url| get_json(&url));
    let issuer = resource.as_ref().and_then(oauth::authorization_server).unwrap_or_else(|| {
        let start = url.find("://").map_or(0, |at| at + 3);
        url[..start + url[start..].find('/').unwrap_or(url.len() - start)].to_owned()
    });
    let endpoints = oauth::server_metadata_urls(&issuer)
        .iter()
        .filter(|candidate| oauth::is_safe(candidate))
        .find_map(|candidate| get_json(candidate).as_ref().and_then(Endpoints::from_metadata))
        .ok_or("The server doesn't say where to sign in.")?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let client = match (vault.load(server).client, endpoints.register.as_deref()) {
        (Some(client), _) => client,
        (None, Some(register)) => registered(register, &redirect)?,
        (None, None) => {
            return Err(format!(
                "{} doesn't let apps register themselves: make a client for Akyba in its console and add it here first.",
                server.name
            ));
        }
    };
    let pkce = Pkce::new();
    let state = oauth::new_state();
    let scopes = oauth::scopes(&server.scopes, challenge.as_deref(), resource.as_ref());
    open(&oauth::authorize_url(&endpoints, &client.id, &redirect, &pkce, &state, (url, &scopes)));
    let code = wait_for_code(&listener, &state)?;
    let answer = post_form(&endpoints.token, &oauth::token_form(&code, &pkce, &client, &redirect, url))?;
    let token =
        Token::from_answer(&answer, &client, &endpoints.token, now()).ok_or("The server didn't give a token.")?;
    vault
        .change(server, |secrets| secrets.token = Some(token))
        .map_err(|error| format!("Akyba couldn't save the sign-in: {error}"))
}

/// Registers Akyba with an authorisation server.
fn registered(register: &str, redirect: &str) -> Result<Client, String> {
    let mut response = agent(Duration::from_secs(15))
        .post(register)
        .header("Content-Type", "application/json")
        .send(oauth::registration(redirect).to_string())
        .map_err(|error| error.to_string())?;
    let text = response.body_mut().read_to_string().map_err(|error| error.to_string())?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .as_ref()
        .and_then(Client::from_registration)
        .ok_or_else(|| "The server didn't register Akyba.".to_owned())
}

/// Waits for the browser to come back with the code.
fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|error| error.to_string())?;
    let deadline = Instant::now() + SIGN_IN_TIME;
    while Instant::now() < deadline {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let mut line = String::new();
        let _ = BufReader::new(&stream).read_line(&mut line);
        // A browser asks for its icon too; only the callback counts.
        if !line.contains("/callback") {
            continue;
        }
        let answer = oauth::callback(&line, state);
        let words = if answer.is_ok() {
            "Signed in. You can close this tab and go back to Akyba."
        } else {
            "The sign-in didn't work. Go back to Akyba to try again."
        };
        let page = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}",
            words.len()
        );
        let mut stream = stream;
        let _ = stream.write_all(page.as_bytes());
        return answer;
    }
    Err("The sign-in took too long.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A made-up server that wants a sign-in: its MCP address, its metadata, registration and
    /// tokens, all on `::1`. `good` is the token it takes; `asked`, every request's path and body.
    struct Fake {
        url: String,
        good: Arc<Mutex<String>>,
        asked: Arc<Mutex<Vec<(String, String)>>>,
    }

    fn fake(registers: bool) -> Fake {
        let listener = TcpListener::bind("[::1]:0").expect("a port");
        let origin = format!("http://[::1]:{}", listener.local_addr().expect("its address").port());
        let good = Arc::new(Mutex::new("token-1".to_owned()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let fake = Fake { url: format!("{origin}/mcp"), good: good.clone(), asked: asked.clone() };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (origin, good, asked) = (origin.clone(), good.clone(), asked.clone());
                std::thread::spawn(move || serve(stream, &origin, registers, &good, &asked));
            }
        });
        fake
    }

    fn serve(
        mut stream: std::net::TcpStream,
        origin: &str,
        registers: bool,
        good: &Mutex<String>,
        asked: &Mutex<Vec<(String, String)>>,
    ) {
        let mut reader = BufReader::new(stream.try_clone().expect("a copy"));
        let (mut first, mut length, mut token) = (String::new(), 0, String::new());
        let _ = reader.read_line(&mut first);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').unwrap_or_default();
            match name.to_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "authorization" => token = value.trim().trim_start_matches("Bearer ").to_owned(),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        let _ = reader.read_exact(&mut body);
        let body = String::from_utf8_lossy(&body).into_owned();
        let path = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        asked.lock().expect("asked").push((path.clone(), body.clone()));
        let json = |value: Value| ("200 OK", "application/json", value.to_string());
        let (status, kind, answer) = match path.as_str() {
            "/.well-known/oauth-protected-resource/mcp" => {
                json(json!({"authorization_servers": [origin], "scopes_supported": ["mail.read"]}))
            }
            "/.well-known/oauth-authorization-server" => {
                let mut metadata = json!({"authorization_endpoint": format!("{origin}/authorize"), "token_endpoint": format!("{origin}/token")});
                if registers {
                    metadata["registration_endpoint"] = json!(format!("{origin}/register"));
                }
                json(metadata)
            }
            "/register" => json(json!({"client_id": "akyba-1"})),
            "/token" => {
                let given = if body.contains("grant_type=refresh_token") { "token-2" } else { "token-1" };
                given.clone_into(&mut good.lock().expect("good"));
                json(json!({"access_token": given, "refresh_token": "refresh-1", "expires_in": 3600}))
            }
            "/mcp" if token != *good.lock().expect("good") => ("401 Unauthorized", "text/plain", String::new()),
            "/mcp" => {
                let message: Value = serde_json::from_str(&body).unwrap_or_default();
                let result = match message["method"].as_str() {
                    Some("tools/list") => json!({"tools": [{"name": "list_messages"}]}),
                    _ => json!({}),
                };
                let answer = json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
                ("200 OK", "text/event-stream", format!("data: {answer}\n\n"))
            }
            _ => ("404 Not Found", "text/plain", String::new()),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nConnection: close\r\n");
        if kind == "text/event-stream" {
            // A stream it leaves open after its answer.
            let _ = write!(stream, "\r\n{answer}");
            std::thread::sleep(Duration::from_secs(20));
        } else {
            let _ = write!(stream, "Content-Length: {}\r\n\r\n{answer}", answer.len());
        }
    }

    /// The person signing in, without a browser: goes straight back to Akyba with a code.
    fn approve(page: &str) {
        let value = |name: &str| {
            let (_, rest) = page.split_once(&format!("{name}=")).expect("in the page's address");
            oauth::decode(rest.split('&').next().unwrap_or_default())
        };
        let (back, state) = (value("redirect_uri"), value("state"));
        std::thread::spawn(move || {
            let _ = agent(Duration::from_secs(5)).get(format!("{back}?code=code-1&state={state}")).call();
        });
    }

    #[test]
    fn signs_in_lists_tools_over_an_open_stream_and_renews_a_token_that_ended() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (fake, vault) = (fake(true), Vault::of(dir.path()));
        let server = Server::new("mail", Transport::Http { url: fake.url.clone() }, "Akyba");
        assert!(HttpConnection::open(&server, &vault).is_err_and(|why| why.contains("sign in")));

        let mut page = String::new();
        sign_in(&server, &vault, |address| {
            address.clone_into(&mut page);
            approve(address);
        })
        .expect("signed in");
        assert!(page.contains("scope=mail.read") && page.contains("client_id=akyba-1"), "{page}");
        let began = Instant::now();
        let mut connection = HttpConnection::open(&server, &vault).expect("open");
        assert_eq!(mcp::list_tools(&mut connection).expect("tools").len(), 1);
        assert!(began.elapsed() < Duration::from_secs(10), "it doesn't wait for the stream to close");

        // The token ends early: the next request renews it, and the new one is kept.
        "token-9".clone_into(&mut fake.good.lock().expect("good"));
        assert_eq!(mcp::list_tools(&mut connection).expect("tools").len(), 1);
        assert_eq!(vault.load(&server).token.map(|token| token.access).as_deref(), Some("token-2"));
    }

    #[test]
    fn a_service_without_registration_needs_the_client_made_for_akyba() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (fake, vault) = (fake(false), Vault::of(dir.path()));
        let server = Server::new("mail", Transport::Http { url: fake.url.clone() }, "Akyba");
        let refused = sign_in(&server, &vault, |_| panic!("no page without a client"));
        assert!(refused.is_err_and(|why| why.contains("console")));
        let client = Client { id: "made-by-hand".into(), secret: Some("shh".into()) };
        vault.change(&server, |secrets| secrets.client = Some(client)).expect("kept");
        sign_in(&server, &vault, approve).expect("signed in");
        let asked = fake.asked.lock().expect("asked");
        let (_, form) = asked.iter().find(|(path, _)| path == "/token").expect("a token asked for");
        assert!(form.contains("client_id=made-by-hand") && form.contains("client_secret=shh"), "{form}");
    }
}
