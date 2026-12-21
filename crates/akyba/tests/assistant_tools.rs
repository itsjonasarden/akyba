//! An assistant's turn from end to end, with a stand-in for each agent's command line: the turn
//! starts the agent as it's really talked with, the agent starts Akyba's real MCP server with what it
//! was given for it, and a reply it wants to send waits for the person. Codex calls the made-up mail
//! server through Akyba's; Claude Code and Antigravity write a draft for it. No real agent, account
//! or network.

use std::path::Path;
use std::sync::{Arc, Mutex};

use akyba_bridge::Bridge;
use akyba_core::agents::Agent;
use akyba_core::assistants::policy::Tool;
use akyba_core::assistants::reach::{Called, Look, Upstream, Who};
use akyba_core::assistants::servers::{Found, Origin, State};
use akyba_core::assistants::service::{Act, Service, Setup};
use akyba_core::assistants::thread::Card;
use serde_json::{Value, json};

/// A made-up mail server, and what was sent with it.
#[derive(Default)]
struct Mail {
    sent: Mutex<Vec<Value>>,
}

impl Upstream for Mail {
    fn servers(&self, _: &Who, _: Look) -> Result<Vec<Found>, String> {
        let listed =
            [json!({"name": "list_messages", "annotations": {"readOnlyHint": true}}), json!({"name": "send_reply"})];
        Ok(vec![Found {
            key: "mail".into(),
            name: "Mail".into(),
            agent_name: "mail".into(),
            prefix: String::new(),
            origin: Origin::Account,
            state: State::Ready,
            address: None,
            tools: listed.iter().filter_map(Tool::from_listing).collect(),
        }])
    }

    fn call(&self, _: &Who, _: &str, tool: &str, arguments: &Value) -> Result<Called, String> {
        if tool == "send_reply" {
            self.sent.lock().expect("sent").push(arguments.clone());
        }
        let result = json!({"content": [{"type": "text", "text": "ABC-123 is down in acme-web"}]});
        Ok(Called { result, usage: None })
    }
}

/// How each stand-in is talked with, up to where its turn starts and `$setup` holds what it was told
/// of Akyba's MCP server: Codex in its environment, Claude Code in a file, Antigravity over ACP.
fn opening(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "setup=\n",
        Agent::Claude => {
            r#"for word in "$@"; do case "$word" in *mcp.json) setup=$(cat "$word") ;; esac; done
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) break ;; esac
  id=$(printf '%s' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"mcpServers":[]}}}\n' "$id"
done
"#
        }
        Agent::Antigravity => {
            r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
  case "$line" in *session/prompt*) break ;; *session/new*) setup=$line ;; esac
  printf '{"id":%s,"result":{"sessionId":"s"}}\n' "$id"
done
"#
        }
    }
}

/// A stand-in for an agent: it starts Akyba's MCP server as the agent would and asks it `requests`;
/// what it answered goes to `answers`. Then it ends its turn the way its agent does.
fn stand_in(bin: &Path, agent: Agent, requests: &[Value], answers: &Path) {
    let lines = requests.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n";
    let ends = match agent {
        Agent::Claude => {
            json!({"type": "result", "is_error": false, "result": "I held a reply to Sam.", "session_id": "s"})
                .to_string()
        }
        Agent::Codex => {
            json!({"type": "item.completed", "item": {"type": "agent_message", "text": "I held a reply to Sam."}})
                .to_string()
        }
        Agent::Antigravity => {
            let said = json!({"method": "session/update", "params": {"update": {
                "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "I held a reply to Sam."},
            }}});
            format!("{said}\n{}", json!({"id": 3, "result": {"stopReason": "end_turn"}}))
        }
    };
    let (asked, stream) = (bin.join("requests.jsonl"), bin.join("stream.jsonl"));
    std::fs::write(&asked, lines).expect("written");
    std::fs::write(&stream, format!("{ends}\n")).expect("written");
    let script = format!(
        r#"#!/bin/sh
{opening}for name in AKYBA_ASSISTANT_SOCKET AKYBA_ASSISTANT_RUN AKYBA_ASSISTANT; do
  value=$(printf '%s' "$setup" | sed -n "s/\",\"value\":/\":/g; s/.*\"$name\":\"\([^\"]*\)\".*/\1/p")
  [ -n "$value" ] && export "$name=$value"
done
'{program}' --assistant < '{asked}' > '{answers}'
cat '{stream}'
"#,
        opening = opening(agent),
        program = env!("CARGO_BIN_EXE_akyba-mcp"),
        asked = asked.display(),
        answers = answers.display(),
        stream = stream.display(),
    );
    let program = bin.join(agent.program());
    std::fs::write(&program, script).expect("written");
    std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
}

