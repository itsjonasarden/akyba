//! The subagents a Claude Code conversation started, for the phone: what each is and does, read
//! from the session's `subagents/` folder (`agent-<id>.jsonl` with its `agent-<id>.meta.json`),
//! and which `Task` call in the conversation started it.

use serde::Serialize;
use serde_json::Value;

use super::conversation::Turn;

/// The most of a subagent's latest line the phone is sent.
const LAST_CHARS: usize = 160;

/// What a subagent's `.meta.json` says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub kind: String,
    pub description: String,
    /// The `Agent` call that started it, in the conversation that did.
    pub tool_use_id: Option<String>,
    pub finished: bool,
}

/// A subagent as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Subagent {
    pub id: String,
    /// `Explore`, `general-purpose`…
    #[serde(rename = "type")]
    pub kind: String,
    pub description: String,
    /// `running`, `ok` or `error`.
    pub status: &'static str,
    /// Tool calls so far.
    pub steps: usize,
    /// Its latest tool line or words, on one line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Unix seconds of its latest step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// A subagent's id from its transcript's file name (`agent-<id>.jsonl`).
pub fn id_of(file_name: &str) -> Option<&str> {
    let id = file_name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
    valid_id(id).then_some(id)
}

/// Whether a phone's subagent id can name a file: letters, digits, `-` and `_` only.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

/// A `.meta.json`'s parts the phone needs.
pub fn meta(text: &str) -> Option<Meta> {
    let meta: Value = serde_json::from_str(text).ok()?;
    let text = |key: &str| meta.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(Meta {
        kind: text("agentType").unwrap_or_else(|| "agent".to_owned()),
        description: text("description").unwrap_or_default(),
        tool_use_id: text("toolUseId"),
        finished: meta.get("finished").and_then(Value::as_bool) == Some(true),
    })
}

/// A subagent's summary from its record and its own turns; `failed` when the call that started it
/// failed.
pub fn summary(id: &str, meta: &Meta, turns: &[Turn], failed: bool) -> Subagent {
    let latest = turns.last();
    let last = latest.map(|turn| one_line(&turn.text)).filter(|line| !line.is_empty());
    Subagent {
        id: id.to_owned(),
        kind: meta.kind.clone(),
        description: meta.description.clone(),
        status: if failed {
            "error"
        } else if meta.finished {
            "ok"
        } else {
            "running"
        },
        steps: turns.iter().filter(|turn| turn.call.is_some()).count(),
        last,
        at: turns.iter().rev().find_map(|turn| turn.at),
    }
}

/// The first line with words, cut to [`LAST_CHARS`].
fn one_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    if line.chars().count() > LAST_CHARS {
        let cut: String = line.chars().take(LAST_CHARS - 1).collect();
        format!("{cut}…")
    } else {
        line.to_owned()
    }
}

/// Whether the conversation's call `tool_use_id` failed.
pub fn call_failed(turns: &[Turn], tool_use_id: Option<&str>) -> bool {
    let Some(wanted) = tool_use_id else { return false };
    turns
        .iter()
        .filter_map(|turn| turn.call.as_ref())
        .any(|call| call.use_id.as_deref() == Some(wanted) && call.status == "error")
}

/// The phone's order: running first, then newest first.
pub fn sort(agents: &mut [Subagent]) {
    agents.sort_by(|a, b| (b.status == "running").cmp(&(a.status == "running")).then(b.at.cmp(&a.at)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::conversation;

    const PARENT: &str = r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"Look at the badge"}}
{"type":"assistant","uuid":"a1","message":{"model":"claude-opus-5-5","content":[{"type":"tool_use","id":"toolu_1","name":"Agent","input":{"description":"Find the badge","subagent_type":"Explore","prompt":"Find it"}}]}}
{"type":"assistant","uuid":"a2","message":{"model":"claude-opus-5-5","content":[{"type":"tool_use","id":"toolu_2","name":"Agent","input":{"description":"Check the tests","prompt":"Run them"}}]}}
{"type":"user","uuid":"r2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_2","is_error":true,"content":"Agent failed"}]}}"#;

    const CHILD: &str = r#"{"type":"user","uuid":"c1","isSidechain":true,"agentId":"a7f","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"Find it"}}
{"type":"assistant","uuid":"c2","isSidechain":true,"agentId":"a7f","timestamp":"2026-12-12T10:00:03Z","message":{"content":[{"type":"tool_use","id":"toolu_9","name":"Grep","input":{"pattern":"badge"}}]}}"#;

    #[test]
    fn a_subagent_is_summed_up_and_linked_to_its_call() {
        let lines = |text: &str| text.lines().map(str::to_owned).collect::<Vec<_>>().into_iter();
        let (mut parent, model) = conversation::claude_with_model(lines(PARENT));
        assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
        let child = conversation::subagent(lines(CHILD));
        assert_eq!(child.len(), 2, "a subagent's side chain is its conversation");
        assert!(conversation::claude(lines(CHILD)).is_empty(), "the main conversation skips side chains");

        let running =
            meta(r#"{"agentType":"Explore","description":"Find the badge","toolUseId":"toolu_1","finished":false}"#)
                .expect("meta");
        let summed = summary("a7f", &running, &child, call_failed(&parent, running.tool_use_id.as_deref()));
        assert_eq!((summed.status, summed.steps, summed.kind.as_str()), ("running", 1, "Explore"));
        assert!(summed.last.as_deref().is_some_and(|last| last.contains("badge")));
        assert!(summed.at.is_some());

        let failed = meta(
            r#"{"agentType":"general-purpose","description":"Check the tests","toolUseId":"toolu_2","finished":true}"#,
        )
        .expect("meta");
        assert_eq!(summary("b2", &failed, &[], call_failed(&parent, Some("toolu_2"))).status, "error");
        let done = Meta { finished: true, ..running.clone() };
        assert_eq!(summary("a7f", &done, &child, false).status, "ok");

        let started_by = std::collections::HashMap::from([("toolu_1".to_owned(), "a7f".to_owned())]);
        conversation::link_agents(&mut parent, &started_by);
        let linked: Vec<_> = parent.iter().filter_map(|turn| turn.agent.as_deref()).collect();
        assert_eq!(linked, ["a7f"]);
    }

    #[test]
    fn ids_name_only_their_own_files() {
        assert_eq!(id_of("agent-a7f3.jsonl"), Some("a7f3"));
        assert_eq!(id_of("agent-a7f3.meta.json"), None);
        assert_eq!(id_of("agent-../x.jsonl"), None);
        assert!(!valid_id("../x") && !valid_id("") && valid_id("a7f_3-b"));
    }

    #[test]
    fn running_ones_come_first_then_newest() {
        let agent = |id: &str, status: &'static str, at: i64| Subagent {
            id: id.into(),
            kind: "Explore".into(),
            description: String::new(),
            status,
            steps: 0,
            last: None,
            at: Some(at),
        };
        let mut agents = vec![agent("old", "ok", 1), agent("new", "ok", 5), agent("busy", "running", 2)];
        sort(&mut agents);
        assert_eq!(agents.iter().map(|agent| agent.id.as_str()).collect::<Vec<_>>(), ["busy", "new", "old"]);
    }
}
