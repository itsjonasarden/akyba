//! A run of an agent's tool steps summed up in words, the way Claude Code itself sums them up: what
//! it read, ran, edited and used ("Read 5 files, ran 3 commands, edited 2 files"), how many failed,
//! and, while a step still runs, what it's doing now ("reading a file…"). The same for Claude Code,
//! Codex and Antigravity: each kind of step is read from the tool's name as each agent writes it,
//! and an MCP tool by the server it comes from. The phone says the same from the kind each turn
//! carries ([`Kind::name`], sent as the turn's `kind`).

use serde::{Deserialize, Serialize};

use crate::phone::conversation::{Call, Turn};

/// What a step did, as its summary counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Read,
    Edit,
    Write,
    Command,
    Search,
    WebSearch,
    Fetch,
    Agent,
    Plan,
    /// A tool from an MCP server, counted by its server.
    Mcp,
    Other,
}

impl Kind {
    /// Every kind but [`Self::Other`], which is what a name not among them is.
    const NAMED: [Self; 10] = [
        Self::Read,
        Self::Edit,
        Self::Write,
        Self::Command,
        Self::Search,
        Self::WebSearch,
        Self::Fetch,
        Self::Agent,
        Self::Plan,
        Self::Mcp,
    ];

    /// The kind of a step, by its tool's name as Claude Code, Codex or Antigravity writes it.
    #[must_use]
    pub fn of(tool: &str) -> Self {
        if mcp(tool).is_some() {
            return Self::Mcp;
        }
        match tool.to_ascii_lowercase().as_str() {
            "read" | "view" | "notebookread" | "read_file" | "view_file" | "view_file_outline" | "view_image" => {
                Self::Read
            }
            "edit"
            | "multiedit"
            | "apply_patch"
            | "notebookedit"
            | "replace_file_content"
            | "multi_replace_file_content" => Self::Edit,
            "write" | "create" | "write_file" | "write_to_file" => Self::Write,
            "bash" | "exec" | "shell" | "exec_command" | "local_shell" | "run_command" | "write_stdin"
            | "bashoutput" | "command_status" => Self::Command,
            "grep" | "glob" | "search" | "ls" | "grep_search" | "find_by_name" | "list_dir" | "codebase_search" => {
                Self::Search
            }
            "websearch" | "web_search" | "search_web" => Self::WebSearch,
            "webfetch" | "read_url_content" => Self::Fetch,
            "task" | "agent" => Self::Agent,
            "todowrite" | "update_plan" => Self::Plan,
            _ => Self::Other,
        }
    }

    /// The kind as the phone's protocol names it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Write => "write",
            Self::Command => "command",
            Self::Search => "search",
            Self::WebSearch => "web_search",
            Self::Fetch => "fetch",
            Self::Agent => "agent",
            Self::Plan => "plan",
            Self::Mcp => "mcp",
            Self::Other => "other",
        }
    }

    /// The kind a protocol name stands for; one this Akyba doesn't know is another tool.
    #[must_use]
    pub fn named(name: &str) -> Self {
        Self::NAMED.into_iter().find(|kind| kind.name() == name).unwrap_or(Self::Other)
    }

    /// What steps of this kind did, finished: "read 3 files". `server` names an MCP tool's.
    fn did(self, count: usize, server: &str) -> String {
        match self {
            Self::Read => format!("read {}", counted(count, "file")),
            Self::Edit => format!("edited {}", counted(count, "file")),
            Self::Write => format!("wrote {}", counted(count, "file")),
            Self::Command => format!("ran {}", counted(count, "command")),
            Self::Search => format!("searched {}", times(count)),
            Self::WebSearch => format!("searched the web {}", times(count)),
            Self::Fetch => format!("fetched {}", counted(count, "page")),
            Self::Agent => format!("started {}", counted(count, "agent")),
            Self::Plan if count == 1 => "updated the plan".to_owned(),
            Self::Plan => format!("updated the plan {}", times(count)),
            Self::Mcp => format!("used {server} {}", times(count)),
            Self::Other => format!("used {}", counted(count, "tool")),
        }
    }

    /// What steps of this kind are doing, still running: "reading a file".
    fn doing(self, count: usize, server: &str) -> String {
        match self {
            Self::Read => format!("reading {}", some(count, "a file", "files")),
            Self::Edit => format!("editing {}", some(count, "a file", "files")),
            Self::Write => format!("writing {}", some(count, "a file", "files")),
            Self::Command => format!("running {}", some(count, "a command", "commands")),
            Self::Search => "searching".to_owned(),
            Self::WebSearch => "searching the web".to_owned(),
            Self::Fetch => format!("fetching {}", some(count, "a page", "pages")),
            Self::Agent => format!("running {}", some(count, "an agent", "agents")),
            Self::Plan => "updating the plan".to_owned(),
            Self::Mcp => format!("using {server}"),
            Self::Other => format!("using {}", some(count, "a tool", "tools")),
        }
    }

    /// Whether steps of this kind are counted by the files they touched rather than one by one: two
    /// edits to one file edited one file.
    fn counts_files(self) -> bool {
        matches!(self, Self::Read | Self::Edit | Self::Write)
    }
}

