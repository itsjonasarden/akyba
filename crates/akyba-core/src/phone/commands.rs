//! The slash commands a pane's agent takes, for the phone to offer: Claude Code's as it reports
//! them itself (its built-ins, the project's and your commands, skills and plugins), Codex's
//! built-ins. The phone types the one picked into the pane.

use serde::Serialize;
use serde_json::Value;

/// A command, with its leading slash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Command {
    pub name: String,
    pub description: String,
    /// `builtin`, `project`, `user` or `plugin`.
    pub source: &'static str,
}

/// What asks Claude Code for its commands: the `initialize` control request its SDK sends, on
/// stdin of `claude -p --input-format stream-json --output-format stream-json`. It's answered
/// at once, with no model call.
pub const CLAUDE_ASK: &str =
    r#"{"type":"control_request","request_id":"akyba-commands","request":{"subtype":"initialize"}}"#;

/// The commands in Claude Code's answer to [`CLAUDE_ASK`] (a line of its output), or `None` when
/// the line isn't that answer. Internal ones (`__…`) are left out.
pub fn claude(line: &str) -> Option<Vec<Command>> {
    let message: Value = serde_json::from_str(line).ok()?;
    if message.get("type").and_then(Value::as_str) != Some("control_response") {
        return None;
    }
    let response = message.get("response")?;
    let response = response.get("response").unwrap_or(response);
    let listed = response.get("commands")?.as_array()?;
    Some(
        listed
            .iter()
            .filter_map(|command| {
                let name = command.get("name")?.as_str()?;
                if name.starts_with("__") {
                    return None;
                }
                let mut description = command.get("description").and_then(Value::as_str).unwrap_or_default().to_owned();
                let ending = command.get("descriptionEnding").and_then(Value::as_str).unwrap_or_default();
                let source = if command.get("builtin").and_then(Value::as_bool) == Some(true) {
                    "builtin"
                } else if ending.contains("project") {
                    "project"
                } else if ending.contains("user") {
                    "user"
                } else if description.starts_with('(') {
                    "plugin"
                } else {
                    "user"
                };
                if let Some(kept) = description.strip_suffix(ending) {
                    description = kept.trim_end().to_owned();
                }
                Some(Command { name: format!("/{name}"), description, source })
            })
            .collect(),
    )
}

