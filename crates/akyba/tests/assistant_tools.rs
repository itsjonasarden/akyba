//! An assistant's turn from end to end, with a stand-in for each agent's command line: the turn
//! starts the agent, the agent starts Akyba's real MCP server, whose calls come back through the
//! socket to the gateway and on to a made-up mail server. No real agent, account or network.

use std::path::Path;
use std::sync::{Arc, Mutex};

use akyba_bridge::Bridge;
use akyba_core::agents::Agent;
use akyba_core::assistants::mcp::Upstream;
use akyba_core::assistants::policy::Tool;
use akyba_core::assistants::service::{Act, Service, Setup};
use akyba_core::assistants::thread::Card;
use serde_json::{Value, json};

/// A made-up mail server, and what was sent with it.
#[derive(Default)]
struct Mail {
    sent: Mutex<Vec<Value>>,
}

impl Upstream for Mail {
    fn tools(&self, _: &str) -> Result<Vec<Tool>, String> {
        let listed =
            [json!({"name": "list_messages", "annotations": {"readOnlyHint": true}}), json!({"name": "send_reply"})];
        Ok(listed.iter().filter_map(Tool::from_listing).collect())
    }

    fn call(&self, _: &str, tool: &str, arguments: Value) -> Result<Value, String> {
        if tool == "send_reply" {
            self.sent.lock().expect("sent").push(arguments);
        }
        Ok(json!({"content": [{"type": "text", "text": "ABC-123 is down in acme-web"}]}))
    }
}

/// A stand-in for an agent: it starts Akyba's MCP server as the agent would, with the environment
/// it was given, asks it for its tools, reads the mail and tries to send a reply; what the server
/// answered goes to `answers`. Then it ends its turn the way its agent does.
fn stand_in(bin: &Path, agent: Agent, answers: &Path) {
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "mail__list_messages", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "mail__send_reply", "arguments": {"to": "sam@example.com", "body": "On it."}}}),
    ];
    let lines = requests.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n";
    let ends = match agent {
        Agent::Claude => {
            json!({"type": "result", "is_error": false, "result": "I held a reply to Sam.", "session_id": "s"})
        }
        Agent::Codex => {
            json!({"type": "item.completed", "item": {"type": "agent_message", "text": "I held a reply to Sam."}})
        }
        Agent::Antigravity => {
            json!({"event": "result", "result": {"conversation_id": "s", "status": "SUCCESS", "response": "I held a reply to Sam."}})
        }
    };
    let (asked, stream) = (bin.join("requests.jsonl"), bin.join("stream.jsonl"));
    std::fs::write(&asked, lines).expect("written");
    std::fs::write(&stream, format!("{ends}\n")).expect("written");
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in *'mcp add'*) exit 0 ;; esac\n'{}' --assistant < '{}' > '{}'\ncat '{}'\n",
        env!("CARGO_BIN_EXE_akyba-mcp"),
        asked.display(),
        answers.display(),
        stream.display(),
    );
    let program = bin.join(agent.program());
    std::fs::write(&program, script).expect("written");
    std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
}

#[test]
fn every_agents_turn_reads_mail_and_holds_a_reply_until_the_person_allows_it() {
    for agent in Agent::ALL {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (bin, answers) = (dir.path().join("bin"), dir.path().join("answers.jsonl"));
        std::fs::create_dir_all(&bin).expect("bin");
        stand_in(&bin, agent, &answers);
        let socket = std::env::temp_dir().join(format!("akyba-test-{}-{}.sock", agent.program(), std::process::id()));
        let (bridge, calls) = Bridge::start(&socket).expect("the bridge starts");
        let mail = Arc::new(Mail::default());
        let setup = Setup {
            root: dir.path().join("assistants"),
            accounts: dir.path().join("accounts"),
            path_env: format!("{}:/usr/bin:/bin", bin.display()),
            gateway: Some((env!("CARGO_BIN_EXE_akyba-mcp").into(), bridge.path().to_owned())),
            antigravity_entry: true,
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
        assistant.servers = vec!["mail".into()];
        if agent == Agent::Codex {
            // An account of its own, so its profile never goes to the real ~/.codex.
            assistant.engine.account = Some("3f9a1c".into());
        }
        service.save(&assistant).expect("saved");
        let asked = service.say(&assistant.id, "Answer Sam.", None, 2).expect("said");
        service.answer(&assistant.id, &asked, 2);

        let answered = std::fs::read_to_string(&answers).expect("the server answered");
        let answered: Vec<Value> = answered.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        assert_eq!(answered.len(), 4, "{}: {answered:?}", agent.name());
        let tools = answered[1]["result"]["tools"].as_array().expect("tools");
        assert!(tools.iter().any(|tool| tool["name"] == "mail__send_reply"), "{}: {tools:?}", agent.name());
        assert!(answered[2].to_string().contains("ABC-123"), "{}", agent.name());
        assert!(answered[3].to_string().contains("Held for the person's approval"), "{}", agent.name());
        assert!(mail.sent.lock().expect("sent").is_empty(), "{}: nothing is sent yet", agent.name());

        let (thread, _) = service.thread(&assistant.id, None, 10);
        assert!(
            thread.last().is_some_and(|last| last.text == "I held a reply to Sam."),
            "{}: {thread:?}",
            agent.name()
        );
        let held = thread.iter().find(|message| matches!(message.card, Some(Card::Approval { .. }))).expect("a card");
        service.act(&assistant.id, held.id, Act::Allow, None, 3).expect("allowed");
        assert_eq!(*mail.sent.lock().expect("sent"), [json!({"to": "sam@example.com", "body": "On it."})]);

        // The run is over: its token opens nothing any more, as none does in a person's own session.
        let late = service.tool_call(&assistant.id, "", "tools/list", &Value::Null, 4);
        assert_eq!(late, json!({"tools": []}));
    }
}