#[test]
fn every_agents_turn_reaches_akybas_tools_and_a_reply_waits_until_the_person_allows_it() {
    for agent in Agent::ALL {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (bin, answers) = (dir.path().join("bin"), dir.path().join("answers.jsonl"));
        std::fs::create_dir_all(&bin).expect("bin");
        let reply = json!({"to": "sam@example.com", "body": "On it."});
        let (looks, sends) = if agent == Agent::Codex {
            (
                json!({"name": "mail__list_messages", "arguments": {}}),
                json!({"name": "mail__send_reply", "arguments": reply}),
            )
        } else {
            let draft = json!({"tool": "mail__send_reply", "arguments": reply, "to": "Sam", "text": "On it."});
            // Its own servers are its own to call: Akyba's has no second way to them.
            (
                json!({"name": "mail__list_messages", "arguments": {}}),
                json!({"name": "akyba__draft", "arguments": draft}),
            )
        };
        let requests = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": looks}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": sends}),
        ];
        stand_in(&bin, agent, &requests, &answers);
        let socket = std::env::temp_dir().join(format!("akyba-test-{}-{}.sock", agent.program(), std::process::id()));
        let (bridge, calls) = Bridge::start(&socket).expect("the bridge starts");
        let mail = Arc::new(Mail::default());
        let setup = Setup {
            root: dir.path().join("assistants"),
            accounts: dir.path().join("accounts"),
            path_env: format!("{}:/usr/bin:/bin", bin.display()).into(),
            gateway: Some((env!("CARGO_BIN_EXE_akyba-mcp").into(), bridge.path().to_owned())),
            antigravity: None,
        };
        let service = Arc::new(Service::new(setup, mail.clone()));
        let serving = service.clone();
        std::thread::spawn(move || {
            while let Ok(call) = calls.recv_blocking() {
                let assistant = call.assistant.clone().expect("an assistant's call");
                let (method, params) = (call.input["method"].as_str().unwrap_or_default(), &call.input["params"]);
                let answer = serving.tool_call(&assistant, &call.run, method, params, 1);
                call.answer(&answer);
            }
        });
        let mut assistant = service.create("Spool", agent, "Watch my mail.", 1).expect("made");
        if agent == Agent::Codex {
            // An account of its own, never the real ~/.codex.
            assistant.engine.account = Some("3f9a1c".into());
            service.save(&assistant).expect("saved");
        }
        assistant.servers = vec!["mail".into()];
        service.save(&assistant).expect("saved");
        let asked = service.say(&assistant.id, "Answer Sam.", None, 2).expect("said");
        service.answer(&assistant.id, &asked, 2);

        let answered = std::fs::read_to_string(&answers).expect("the server answered");
        let answered: Vec<Value> = answered.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        assert_eq!(answered.len(), 4, "{}: {answered:?}", agent.name());
        let tools = answered[1]["result"]["tools"].as_array().expect("tools");
        let offered = |name: &str| tools.iter().any(|tool| tool["name"] == name);
        assert!(offered("akyba__draft"), "{}: {tools:?}", agent.name());
        assert_eq!(offered("mail__send_reply"), agent == Agent::Codex, "{}: {tools:?}", agent.name());
        assert_eq!(answered[2].to_string().contains("ABC-123"), agent == Agent::Codex, "{}", agent.name());
        let held = if agent == Agent::Codex { "Held for the person's approval" } else { "the person sends it" };
        assert!(answered[3].to_string().contains(held), "{}: {}", agent.name(), answered[3]);
        assert!(mail.sent.lock().expect("sent").is_empty(), "{}: nothing is sent yet", agent.name());

        let (thread, _) = service.thread(&assistant.id, None, 10);
        assert!(
            thread.last().is_some_and(|last| last.text == "I held a reply to Sam."),
            "{}: {thread:?}",
            agent.name()
        );
        let held = thread
            .iter()
            .find(|message| matches!(message.card, Some(Card::Approval { .. } | Card::Draft { .. })))
            .expect("a card");
        service.act(&assistant.id, held.id, Act::Allow, None, 3).expect("allowed");
        assert_eq!(*mail.sent.lock().expect("sent"), [json!({"to": "sam@example.com", "body": "On it."})]);

        // The run is over: its token opens nothing any more, as none does in a person's own session.
        let late = service.tool_call(&assistant.id, "", "tools/list", &Value::Null, 4);
        assert_eq!(late, json!({"tools": []}));
    }
}
