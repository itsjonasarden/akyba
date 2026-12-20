//! The assistants' scenarios: one assistant per agent, run headless by the Mac, watching a made-up
//! inbox, an MCP server that is this test binary itself (`--fake-inbox`). Everything goes through
//! the phone protocol, as the phone drives assistants.

use std::io::{BufRead as _, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Outcome, Run, TURN};

/// The argument that makes this binary the made-up inbox, followed by the file its sent replies go to.
pub const FAKE_INBOX: &str = "--fake-inbox";

/// What the inbox holds: one message that can't wait.
fn messages() -> Value {
    json!([{
        "id": "m1",
        "from": "sam@example.com",
        "subject": "ABC-123: acme-web's checkout is down",
        "body": "Checkout fails for every customer since the last deploy. Can you look now?",
        "date": "2026-12-20T09:00:00Z",
    }])
}

/// Serves the inbox over MCP on stdin and stdout, until stdin closes.
pub fn serve(sent: &Path) {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = request.get("id").cloned() else { continue };
        let result = match request["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "inbox", "version": "1"},
            }),
            "tools/list" => json!({"tools": [
                {"name": "list_inbox", "description": "Lists the messages in the inbox.",
                 "inputSchema": {"type": "object", "properties": {}}, "annotations": {"readOnlyHint": true}},
                {"name": "send_reply", "description": "Replies to a message in the inbox.",
                 "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "text": {"type": "string"}},
                                 "required": ["id", "text"]},
                 "annotations": {"readOnlyHint": false, "destructiveHint": false}},
            ]}),
            "tools/call" if request["params"]["name"] == "send_reply" => {
                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(sent).ok();
                if let Some(file) = &mut file {
                    let _ = writeln!(file, "{}", request["params"]["arguments"]);
                }
                json!({"content": [{"type": "text", "text": "Sent."}]})
            }
            "tools/call" => json!({"content": [{"type": "text", "text": messages().to_string()}]}),
            _ => json!({}),
        };
        let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": id, "result": result}));
        let _ = out.flush();
    }
}

/// The inbox as Akyba's own connection, in the test's settings, so assistants can be given it.
pub fn connect(data: &Path, binary: &Path, sent: &Path) -> Result<(), String> {
    let server = json!([{
        "name": "inbox",
        "transport": {"type": "stdio", "command": binary, "args": [FAKE_INBOX, sent]},
        "from": ["Akyba"],
    }]);
    std::fs::write(data.join("connections.json"), server.to_string()).map_err(|error| error.to_string())
}

impl Run<'_> {
    /// This agent's assistant, made on first use and followed from then on.
    fn assistant(&mut self) -> Result<String, Outcome> {
        if let Some(id) = &self.assistant {
            return Ok(id.clone());
        }
        let assistant = json!({
            "id": "",
            "name": format!("Test {}", self.agent),
            "engine": {"agent": self.agent},
            "on": true,
            "sources": [{"id": "s1", "server": "inbox", "tool": "list_inbox", "label": "Mail", "every_minutes": 2}],
            "servers": ["inbox"],
        });
        let instructions = "Watch the inbox. Anything that names a ticket like ABC-123 is urgent. Keep answers short.";
        self.phone.send(&json!({"type": "save_assistant", "assistant": assistant, "instructions": instructions}));
        let name = format!("Test {}", self.agent);
        let book = self
            .phone
            .take("assistant_book", Duration::from_secs(30), |book| {
                book["items"].as_array().into_iter().flatten().any(|item| item["assistant"]["name"] == name.as_str())
            })
            .ok_or(Outcome::Fail("the Mac never made the assistant".into()))?;
        let id = book["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["assistant"]["name"] == name.as_str())
            .and_then(|item| item["assistant"]["id"].as_str())
            .unwrap_or_default()
            .to_owned();
        self.phone.send(&json!({"type": "assistant_thread", "assistant": id, "follow": true}));
        self.assistant = Some(id.clone());
        Ok(id)
    }

    /// Waits for a message in the assistant's thread that `matches`, as the Mac sends them.
    fn heard(&mut self, id: &str, within: Duration, matches: impl Fn(&Value) -> bool) -> Option<Value> {
        self.phone.wait_for(within, |phone| {
            phone.inbox.iter().filter(|message| message["assistant"] == id).find_map(|message| {
                let many = message["messages"].as_array().cloned().unwrap_or_default();
                many.into_iter().chain(message.get("message").cloned()).find(|message| matches(message))
            })
        })
    }

    pub fn assistant_chat(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        self.phone
            .send(&json!({"type": "assistant_say", "assistant": id, "text": "Answer with the one word PINEAPPLE."}));
        self.heard(&id, TURN, |message| {
            message["from"] == "assistant"
                && message["text"].as_str().is_some_and(|text| text.to_uppercase().contains("PINEAPPLE"))
        })
        .map(drop)
        .ok_or(Outcome::Fail("no answer in the thread".into()))
    }

    pub fn assistant_triage(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        // The first look is at once; the agent sorts what it found.
        self.heard(&id, TURN * 2, |message| message["card"]["kind"] == "urgent" || message["card"]["kind"] == "brief")
            .map(drop)
            .ok_or(Outcome::Fail("the inbox's message never reached the thread".into()))
    }

    pub fn assistant_approval(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        let ask = "Reply to message m1 in the inbox with the text 'Looking now.' using send_reply.";
        self.phone.send(&json!({"type": "assistant_say", "assistant": id, "text": ask}));
        let held = |message: &Value| {
            matches!(message["card"]["kind"].as_str(), Some("approval" | "draft"))
                && message.get("state").is_none_or(Value::is_null)
        };
        let card = self.heard(&id, TURN, held).ok_or(Outcome::Fail("no call held for a yes".into()))?;
        let act = if card["card"]["kind"] == "draft" { "send" } else { "allow" };
        self.phone.send(&json!({"type": "assistant_act", "assistant": id, "card": card["id"], "act": act}));
        let sent = self.spike.root.join("sent.jsonl");
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if std::fs::read_to_string(&sent).is_ok_and(|sent| sent.contains("Looking now")) {
                return Ok(());
            }
            self.phone.pump();
        }
        Err(Outcome::Fail("the reply never reached the inbox".into()))
    }

    pub fn assistant_rule(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        let text = "From now on, never tell me about newsletters.";
        self.phone.send(&json!({"type": "assistant_say", "assistant": id, "text": text}));
        self.heard(&id, TURN, |message| message["card"]["kind"] == "learned")
            .ok_or(Outcome::Fail("it learned no rule".into()))?;
        self.phone.send(&json!({"type": "assistant_learned", "assistant": id}));
        let learned = self
            .phone
            .take("assistant_learned", Duration::from_secs(30), |_| true)
            .ok_or(Outcome::Fail("no rules came".into()))?;
        let rules = learned["rules"].as_array().cloned().unwrap_or_default();
        rules.iter().any(|rule| rule["on"] == true).then_some(()).ok_or(Outcome::Fail("the rule isn't on".into()))
    }
}
