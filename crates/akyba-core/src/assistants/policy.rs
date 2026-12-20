//! What an assistant may do with each tool: allowed, held for the person's yes, or off. A tool's
//! default comes from its MCP hints (`readOnlyHint` allowed, `destructiveHint` off until you choose,
//! anything else held); the person's own choice always wins. A held call is kept exactly as the
//! model made it (`actions.json`) and made by Akyba itself when the person allows it, so nothing
//! waits on a person while an agent sits open.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::home::{read_json, write_json};

/// How long a held action waits for an answer before it expires.
pub const EXPIRES_AFTER: i64 = 24 * 3600;

/// One tool's policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Allow,
    Ask,
    Off,
}

/// Who set a policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetBy {
    /// From the tool's hints.
    #[default]
    Default,
    You,
}

/// A policy the person set for one tool of one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPolicy {
    pub server: String,
    pub tool: String,
    pub policy: Policy,
    #[serde(default)]
    pub set_by: SetBy,
    /// When, Unix seconds.
    #[serde(default)]
    pub at: i64,
}

/// What a server says of one of its tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "inputSchema")]
    pub input_schema: Value,
    /// Its hints: a server's claim, not a guarantee.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
}

impl Tool {
    /// A tool as `tools/list` gives it.
    #[must_use]
    pub fn from_listing(value: &Value) -> Option<Self> {
        let hint = |name: &str| value.pointer(&format!("/annotations/{name}")).and_then(Value::as_bool);
        Some(Self {
            name: value.get("name")?.as_str()?.to_owned(),
            description: value.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
            input_schema: value.get("inputSchema").cloned().unwrap_or_else(|| serde_json::json!({"type": "object"})),
            read_only: hint("readOnlyHint"),
            destructive: hint("destructiveHint"),
        })
    }
}

/// A tool's policy before anyone chose: read-only tools are allowed, destructive ones off, and
/// everything else (writes, sends, a tool with no hints) held for the person.
#[must_use]
pub fn default_policy(tool: &Tool) -> Policy {
    if tool.destructive == Some(true) {
        Policy::Off
    } else if tool.read_only == Some(true) {
        Policy::Allow
    } else {
        Policy::Ask
    }
}

/// The policy in force for `tool` of `server`: the person's choice, else the default.
#[must_use]
pub fn policy(chosen: &[ToolPolicy], server: &str, tool: &Tool) -> Policy {
    chosen
        .iter()
        .find(|chosen| chosen.server == server && chosen.tool == tool.name)
        .map_or_else(|| default_policy(tool), |chosen| chosen.policy)
}

/// Whether a source may use `tool`: only a tool that is allowed and reads, by its hint or the
/// person's choice. A source is called without a model and without asking, so it may never write.
#[must_use]
pub fn may_watch_with(chosen: &[ToolPolicy], server: &str, tool: &Tool) -> bool {
    let set = chosen.iter().find(|chosen| chosen.server == server && chosen.tool == tool.name);
    match set {
        Some(set) => set.policy == Policy::Allow && (set.set_by == SetBy::You || tool.read_only == Some(true)),
        None => default_policy(tool) == Policy::Allow,
    }
}

/// Sets the person's choice for one tool.
pub fn choose(chosen: &mut Vec<ToolPolicy>, server: &str, tool: &str, policy: Policy, now: i64) {
    chosen.retain(|old| !(old.server == server && old.tool == tool));
    chosen.push(ToolPolicy { server: server.to_owned(), tool: tool.to_owned(), policy, set_by: SetBy::You, at: now });
}

/// What a held action is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// A call held because its tool asks.
    Approval,
    /// A reply the assistant wrote; Send makes the call.
    Draft,
}

/// Where a held action stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionState {
    Waiting,
    Done,
    Failed,
    Denied,
    Expired,
}

/// A call held for the person, exactly as it would be made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: u64,
    pub kind: ActionKind,
    pub server: String,
    pub tool: String,
    pub arguments: Value,
    /// When it was held, Unix seconds.
    pub at: i64,
    pub state: ActionState,
    /// What the call answered, once made; in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Whether the assistant's next turn has been told how it went.
    #[serde(default)]
    pub told: bool,
}

