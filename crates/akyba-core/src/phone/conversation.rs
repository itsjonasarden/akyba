//! A pane's conversation as a phone shows it: what you said, what the agent answered, and its
//! tool calls folded to one line each, from Claude Code's transcript or Codex's rollout. Tool
//! results and the agent's thinking are left out. Read in pages from the newest back.

use serde::Serialize;
use serde_json::Value;

use crate::session_usage::iso_to_unix;

/// The turns in one page.
pub const PAGE: usize = 40;
/// The most characters of one turn's text.
pub const TURN_CHARS: usize = 4_000;
/// The most characters of a tool call's line.
const TOOL_CHARS: usize = 200;

/// One turn: `you`, `agent` or `tool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Turn {
    /// Stable for the transcript, so pages can be put together.
    pub id: String,
    pub who: &'static str,
    pub text: String,
    /// Unix seconds, when the transcript says.
    pub at: Option<i64>,
}

/// A page of turns, oldest first, with the cursor for the page before it and the turns whose text
/// was cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub turns: Vec<Turn>,
    pub earlier: Option<String>,
    pub truncated_turns: Vec<String>,
}

/// `text` cut to `most` characters, and whether it was.
fn cut(text: &str, most: usize) -> (String, bool) {
    if text.chars().count() <= most {
        return (text.to_owned(), false);
    }
    let mut kept: String = text.chars().take(most).collect();
    kept.push('…');
    (kept, true)
}

/// A tool call on one line: its name and what it works on.
fn tool_line(name: &str, input: &Value) -> String {
    let field = |key: &str| input.get(key).and_then(Value::as_str);
    let subject = match name {
        "Bash" => field("command"),
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
            field("file_path").or_else(|| field("notebook_path"))
        }
        "Grep" | "Glob" => field("pattern"),
        "WebFetch" => field("url"),
        "WebSearch" => field("query"),
        "Task" | "Agent" => field("description"),
        _ => None,
    };
    let line = subject
        .map_or_else(|| name.to_owned(), |subject| format!("{name}: {}", subject.lines().next().unwrap_or_default()));
    cut(&line, TOOL_CHARS).0
}