/// Codex's built-in commands, in the order its popup shows them: `tui/src/slash_command.rs` of
/// Codex 0.174.0, as a release build shows them (no `rollout`, `test-approval`), without its two
/// debugging commands. Each description is in the installed binary. Saved prompts live in Codex's
/// own `/presets`; there's no folder of them to list.
const CODEX: &[(&str, &str)] = &[
    ("model", "choose what model and reasoning effort to use"),
    ("presets", "run or save reusable prompts and slash commands"),
    ("daybreak", "turn Daybreak on or off"),
    ("ide", "include current selection, open files, and other context from your IDE"),
    ("permissions", "choose what Codex is allowed to do"),
    ("keymap", "remap TUI shortcuts"),
    ("vim", "toggle Vim mode for the composer"),
    ("setup-default-sandbox", "set up elevated agent sandbox"),
    ("experimental", "toggle experimental features"),
    ("approve", "approve one retry of a recent auto-review denial"),
    ("memories", "configure memory use and generation"),
    ("skills", "use skills to improve how Codex performs specific tasks"),
    ("import", "import setup, this project, and recent chats from Claude Code"),
    ("hooks", "view and manage lifecycle hooks"),
    ("review", "review my current changes and find issues"),
    ("rename", "rename the current thread"),
    ("new", "start a new chat during a conversation"),
    ("archive", "archive this session"),
    ("delete", "permanently delete this session"),
    ("resume", "resume a saved chat"),
    ("fork", "fork the current chat"),
    ("worktree", "start or continue a conversation in a new worktree"),
    ("app", "continue this session in the Desktop app"),
    ("init", "create an AGENTS.md file with instructions for Codex"),
    ("compact", "summarize conversation to prevent hitting the context limit"),
    ("config", "configure Codex preferences"),
    ("recap", "summarize the current conversation now"),
    ("plan", "switch to Plan mode"),
    ("voice", "start or stop voice; use /voice settings to choose a voice"),
    ("goal", "set or view the goal for a long-running task"),
    ("agents", "open the agent command center"),
    ("side", "start a side conversation"),
    ("btw", "start a side conversation"),
    ("copy", "copy the last response or part of it"),
    ("export", "export the conversation as markdown"),
    ("raw", "toggle raw scrollback mode for copy-friendly terminal selection"),
    ("tui", "choose the TUI mode for the next launch"),
    ("diff", "show git diff (including untracked files)"),
    ("mention", "mention a file"),
    ("status", "show current session configuration and token usage"),
    ("daemon", "Manage the local background server"),
    ("rc", "manage remote control for the local background server"),
    ("warnings", "view retained warnings and diagnostic details"),
    ("cd", "change the current working directory"),
    ("pwd", "show the current working directory"),
    ("usage", "view account usage or use a usage limit reset"),
    ("debug-config", "show config layers and requirement sources for debugging"),
    ("title", "configure which items appear in the terminal title"),
    ("statusline", "configure which items appear in the status line"),
    ("theme", "choose a syntax highlighting theme"),
    ("pets", "choose or hide the terminal pet"),
    ("mcp", "list MCP tools; /mcp verbose or /mcp login <name> [--environment <id>]"),
    ("apps", "manage apps"),
    ("plugins", "browse plugins"),
    ("logout", "log out of Codex"),
    ("quit", "exit Codex"),
    ("exit", "exit Codex"),
    ("feedback", "send logs to maintainers or save a ZIP"),
    ("ps", "list background terminals"),
    ("stop", "stop all background terminals"),
    ("clear", "clear the terminal and start a new chat"),
    ("subagents", "switch between this session's subagents"),
];

pub fn codex() -> Vec<Command> {
    CODEX
        .iter()
        .map(|(name, description)| Command {
            name: format!("/{name}"),
            description: (*description).to_owned(),
            source: "builtin",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claudes_commands_and_where_each_comes_from() {
        let answer = r#"{"type":"control_response","response":{"subtype":"success","request_id":"akyba-commands","response":{"commands":[
            {"name":"compact","description":"Free up context by summarizing the conversation so far","argumentHint":"<optional instructions>","builtin":true},
            {"name":"start","description":"Start work on a ticket (project)","argumentHint":"","descriptionEnding":" (project)"},
            {"name":"tidy","description":"Tidy the branch (user)","argumentHint":"","descriptionEnding":" (user)"},
            {"name":"acme:deploy","description":"(acme) Deploy the preview","argumentHint":""},
            {"name":"__internal","description":"","builtin":true}
        ]}}}"#;
        let found = claude(&answer.replace('\n', "")).expect("the answer");
        let short: Vec<(&str, &str, &str)> =
            found.iter().map(|command| (command.name.as_str(), command.source, command.description.as_str())).collect();
        assert_eq!(
            short,
            [
                ("/compact", "builtin", "Free up context by summarizing the conversation so far"),
                ("/start", "project", "Start work on a ticket"),
                ("/tidy", "user", "Tidy the branch"),
                ("/acme:deploy", "plugin", "(acme) Deploy the preview"),
            ]
        );
        assert_eq!(claude(r#"{"type":"system","subtype":"init"}"#), None);
    }

    #[test]
    fn codex_lists_its_built_ins_in_its_own_order() {
        let found = codex();
        assert_eq!(found[0].name, "/model");
        assert!(found.iter().any(|command| command.name == "/review"));
        assert!(!found.iter().any(|command| command.name.contains("debug-m")));
    }
}