/// The held actions in `actions.json`.
#[must_use]
pub fn load_actions(path: &Path) -> Vec<Action> {
    read_json(path).unwrap_or_default()
}

/// # Errors
/// When the file can't be written.
pub fn save_actions(path: &Path, actions: &[Action]) -> std::io::Result<()> {
    write_json(path, &actions)
}

/// Holds a call and answers its action.
pub fn hold(
    actions: &mut Vec<Action>,
    kind: ActionKind,
    server: &str,
    tool: &str,
    arguments: Value,
    now: i64,
) -> Action {
    let action = Action {
        id: actions.iter().map(|action| action.id).max().unwrap_or(0) + 1,
        kind,
        server: server.to_owned(),
        tool: tool.to_owned(),
        arguments,
        at: now,
        state: ActionState::Waiting,
        result: None,
        told: false,
    };
    actions.push(action.clone());
    action
}

/// Expires the actions that waited too long at `now`, and answers them.
pub fn expire(actions: &mut [Action], now: i64) -> Vec<Action> {
    actions
        .iter_mut()
        .filter(|action| action.state == ActionState::Waiting && now - action.at >= EXPIRES_AFTER)
        .map(|action| {
            action.state = ActionState::Expired;
            action.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str, annotations: &Value) -> Tool {
        Tool::from_listing(&json!({"name": name, "annotations": annotations})).expect("a tool")
    }

    #[test]
    fn defaults_come_from_hints_and_the_persons_choice_wins() {
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        let send = tool("send_reply", &json!({"readOnlyHint": false}));
        let silent = tool("do_something", &json!({}));
        let delete = tool("delete_thread", &json!({"destructiveHint": true, "readOnlyHint": false}));
        let mut chosen = Vec::new();
        assert_eq!(
            [&read, &send, &silent, &delete].map(|tool| policy(&chosen, "mail", tool)),
            [Policy::Allow, Policy::Ask, Policy::Ask, Policy::Off]
        );
        choose(&mut chosen, "mail", "send_reply", Policy::Allow, 5);
        choose(&mut chosen, "mail", "list_messages", Policy::Off, 6);
        assert_eq!(policy(&chosen, "mail", &send), Policy::Allow);
        assert_eq!(policy(&chosen, "mail", &read), Policy::Off);
        assert_eq!(policy(&chosen, "chat", &send), Policy::Ask, "another server's tool of the same name");
        assert_eq!(chosen.len(), 2, "one choice per tool");
    }

    #[test]
    fn a_source_watches_only_with_a_tool_that_reads() {
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        let send = tool("send_reply", &json!({}));
        let mut chosen = Vec::new();
        assert!(may_watch_with(&chosen, "mail", &read));
        assert!(!may_watch_with(&chosen, "mail", &send), "a write is never called without a model and a person");
        choose(&mut chosen, "mail", "send_reply", Policy::Allow, 1);
        assert!(may_watch_with(&chosen, "mail", &send), "the person says it only reads");
        choose(&mut chosen, "mail", "list_messages", Policy::Ask, 1);
        assert!(!may_watch_with(&chosen, "mail", &read));
    }

    #[test]
    fn a_held_call_is_kept_exactly_and_expires_after_a_day() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("actions.json");
        let mut actions = load_actions(&path);
        let arguments = json!({"to": "sam@example.com", "body": "On it: ABC-123."});
        let first = hold(&mut actions, ActionKind::Approval, "mail", "send_reply", arguments.clone(), 1000);
        let second = hold(&mut actions, ActionKind::Draft, "chat", "post_message", json!({}), 2000);
        assert_eq!((first.id, second.id), (1, 2));
        save_actions(&path, &actions).expect("saved");
        let mut actions = load_actions(&path);
        assert_eq!(actions[0].arguments, arguments);
        assert_eq!(expire(&mut actions, 1000 + EXPIRES_AFTER - 1), []);
        let expired = expire(&mut actions, 1000 + EXPIRES_AFTER);
        assert_eq!(expired.iter().map(|action| action.id).collect::<Vec<_>>(), [1]);
        assert_eq!(actions[1].state, ActionState::Waiting);
    }
}
