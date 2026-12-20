//! MCP's sign-in for servers reached over the network, as its authorisation spec has it: find the
//! server's authorisation server from its protected-resource metadata, register Akyba as a client
//! when it can, send the person to sign in in their browser with PKCE, and take the code back on a
//! loopback address. This is the logic; the app makes the requests, opens the browser, listens on
//! `127.0.0.1` and keeps the token in its vault. The agents' own tokens are never borrowed. A
//! service that doesn't let apps register themselves needs a client made in its console first
//! ([`Client`]).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// A PKCE pair: the verifier kept, the challenge sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    /// A pair from 32 random bytes.
    #[must_use]
    pub fn new() -> Self {
        let mut bytes = [0u8; 32];
        let _ = getrandom::fill(&mut bytes);
        Self::from_verifier(URL_SAFE_NO_PAD.encode(bytes))
    }

    #[must_use]
    pub fn from_verifier(verifier: String) -> Self {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Self { verifier, challenge }
    }
}

impl Default for Pkce {
    fn default() -> Self {
        Self::new()
    }
}

/// A random `state`, which the callback must bring back.
#[must_use]
pub fn new_state() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Whether an address may be asked, or opened in the person's browser: over TLS, or on this Mac. A
/// server names its own sign-in page, so `file://`, another app's scheme or plain HTTP must never
/// get as far as `open`.
#[must_use]
pub fn is_safe(url: &str) -> bool {
    let host = |rest: &str| rest.split(['/', '?', '#']).next().unwrap_or_default().to_owned();
    if url.chars().any(|letter| letter.is_whitespace() || letter.is_control()) {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        return !host(rest).is_empty();
    }
    url.strip_prefix("http://").map(host).is_some_and(|host| {
        // Whatever is before an @ is a login, not the host.
        let name = host.strip_prefix("[::1]").or_else(|| host.strip_prefix("127.0.0.1"));
        name.is_some_and(|rest| {
            rest.is_empty() || rest.strip_prefix(':').is_some_and(|port| port.parse::<u16>().is_ok())
        })
    })
}

/// Who Akyba is to a service: what registering answered, or an app made by hand in the service's
/// console. Some give a desktop app a "secret" too, which it must send though it can't keep it one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

impl Client {
    /// The client a registration answered with.
    #[must_use]
    pub fn from_registration(answer: &Value) -> Option<Self> {
        Some(Self {
            id: answer.get("client_id")?.as_str()?.to_owned(),
            secret: answer.get("client_secret").and_then(Value::as_str).map(str::to_owned),
        })
    }
}

