//! Akyba's MCP server, which the agents in Akyba's panes start (Claude Code through the Akyba
//! plugin, Codex through Akyba's profile, Antigravity through its session settings). It speaks MCP
//! over stdin and stdout and holds no logic of its own: the tools it lists and every call go to the
//! Akyba window the pane belongs to (`AKYBA_SOCKET`, `AKYBA_PANE_ID`), which acts on the simulator
//! the person chose for that pane. Outside Akyba it lists no tools.
//!
//! An assistant's run starts it with `--assistant` and `AKYBA_ASSISTANT_SOCKET`, `AKYBA_ASSISTANT` and
//! `AKYBA_ASSISTANT_RUN` instead: then it lists and calls what Akyba's gateway gives that run, and
//! nothing else. Antigravity keeps it in its own list for good, so its other sessions, which have
//! none of these, see no assistant tools.

use std::io::{BufRead as _, Write as _};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// Longer than the window's own wait for a tool (the bridge's), so the window's answer, even a
/// late one, is the one the agent reads.
const TIMEOUT: Duration = Duration::from_secs(130);

/// Where an assistant's run asks: the assistants' socket and the path that names the run. Only
/// when started as an assistant's server (`--assistant`): Antigravity starts every server in its
/// list with the run's environment, the simulator's too, and that one must stay the simulator's.
fn assistant_run() -> Option<(PathBuf, String)> {
    if !std::env::args().any(|arg| arg == "--assistant") {
        return None;
    }
    let socket = std::env::var_os("AKYBA_ASSISTANT_SOCKET").map(PathBuf::from).filter(|socket| socket.exists())?;
    let assistant = std::env::var("AKYBA_ASSISTANT").ok().filter(|id| !id.is_empty())?;
    let run = std::env::var("AKYBA_ASSISTANT_RUN").ok().filter(|run| !run.is_empty())?;
    Some((socket, format!("/assistant-tools?assistant={assistant}&run={run}")))
}

fn main() {
    let assistant = assistant_run();
    // A pane's simulator tools, unless this is an assistant's run.
    let (window, target) = match assistant {
        Some((socket, target)) => (Some(socket), target),
        None => (
            std::env::var_os("AKYBA_SOCKET").map(PathBuf::from).filter(|socket| socket.exists()),
            format!("/tools?pane={}", std::env::var("AKYBA_PANE_ID").unwrap_or_default()),
        ),
    };
    let instructions = if target.starts_with("/assistant-tools") {
        "Your tools as an assistant in Akyba: the person's connected sources, and Akyba's own to post, draft and learn."
    } else {
        "The iOS simulator the person gave this pane in Akyba: look at it with screen, then tap, \
         swipe, type and press buttons, in points; launch, install and open_url for the app."
    };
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
                "instructions": instructions,
            })),
            "ping" => Ok(json!({})),
            "tools/list" | "tools/call" => Ok(ask_window(window.as_deref(), &target, method, &request)),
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
fn ask_window(window: Option<&std::path::Path>, target: &str, method: &str, request: &Value) -> Value {
    let body = json!({ "method": method, "params": request.get("params").cloned().unwrap_or(Value::Null) });
    let answer = window
        .and_then(|socket| akyba_bridge::ask(socket, target, &body.to_string(), TIMEOUT))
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