/// The turns of a Claude Code transcript (its JSON lines), in order. Subagents' own turns are left
/// out, as are notes Claude Code adds itself.
pub fn claude(lines: impl Iterator<Item = String>) -> Vec<Turn> {
    let mut turns = Vec::new();
    for line in lines {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        if entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let id = entry.get("uuid").and_then(Value::as_str).unwrap_or_default().to_owned();
        let at = entry.get("timestamp").and_then(Value::as_str).and_then(iso_to_unix);
        match entry.get("type").and_then(Value::as_str) {
            Some("user") => {
                if let Some(text) = crate::prompts::typed_prompt(&entry) {
                    turns.push(Turn { id, who: "you", text, at });
                }
            }
            Some("assistant") => {
                let parts = entry.get("message").and_then(|message| message.get("content")).and_then(Value::as_array);
                for (index, part) in parts.into_iter().flatten().enumerate() {
                    let id = format!("{id}-{index}");
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let text = part.get("text").and_then(Value::as_str).unwrap_or_default().trim();
                            if !text.is_empty() {
                                turns.push(Turn { id, who: "agent", text: text.to_owned(), at });
                            }
                        }
                        Some("tool_use") => {
                            let name = part.get("name").and_then(Value::as_str).unwrap_or("Tool");
                            let input = part.get("input").unwrap_or(&Value::Null);
                            turns.push(Turn { id, who: "tool", text: tool_line(name, input), at });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    turns
}

/// What a Codex shell call runs: the script `bash -lc` is given, or the words joined.
fn codex_command(command: &Value) -> Option<String> {
    let words: Vec<&str> = command.as_array()?.iter().filter_map(Value::as_str).collect();
    match words.as_slice() {
        [_, flag, script] if flag.starts_with('-') && flag.contains('c') => Some((*script).to_owned()),
        _ => Some(words.join(" ")),
    }
}

/// The turns of a Codex rollout (its JSON lines), in order. Lines are numbered for ids, as Codex
/// gives its items none.
pub fn codex(lines: impl Iterator<Item = String>) -> Vec<Turn> {
    let mut turns = Vec::new();
    for (number, line) in lines.enumerate() {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        if entry.get("type").and_then(Value::as_str) != Some("response_item") {
            continue;
        }
        let payload = entry.get("payload").unwrap_or(&Value::Null);
        let id = format!("c-{number}");
        let at = entry.get("timestamp").and_then(Value::as_str).and_then(iso_to_unix);
        let text_of = |kind: &str| -> String {
            payload
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some(kind))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        };
        match payload.get("type").and_then(Value::as_str) {
            Some("message") => match payload.get("role").and_then(Value::as_str) {
                Some("user") => {
                    if let Some(text) = crate::codex_sessions::typed(payload) {
                        turns.push(Turn { id, who: "you", text, at });
                    }
                }
                Some("assistant") => {
                    let text = text_of("output_text");
                    if !text.trim().is_empty() {
                        turns.push(Turn { id, who: "agent", text: text.trim().to_owned(), at });
                    }
                }
                _ => {}
            },
            Some("function_call") => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or("tool");
                let arguments: Value = payload
                    .get("arguments")
                    .and_then(Value::as_str)
                    .and_then(|arguments| serde_json::from_str(arguments).ok())
                    .unwrap_or(Value::Null);
                let line = match arguments.get("command").and_then(codex_command) {
                    Some(command) => format!("{name}: {}", command.lines().next().unwrap_or_default()),
                    None => name.to_owned(),
                };
                turns.push(Turn { id, who: "tool", text: cut(&line, TOOL_CHARS).0, at });
            }
            Some("local_shell_call") => {
                let command = payload.get("action").and_then(|action| action.get("command")).and_then(codex_command);
                let line = command.map_or_else(|| "shell".to_owned(), |command| format!("shell: {command}"));
                turns.push(Turn { id, who: "tool", text: cut(&line, TOOL_CHARS).0, at });
            }
            Some("custom_tool_call") => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or("tool");
                turns.push(Turn { id, who: "tool", text: name.to_owned(), at });
            }
            _ => {}
        }
    }
    turns
}

/// The page of `turns` that ends just before the turn `before` (the newest page without one),
/// at most `PAGE` turns, with long texts cut.
pub fn page(turns: Vec<Turn>, before: Option<&str>) -> Page {
    let end = before.and_then(|id| turns.iter().position(|turn| turn.id == id)).unwrap_or(turns.len());
    let start = end.saturating_sub(PAGE);
    let earlier = (start > 0).then(|| turns[start].id.clone());
    let mut truncated_turns = Vec::new();
    let turns = turns
        .into_iter()
        .skip(start)
        .take(end - start)
        .map(|mut turn| {
            let (text, was_cut) = cut(&turn.text, TURN_CHARS);
            if was_cut {
                truncated_turns.push(turn.id.clone());
            }
            turn.text = text;
            turn
        })
        .collect();
    Page { turns, earlier, truncated_turns }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{"type":"user","uuid":"u1","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"Fix the failing filter test"}}
{"type":"assistant","uuid":"a1","timestamp":"2026-12-12T10:00:02Z","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"tool_use","name":"Read","input":{"file_path":"src/lists/filter.ts"}}]}}
{"type":"user","uuid":"r1","timestamp":"2026-12-12T10:00:03Z","message":{"role":"user","content":[{"type":"tool_result","content":"…"}]}}
{"type":"assistant","uuid":"a2","timestamp":"2026-12-12T10:00:05Z","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"pnpm test filter\npnpm lint"}}]}}
{"type":"assistant","uuid":"a3","isSidechain":true,"message":{"content":[{"type":"text","text":"a subagent's words"}]}}
{"type":"user","uuid":"m1","isMeta":true,"message":{"role":"user","content":"<system-reminder>note</system-reminder>"}}
{"type":"assistant","uuid":"a4","timestamp":"2026-12-12T10:00:20Z","message":{"content":[{"type":"text","text":"The test expected the old order."}]}}"#;

    #[test]
    fn claude_turns_are_you_the_agent_and_one_line_tools() {
        let turns = claude(CLAUDE.lines().map(str::to_owned));
        let short: Vec<(&str, &str)> = turns.iter().map(|turn| (turn.who, turn.text.as_str())).collect();
        assert_eq!(
            short,
            [
                ("you", "Fix the failing filter test"),
                ("tool", "Read: src/lists/filter.ts"),
                ("tool", "Bash: pnpm test filter"),
                ("agent", "The test expected the old order."),
            ]
        );
        assert_eq!(turns[0].at, iso_to_unix("2026-12-12T10:00:00Z"));
        assert_eq!(turns[1].id, "a1-1");
    }

    const CODEX: &str = r#"{"timestamp":"2026-12-12T10:00:00Z","type":"session_meta","payload":{"id":"s1"}}
{"timestamp":"2026-12-12T10:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>…</environment_context>"}]}}
{"timestamp":"2026-12-12T10:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix the login redirect"}]}}
{"timestamp":"2026-12-12T10:00:03Z","type":"response_item","payload":{"type":"reasoning","summary":[]}}
{"timestamp":"2026-12-12T10:00:04Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"pnpm test login\"]}"}}
{"timestamp":"2026-12-12T10:00:05Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"…"}}
{"timestamp":"2026-12-12T10:01:00Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done."}]}}"#;

    #[test]
    fn codex_turns_too() {
        let turns = codex(CODEX.lines().map(str::to_owned));
        let short: Vec<(&str, &str, &str)> =
            turns.iter().map(|turn| (turn.id.as_str(), turn.who, turn.text.as_str())).collect();
        assert_eq!(
            short,
            [
                ("c-2", "you", "Fix the login redirect"),
                ("c-4", "tool", "shell: pnpm test login"),
                ("c-5", "tool", "apply_patch"),
                ("c-6", "agent", "Done."),
            ]
        );
    }

    #[test]
    fn pages_go_back_from_the_newest() {
        let turns: Vec<Turn> =
            (0..100).map(|index| Turn { id: format!("t{index}"), who: "you", text: "hi".into(), at: None }).collect();
        let newest = page(turns.clone(), None);
        assert_eq!((newest.turns.first().map(|turn| turn.id.as_str()), newest.turns.len()), (Some("t60"), PAGE));
        assert_eq!(newest.earlier.as_deref(), Some("t60"));
        let before = page(turns.clone(), Some("t60"));
        assert_eq!(
            (before.turns[0].id.as_str(), before.turns.last().map(|turn| turn.id.as_str())),
            ("t20", Some("t59"))
        );
        let first = page(turns, Some("t20"));
        assert_eq!((first.turns.len(), first.earlier), (20, None));
    }

    #[test]
    fn long_turns_are_cut_and_said_so() {
        let long = Turn { id: "t1".into(), who: "agent", text: "x".repeat(TURN_CHARS + 10), at: None };
        let page = page(vec![long], None);
        assert_eq!(page.truncated_turns, ["t1"]);
        assert_eq!(page.turns[0].text.chars().count(), TURN_CHARS + 1);
        assert_eq!(super::page(Vec::new(), None).turns, Vec::<Turn>::new());
    }
}