/// What to ask to be allowed: what the connection says, else what the server's 401 asks for, else
/// everything its metadata lists.
#[must_use]
pub fn scopes(chosen: &[String], www_authenticate: Option<&str>, resource_metadata: Option<&Value>) -> String {
    if !chosen.is_empty() {
        return chosen.join(" ");
    }
    if let Some((_, rest)) = www_authenticate.and_then(|header| header.split_once("scope=\"")) {
        return rest.split('"').next().unwrap_or_default().to_owned();
    }
    resource_metadata
        .and_then(|metadata| metadata.get("scopes_supported")?.as_array())
        .map(|scopes| scopes.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

/// `https://mcp.example.com/tracker/sse` as its origin and path.
fn origin_and_path(url: &str) -> (&str, &str) {
    let start = url.find("://").map_or(0, |at| at + 3);
    match url[start..].find('/') {
        Some(slash) => (&url[..start + slash], &url[start + slash..]),
        None => (url, ""),
    }
}

/// Where the server's protected-resource metadata is: what its 401's `WWW-Authenticate` names,
/// else the well-known place for its URL.
#[must_use]
pub fn resource_metadata_url(www_authenticate: Option<&str>, server_url: &str) -> String {
    if let Some(named) = www_authenticate.and_then(|header| {
        let (_, rest) = header.split_once("resource_metadata=")?;
        let rest = rest.trim_start_matches('"');
        Some(rest.split(['"', ',']).next()?.to_owned())
    }) {
        return named;
    }
    let (origin, path) = origin_and_path(server_url);
    format!("{origin}/.well-known/oauth-protected-resource{}", path.trim_end_matches('/'))
}

/// The authorisation server a resource's metadata names.
#[must_use]
pub fn authorization_server(resource_metadata: &Value) -> Option<String> {
    resource_metadata.get("authorization_servers")?.as_array()?.first()?.as_str().map(str::to_owned)
}

/// Where an authorisation server's own metadata may be, in the order to try.
#[must_use]
pub fn server_metadata_urls(issuer: &str) -> Vec<String> {
    let (origin, path) = origin_and_path(issuer);
    let path = path.trim_end_matches('/');
    vec![
        format!("{origin}/.well-known/oauth-authorization-server{path}"),
        format!("{origin}/.well-known/openid-configuration{path}"),
        format!("{origin}{path}/.well-known/openid-configuration"),
    ]
}

/// An authorisation server's endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
}

impl Endpoints {
    /// What the metadata names; `None` without both, or with one Akyba mustn't go to.
    #[must_use]
    pub fn from_metadata(metadata: &Value) -> Option<Self> {
        let field =
            |name: &str| metadata.get(name).and_then(Value::as_str).filter(|url| is_safe(url)).map(str::to_owned);
        Some(Self {
            authorize: field("authorization_endpoint")?,
            token: field("token_endpoint")?,
            register: field("registration_endpoint"),
        })
    }
}

/// What Akyba registers itself as (dynamic client registration): a public client with a loopback
/// redirect.
#[must_use]
pub fn registration(redirect: &str) -> Value {
    json!({
        "client_name": "Akyba",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    })
}

/// Percent-encodes a query value.
#[must_use]
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Decodes a percent-encoded query value.
#[must_use]
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                if let Some(byte) = hex {
                    out.push(byte);
                    index += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Where the person signs in.
#[must_use]
pub fn authorize_url(
    endpoints: &Endpoints,
    client: &str,
    redirect: &str,
    pkce: &Pkce,
    state: &str,
    (resource, scopes): (&str, &str),
) -> String {
    // Google gives a refresh token only to who asks for one this way, and only on a new consent.
    let google = endpoints.authorize.starts_with("https://accounts.google.com/");
    let query = form(&[
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", redirect),
        ("code_challenge", &pkce.challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("resource", resource),
        ("scope", scopes),
        ("access_type", if google { "offline" } else { "" }),
        ("prompt", if google { "consent" } else { "" }),
    ]);
    let joiner = if endpoints.authorize.contains('?') { '&' } else { '?' };
    format!("{}{joiner}{query}", endpoints.authorize)
}

/// The body that trades the code for a token.
#[must_use]
pub fn token_form(code: &str, pkce: &Pkce, client: &Client, redirect: &str, resource: &str) -> String {
    form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", &pkce.verifier),
        ("client_id", &client.id),
        ("client_secret", client.secret.as_deref().unwrap_or_default()),
        ("redirect_uri", redirect),
        ("resource", resource),
    ])
}

/// The body that refreshes a token.
#[must_use]
pub fn refresh_form(refresh: &str, client: &Client, resource: &str) -> String {
    form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
        ("client_id", &client.id),
        ("client_secret", client.secret.as_deref().unwrap_or_default()),
        ("resource", resource),
    ])
}

/// A server's sign-in as Akyba keeps it in its vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub access: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    /// When the access token stops working, Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    pub client: Client,
    pub token_endpoint: String,
}

impl Token {
    /// A token endpoint's answer, received at `now`.
    #[must_use]
    pub fn from_answer(answer: &Value, client: &Client, token_endpoint: &str, now: i64) -> Option<Self> {
        Some(Self {
            access: answer.get("access_token")?.as_str()?.to_owned(),
            refresh: answer.get("refresh_token").and_then(Value::as_str).map(str::to_owned),
            expires_at: answer.get("expires_in").and_then(Value::as_i64).map(|seconds| now + seconds),
            client: client.clone(),
            token_endpoint: token_endpoint.to_owned(),
        })
    }

    /// Whether it should be refreshed before use: within a minute of its end.
    #[must_use]
    pub fn is_stale(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|at| now >= at - 60)
    }
}