/// "1 file", "3 files".
fn counted(count: usize, thing: &str) -> String {
    if count == 1 { format!("1 {thing}") } else { format!("{count} {thing}s") }
}

/// "once", "3 times".
fn times(count: usize) -> String {
    if count == 1 { "once".to_owned() } else { format!("{count} times") }
}

/// "a file", "3 files".
fn some(count: usize, one: &str, many: &str) -> String {
    if count == 1 { one.to_owned() } else { format!("{count} {many}") }
}

/// The server an MCP tool comes from, as people know it, and the tool's own name without the server's
/// again in front (ClickUp's `clickup_get_task` is `get_task`), from Claude Code's and Codex's
/// `mcp__<server>__<tool>`.
#[must_use]
pub fn mcp(tool: &str) -> Option<(String, String)> {
    let (server, name) = tool.strip_prefix("mcp__")?.split_once("__")?;
    let server = server_name(server);
    let again = format!("{}_", server.to_lowercase().replace(' ', "_"));
    let name = name
        .get(..again.len())
        .filter(|start| start.eq_ignore_ascii_case(&again))
        .map_or(name, |_| &name[again.len()..]);
    Some((server, name.to_owned()))
}

/// A server's name as people know it: a connector's without its `claude_ai_`, a plugin's without
/// the plugin (`plugin_akyba_simulator` is `simulator`), its underscores as spaces.
#[must_use]
pub fn server_name(server: &str) -> String {
    let own = server
        .strip_prefix("claude_ai_")
        .or_else(|| server.strip_prefix("plugin_").and_then(|rest| rest.split_once('_')).map(|(_, own)| own))
        .unwrap_or(server);
    own.replace('_', " ")
}

/// A run of steps summed up: its words, and how many of its steps failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// What they did, by kind in the order each first came, then what's still running: "Read 5
    /// files, ran 3 commands, running a command…".
    pub words: String,
    pub failed: usize,
}

/// One kind of step counted: the files it touched, and its steps.
struct Counted {
    kind: Kind,
    server: String,
    files: Vec<String>,
    steps: usize,
}

impl Counted {
    fn count(&self) -> usize {
        if self.kind.counts_files() { self.files.len() } else { self.steps }
    }
}

/// The `calls` counted by kind (and an MCP tool's by server), in the order each kind first came.
fn tally<'a>(calls: impl Iterator<Item = &'a Call>) -> Vec<Counted> {
    let mut counted: Vec<Counted> = Vec::new();
    for call in calls {
        let kind = Kind::named(call.kind);
        let server = call.server.clone().unwrap_or_default();
        let at = counted.iter().position(|one| one.kind == kind && one.server == server).unwrap_or_else(|| {
            counted.push(Counted { kind, server, files: Vec::new(), steps: 0 });
            counted.len() - 1
        });
        let one = &mut counted[at];
        one.steps += 1;
        let file = call.path.clone().unwrap_or_else(|| call.title.clone());
        if !one.files.contains(&file) {
            one.files.push(file);
        }
    }
    counted
}

/// The steps among `turns` summed up; the turns that aren't steps are left out.
#[must_use]
pub fn summary(turns: &[Turn]) -> Summary {
    let calls: Vec<&Call> = turns.iter().filter_map(|turn| turn.call.as_ref()).collect();
    let done = tally(calls.iter().copied().filter(|call| call.status != "running"));
    let running = tally(calls.iter().copied().filter(|call| call.status == "running"));
    let mut parts: Vec<String> = done.iter().map(|one| one.kind.did(one.count(), &one.server)).collect();
    parts.extend(running.iter().map(|one| one.kind.doing(one.steps, &one.server)));
    let mut words = parts.join(", ");
    if !running.is_empty() {
        words.push('…');
    }
    if let Some(first) = words.chars().next() {
        words = first.to_uppercase().chain(words.chars().skip(1)).collect();
    }
    Summary { words, failed: calls.iter().filter(|call| call.status == "error").count() }
}

/// How a run of steps shows until it's opened or closed by hand: one line that sums it up, or every
/// step. One setting, on the Mac and on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shown {
    #[default]
    Collapsed,
    Expanded,
}

