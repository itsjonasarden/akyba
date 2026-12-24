//! What a turn was asked: the last thing you said in the agent's conversation when the turn ended,
//! read from its transcript the same way for Claude Code, Codex and Antigravity.

use std::path::Path;

use crate::agents::Agent;
use crate::phone::conversation::{TranscriptFile, Turn};

/// The last thing you said in `turns`, a conversation's turns in order; none when you said nothing.
#[must_use]
pub fn last_prompt(turns: &[Turn]) -> Option<String> {
    turns
        .iter()
        .rev()
        .find(|turn| turn.who == "you")
        .map(|turn| turn.text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// The last thing you said in `agent`'s conversation kept at `path`. Blocks: it reads the file.
#[must_use]
pub fn in_conversation(path: &Path, agent: Agent) -> Option<String> {
    let mut conversation = TranscriptFile::new(agent);
    conversation.read(path).ok()?;
    last_prompt(conversation.turns())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"Fix the login redirect"}}
{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"pnpm test"}}]}}
{"type":"user","uuid":"r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}
{"type":"user","uuid":"u2","message":{"role":"user","content":"Keep the old path working too"}}
{"type":"user","uuid":"m1","isMeta":true,"message":{"role":"user","content":"<system-reminder>note</system-reminder>"}}
{"type":"assistant","uuid":"a2","message":{"content":[{"type":"text","text":"Done."}]}}"#;

    const CODEX: &str = r#"{"timestamp":"2026-12-12T10:00:00Z","type":"session_meta","payload":{"id":"s1"}}
{"timestamp":"2026-12-12T10:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>…</environment_context>"}]}}
{"timestamp":"2026-12-12T10:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix the login redirect"}]}}
{"timestamp":"2026-12-12T10:00:03Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Keep the old path working too"}]}}
{"timestamp":"2026-12-12T10:01:00Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done."}]}}"#;

    const ANTIGRAVITY: &str = r#"{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nFix the login redirect\n</USER_REQUEST>"}
{"step_index":1,"type":"PLANNER_RESPONSE","model":"gemini-4","content":"On it."}
{"step_index":2,"type":"USER_INPUT","content":"<USER_REQUEST>\nKeep the old path working too\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: now.\n</ADDITIONAL_METADATA>"}
{"step_index":3,"type":"PLANNER_RESPONSE","model":"gemini-4","content":"Done."}"#;

    #[test]
    fn a_turn_was_asked_the_last_thing_you_said_for_every_agent() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        for (agent, lines) in [(Agent::Claude, CLAUDE), (Agent::Codex, CODEX), (Agent::Antigravity, ANTIGRAVITY)] {
            let path = folder.path().join(format!("{agent:?}.jsonl"));
            std::fs::write(&path, format!("{lines}\n")).expect("written");
            // Not a tool's result, nor what the agent's CLI adds around what you typed.
            assert_eq!(in_conversation(&path, agent).as_deref(), Some("Keep the old path working too"), "{agent:?}");
            // Nothing said yet, or no conversation at all.
            let first = lines.lines().next().expect("a line");
            let empty = folder.path().join(format!("{agent:?}-empty.jsonl"));
            std::fs::write(&empty, if agent == Agent::Codex { format!("{first}\n") } else { String::new() })
                .expect("written");
            assert_eq!(in_conversation(&empty, agent), None, "{agent:?}");
            assert_eq!(in_conversation(&folder.path().join("missing.jsonl"), agent), None, "{agent:?}");
        }
    }
}