/// The code and state the browser brought back to the loopback address, from its request line
/// (`GET /callback?code=…&state=…`); an error the server sent, in words.
///
/// # Errors
/// What went wrong, for the person.
pub fn callback(request_line: &str, state: &str) -> Result<String, String> {
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();
    let query = target.split_once('?').map(|(_, query)| query).unwrap_or_default();
    let value = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')).map(decode);
    if let Some(error) = value("error") {
        return Err(value("error_description").unwrap_or(error));
    }
    if value("state").as_deref() != Some(state) {
        return Err("The sign-in came back for another request.".to_owned());
    }
    value("code").ok_or_else(|| "The sign-in came back without a code.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_to_sign_in_for_a_server() {
        let header = r#"Bearer realm="mcp", resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource/tracker""#;
        assert_eq!(
            resource_metadata_url(Some(header), "https://mcp.example.com/tracker"),
            "https://mcp.example.com/.well-known/oauth-protected-resource/tracker"
        );
        assert_eq!(
            resource_metadata_url(None, "https://mcp.example.com/tracker/"),
            "https://mcp.example.com/.well-known/oauth-protected-resource/tracker"
        );
        let resource = json!({"resource": "https://mcp.example.com/tracker", "authorization_servers": ["https://auth.example.com/tenant"]});
        let issuer = authorization_server(&resource).expect("an issuer");
        assert_eq!(
            server_metadata_urls(&issuer)[0],
            "https://auth.example.com/.well-known/oauth-authorization-server/tenant"
        );
        let metadata = json!({"authorization_endpoint": "https://auth.example.com/authorize", "token_endpoint": "https://auth.example.com/token"});
        assert_eq!(Endpoints::from_metadata(&metadata).and_then(|endpoints| endpoints.register), None);
    }

    #[test]
    fn signs_in_with_pkce_and_takes_only_its_own_callback() {
        // RFC 7636's own example (its appendix B).
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into());
        assert_eq!(pkce.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let endpoints =
            Endpoints { authorize: "https://auth.example.com/authorize".into(), token: "t".into(), register: None };
        let url = authorize_url(
            &endpoints,
            "akyba-1",
            "http://127.0.0.1:49152/callback",
            &pkce,
            "s1",
            ("https://mcp.example.com/tracker", "read:tickets write:tickets"),
        );
        assert!(url.starts_with("https://auth.example.com/authorize?response_type=code&client_id=akyba-1&redirect_uri=http%3A%2F%2F127.0.0.1%3A49152%2Fcallback"), "{url}");
        assert!(url.contains("code_challenge_method=S256") && url.contains("state=s1"));
        assert!(url.ends_with("scope=read%3Atickets%20write%3Atickets"), "{url}");
        assert_eq!(callback("GET /callback?code=abc%2F1&state=s1 HTTP/1.1", "s1"), Ok("abc/1".to_owned()));
        assert!(callback("GET /callback?code=abc&state=other HTTP/1.1", "s1").is_err(), "another request's answer");
        assert_eq!(
            callback("GET /callback?error=access_denied&error_description=Not+allowed HTTP/1.1", "s1"),
            Err("Not allowed".to_owned())
        );
        assert!(
            token_form("abc", &pkce, &client(), "http://127.0.0.1:49152/callback", "")
                .contains("code_verifier=dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
        );
    }

    fn client() -> Client {
        Client { id: "akyba-1".into(), secret: None }
    }

    #[test]
    fn a_server_cant_send_the_browser_or_a_token_anywhere_but_https() {
        for good in ["https://auth.example.com/authorize", "http://127.0.0.1:8080/mcp", "http://[::1]:9/mcp"] {
            assert!(is_safe(good), "{good}");
        }
        for bad in [
            "http://auth.example.com/authorize",
            "file:///Applications/Calculator.app",
            "akyba://x",
            "https://",
            "http://127.0.0.1.example.net/",
            "http://127.0.0.1:80@example.net/",
            "https://a.example.com/ -a Terminal",
            "",
        ] {
            assert!(!is_safe(bad), "{bad}");
        }
        let hostile = json!({"authorization_endpoint": "file:///bin/sh", "token_endpoint": "https://a.example.com/t"});
        assert_eq!(Endpoints::from_metadata(&hostile), None);
    }

    #[test]
    fn asks_for_the_connections_scopes_then_the_servers() {
        let metadata = json!({"scopes_supported": ["read", "write"]});
        let header = r#"Bearer scope="read", resource_metadata="https://mcp.example.com/x""#;
        assert_eq!(scopes(&["mail.read".into()], Some(header), Some(&metadata)), "mail.read");
        assert_eq!(scopes(&[], Some(header), Some(&metadata)), "read");
        assert_eq!(scopes(&[], None, Some(&metadata)), "read write");
        assert_eq!(scopes(&[], None, None), "");
    }

    #[test]
    fn a_token_is_refreshed_a_minute_before_it_ends() {
        let token = Token::from_answer(
            &json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600}),
            &client(),
            "t",
            1000,
        )
        .expect("a token");
        assert!(!token.is_stale(1000 + 3600 - 61));
        assert!(token.is_stale(1000 + 3600 - 60));
        assert!(Token::from_answer(&json!({"error": "invalid_grant"}), &client(), "t", 0).is_none());
    }
}
