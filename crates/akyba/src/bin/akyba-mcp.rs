//! Akyba's MCP server, which the agents in Akyba's panes start (Claude Code through the Akyba
//! plugin, Codex through Akyba's profile, Antigravity through its session settings). It speaks MCP
//! over stdin and stdout and holds no logic of its own: the tools it lists and every call go to the
//! Akyba window the pane belongs to (`AKYBA_SOCKET`, `AKYBA_PANE_ID`), which acts on the simulator
//! the person chose for that pane. Outside Akyba it lists no tools.

use std::io::{BufRead as _, Write as _};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// Longer than the window's own wait for a tool (the bridge's), so the window's answer, even a
/// late one, is the one the agent reads.
const TIMEOUT: Duration = Duration::from_secs(130);

fn main() {
    let window = std::env::var_os("AKYBA_SOCKET").map(PathBuf::from).filter(|socket| socket.exists());
    let pane = std::env::var("AKYBA_PANE_ID").unwrap_or_default();
    let stdout = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
        // A notification (no id) wants no answer.
        let Some(id) = request.get("id").cloned() else { continue };
        let method = request.get("method").and_then(Value::as_str).unwrap_or_default();
        let answer = match method {
            "initialize" => Ok(json!({
                "protocolVersion": request.pointer("/params/protocolVersion").cloned().unwrap_or_else(|| json!("2025-06-18")),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "akyba", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "The iOS simulator the person gave this pane in Akyba: look at it with screen, then tap, \
                    swipe, type and press buttons, in points; launch, install and open_url for the app.",
            })),
            "ping" => Ok(json!({})),
            "tools/list" | "tools/call" => Ok(ask_window(window.as_deref(), &pane, method, &request)),
            _ => Err(json!({ "code": -32601, "message": format!("Akyba's server has no {method}.") })),
        };
        let response = match answer {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        let mut out = stdout.lock();
        let _ = writeln!(out, "{response}");
        let _ = out.flush();
    }
}

/// The window's answer to a list or a call; without a window, no tools, and a call says why.
fn ask_window(window: Option<&std::path::Path>, pane: &str, method: &str, request: &Value) -> Value {
    let body = json!({ "method": method, "params": request.get("params").cloned().unwrap_or(Value::Null) });
    let answer = window
        .and_then(|socket| akyba_bridge::ask(socket, &format!("/tools?pane={pane}"), &body.to_string(), TIMEOUT))
        .and_then(|answer| serde_json::from_str::<Value>(&answer).ok());
    match (answer, method) {
        (Some(answer), _) => answer,
        (None, "tools/list") => json!({ "tools": [] }),
        (None, _) => json!({
            "content": [{ "type": "text", "text": "Akyba didn't answer. Is this pane still open in Akyba?" }],
            "isError": true,
        }),
    }
}