impl Shown {
    /// Whether a run shows its steps: as the person opened or closed it, else as the setting says.
    #[must_use]
    pub fn open(self, chosen: Option<bool>) -> bool {
        chosen.unwrap_or(self == Self::Expanded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::conversation;

    fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
        text.lines().map(str::to_owned)
    }

    #[test]
    fn claude_steps_in_words_with_its_failures_and_what_still_runs() {
        let transcript = r#"{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/code/acme-web/src/login.ts"}},{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/code/acme-web/src/login.test.ts"}}]}}
{"type":"user","uuid":"r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"…"},{"type":"tool_result","tool_use_id":"t2","content":"…"}]}}
{"type":"assistant","uuid":"a2","message":{"content":[{"type":"tool_use","id":"t3","name":"Read","input":{"file_path":"/code/acme-web/src/login.ts"}},{"type":"tool_use","id":"t4","name":"Bash","input":{"command":"pnpm test login"}}]}}
{"type":"user","uuid":"r2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t3","content":"…"},{"type":"tool_result","tool_use_id":"t4","is_error":true,"content":"1 failed"}]}}
{"type":"assistant","uuid":"a3","message":{"content":[{"type":"tool_use","id":"t5","name":"Edit","input":{"file_path":"/code/acme-web/src/login.ts","old_string":"a","new_string":"b"}},{"type":"tool_use","id":"t6","name":"mcp__claude_ai_ClickUp__clickup_get_task","input":{"task_id":"ABC-123"}},{"type":"tool_use","id":"t7","name":"mcp__claude_ai_ClickUp__clickup_update_task","input":{"task_id":"ABC-123"}}]}}
{"type":"user","uuid":"r3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t5","content":"ok"},{"type":"tool_result","tool_use_id":"t6","content":"{}"},{"type":"tool_result","tool_use_id":"t7","content":"{}"}]}}
{"type":"assistant","uuid":"a4","message":{"content":[{"type":"tool_use","id":"t8","name":"Write","input":{"file_path":"/code/acme-web/src/trim.ts","content":"x"}}]}}"#;
        let turns = conversation::claude(lines(transcript));
        assert_eq!(
            summary(&turns),
            Summary {
                words: "Read 2 files, ran 1 command, edited 1 file, used ClickUp 2 times, writing a file…".into(),
                failed: 1,
            }
        );
        // An MCP tool's line names its server.
        assert_eq!(turns[5].text, "ClickUp: get_task");
        // Once the file is written, all of it is done.
        let written = r#"{"type":"user","uuid":"r4","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t8","content":"ok"}]}}"#;
        let done = conversation::claude(lines(&format!("{transcript}\n{written}")));
        assert_eq!(
            summary(&done).words,
            "Read 2 files, ran 1 command, edited 1 file, used ClickUp 2 times, wrote 1 file"
        );
    }

    #[test]
    fn codex_steps_in_the_same_words() {
        let rollout = r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","call_id":"k1","arguments":"{\"command\":[\"bash\",\"-lc\",\"pnpm test login\"]}"}}
{"type":"response_item","payload":{"type":"function_call_output","call_id":"k1","output":"{\"output\":\"1 failed\",\"metadata\":{\"exit_code\":1}}"}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"k2","input":"*** Begin Patch\n*** Update File: src/login.ts\n@@\n-a\n+b\n*** End Patch"}}
{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"k2","output":"Exit code: 0\nOutput:\nSuccess."}}
{"type":"response_item","payload":{"type":"function_call","name":"mcp__github__get_issue","call_id":"k3","arguments":"{\"number\":12}"}}
{"type":"response_item","payload":{"type":"function_call_output","call_id":"k3","output":"{}"}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"k4","input":"text(await tools.exec_command({cmd:\"pnpm test\"}));\n"}}"#;
        let turns = conversation::codex(lines(rollout));
        assert_eq!(
            summary(&turns),
            Summary { words: "Ran 1 command, edited 1 file, used github once, running a command…".into(), failed: 1 }
        );
    }

    #[test]
    fn antigravity_steps_in_the_same_words() {
        let transcript = r#"{"step_index":1,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"ls src\""}},{"name":"view_file","args":{"AbsolutePath":"\"/code/acme-web/src/orders.ts\""}}]}
{"step_index":2,"type":"GENERIC","exit_code":0,"content":"Command output:\norders.ts"}
{"step_index":3,"type":"GENERIC","content":"…"}
{"step_index":4,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"call_mcp_tool","args":{"ServerName":"\"linear\"","ToolName":"\"get_issue\"","Arguments":"{}"}},{"name":"write_file","args":{"Content":"\"hi\"","Path":"\"/code/acme-web/notes.txt\""}}]}
{"step_index":5,"type":"GENERIC","content":"{}"}
{"step_index":6,"type":"GENERIC","exit_code":1,"content":"Permission denied"}"#;
        let (turns, _) = conversation::antigravity(lines(transcript));
        assert_eq!(
            summary(&turns),
            Summary { words: "Ran 1 command, read 1 file, used linear once, wrote 1 file".into(), failed: 1 }
        );
        assert_eq!(turns[2].text, "linear: get_issue");
    }

    #[test]
    fn a_run_that_has_only_started_says_what_its_doing() {
        let call = r#"{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"t1","name":"Grep","input":{"pattern":"trim"}},{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"email"}}]}}"#;
        assert_eq!(summary(&conversation::claude(lines(call))).words, "Searching…");
        let tools = r#"{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"t1","name":"REPL","input":{}},{"type":"tool_use","id":"t2","name":"mcp__plugin_akyba_simulator__tap","input":{}}]}}"#;
        assert_eq!(summary(&conversation::claude(lines(tools))).words, "Using a tool, using simulator…");
    }
}
