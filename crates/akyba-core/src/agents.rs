//! The coding agents Akyba runs in its panes, Claude Code, Codex and Antigravity, and what differs
//! between them:
//! the program, how it starts with a first message, how a session resumes, where it keeps its
//! sessions. Which of them a Mac has is found, not set: on the login `PATH`, and logged in.

pub mod accounts;
pub mod activity;
pub mod antigravity_sessions;
pub mod antigravity_usage;
pub mod best_of;
pub mod choices;
pub mod codex_sessions;
pub mod codex_usage;
pub mod conversation;
pub mod instructions;
pub mod limit_switch;
pub mod limits;
pub mod models;
pub mod past_sessions;
pub mod prompts;
pub mod routines;
pub mod session_name;
pub mod session_usage;
pub mod state;
pub mod steps;
pub mod usage;
pub mod waiting;
pub mod workplace;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::channel::Channel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Agent {
    /// What Akyba ran before it knew others, and what anything saved before then was.
    #[default]
    Claude,
    Codex,
    Antigravity,
}

impl Agent {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Antigravity];

    /// Its name, as people know it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }

    /// The program that runs it, as typed and as the process is named.
    #[must_use]
    pub fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
        }
    }

    /// The agent a process is, by its name.
    #[must_use]
    pub fn of_program(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.program() == name.trim_start_matches('-'))
    }

    /// The agent a command starts, by its first word.
    #[must_use]
    pub fn of_command(command: &str) -> Option<Self> {
        command.split_whitespace().next().and_then(Self::of_program)
    }

    /// The command that starts it in a pane, with `prompt` as its first message when there is one,
    /// quoted for the shell by `quote`.
    #[must_use]
    pub fn start(self, prompt: Option<&str>, quote: impl Fn(&str) -> String) -> String {
        self.start_on(None, prompt, quote)
    }

    /// The same, on `model` (one of `models::of`'s ids) when one is chosen, else the agent's
    /// default. All three take `--model` before the first message.
    #[must_use]
    pub fn start_on(self, model: Option<&str>, prompt: Option<&str>, quote: impl Fn(&str) -> String) -> String {
        let program = match model.map(str::trim).filter(|model| !model.is_empty()) {
            Some(model) => format!("{} --model {}", self.program(), quote(model)),
            None => self.program().to_owned(),
        };
        match (self, prompt) {
            // Antigravity takes a first message that keeps the session open with `-i`.
            (Self::Antigravity, Some(prompt)) => format!("{program} -i {}", quote(prompt)),
            (_, Some(prompt)) => format!("{program} {}", quote(prompt)),
            (_, None) => program,
        }
    }

    /// The command that resumes `session` in the folder it ran in.
    #[must_use]
    pub fn resume(self, session: &str) -> String {
        match self {
            Self::Claude => format!("claude --resume {session}"),
            Self::Codex => format!("codex resume {session}"),
            Self::Antigravity => format!("agy --conversation {session}"),
        }
    }

    /// The same, with `prompt` as the session's next message.
    #[must_use]
    pub fn resume_with(self, session: &str, prompt: &str, quote: impl Fn(&str) -> String) -> String {
        match self {
            Self::Antigravity => format!("{} -i {}", self.resume(session), quote(prompt)),
            Self::Claude | Self::Codex => format!("{} {}", self.resume(session), quote(prompt)),
        }
    }

    /// The keys that answer its permission prompt, allowing or refusing: Claude Code's highlighted
    /// "Yes" and Escape; Codex's `y` and `d` (deny).
    #[must_use]
    pub fn answer_keys(self, allow: bool) -> &'static [u8] {
        match (self, allow) {
            (Self::Codex, true) => b"y",
            (Self::Codex, false) => b"d",
            // Antigravity's cursor starts on "Yes", as Claude Code's does.
            (Self::Claude | Self::Antigravity, true) => b"\r",
            (Self::Claude | Self::Antigravity, false) => b"\x1b",
        }
    }

    /// What starting it on an issue runs, before a project chooses its own: Claude Code names its
    /// session after the issue (`-n`); Codex has no such flag.
    #[must_use]
    pub fn ticket_command(self) -> &'static str {
        match self {
            Self::Claude => "claude -n {issue}",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
        }
    }

    /// Where it keeps its settings and sessions: `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or
    /// `AKYBA_ANTIGRAVITY_HOME` when set, else `~/.claude`, `~/.codex` or `~/.gemini/antigravity-cli`.
    #[must_use]
    pub fn home(self) -> Option<PathBuf> {
        let (variable, folder) = match self {
            Self::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
            Self::Codex => ("CODEX_HOME", ".codex"),
            // Antigravity has no variable of its own; this one, Akyba's, points tests at made-up
            // sessions.
            Self::Antigravity => ("AKYBA_ANTIGRAVITY_HOME", ".gemini/antigravity-cli"),
        };
        std::env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(folder)))
    }

    /// The command that says whether it's logged in, without starting a session.
    fn login_check(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["auth", "status"],
            Self::Codex => &["login", "status"],
            Self::Antigravity => &["login", "--status"],
        }
    }

    /// Whether its login check says it's logged in: Claude Code answers JSON with `loggedIn`, Codex
    /// a sentence (`Logged in using ChatGPT`) and success.
    #[must_use]
    pub fn logged_in_from(self, output: &str, success: bool) -> bool {
        match self {
            // The JSON comes first; a warning on stderr may follow it.
            Self::Claude => serde_json::Deserializer::from_str(output)
                .into_iter::<serde_json::Value>()
                .next()
                .and_then(Result::ok)
                .and_then(|status| status.get("loggedIn")?.as_bool())
                .unwrap_or(false),
            Self::Codex => success && output.contains("Logged in"),
            // Its status check answers by its exit code alone.
            Self::Antigravity => success,
        }
    }
}

/// The Codex profile Akyba starts its Codex sessions with (`codex -p akyba`), layered on the
/// person's own `config.toml`: Codex sends its notifications to the terminal (OSC 9) whatever the
/// terminal, and, when `notify` is the program given (the person has none of their own), runs it as
/// each turn ends with the session's id and last answer.
///
/// Akyba Test writes one of its own, so the released app's never names a program inside it.
#[must_use]
pub fn codex_profile_name(channel: Channel) -> &'static str {
    channel.slug()
}

/// What Codex shows under its prompt with Akyba's status line on: its own items, as `/statusline`
/// would set them.
pub const CODEX_STATUS_LINE: [&str; 6] =
    ["model-with-reasoning", "current-dir", "git-branch", "context-used", "five-hour-limit", "weekly-limit"];

/// Akyba's settings set in the profile file `existing` (empty for a new one): `notify` when given,
/// Codex's notifications to the terminal, and its status line when `status_line`. Everything else
/// stays as it is: Codex keeps its own choices in the profile it runs with (the folders you trust
/// in a session Akyba started, for one), and those must outlast Akyba's next start.
#[must_use]
pub fn codex_profile(existing: &str, notify: Option<&str>, status_line: bool) -> String {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let mut profile = existing.parse::<DocumentMut>().unwrap_or_default();
    if profile.is_empty() {
        profile.decor_mut().set_prefix(
            "# Akyba's profile for the Codex sessions it starts (codex -p akyba), over your config.toml.\n\
             # Akyba sets notify and [tui]'s notification_method, notification_condition and status_line\n\
             # as it starts; anything else here is kept.\n",
        );
    }
    match notify {
        Some(program) => profile["notify"] = value(Array::from_iter([program])),
        None => {
            profile.remove("notify");
        }
    }
    if !profile.contains_table("tui") {
        profile.insert("tui", Item::Table(Table::new()));
    }
    let tui = &mut profile["tui"];
    tui["notification_method"] = value("osc9");
    tui["notification_condition"] = value("always");
    if status_line {
        tui["status_line"] = value(Array::from_iter(CODEX_STATUS_LINE));
    } else if let Some(table) = tui.as_table_mut() {
        table.remove("status_line");
    }
    profile.to_string()
}

/// `command` with Akyba's Codex profile when it starts Codex without a profile of its own: after
/// `codex` (`codex -p akyba 'Fix the login'`, `codex -p akyba resume …`).
#[must_use]
pub fn with_codex_profile(command: &str) -> String {
    let Some(rest) = command.strip_prefix("codex") else { return command.to_owned() };
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return command.to_owned();
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    let has_profile = words.iter().any(|word| *word == "-p" || word.starts_with("--profile"));
    let profile = if has_profile { String::new() } else { format!(" -p {}", codex_profile_name(Channel::current())) };
    // Inline, as Codex used to draw: in its alternate screen it takes no mouse, so a pane's wheel
    // can only send arrow keys, which step through earlier prompts instead of scrolling. Inline,
    // what it said stays in the pane's own scrollback, and the wheel scrolls that.
    let inline = if words.contains(&"--no-alt-screen") { "" } else { " --no-alt-screen" };
    format!("codex{profile}{inline}{rest}")
}

/// `command`, which starts Codex with the test app's profile, for an account borrowed from the
/// released app: its folder has only that app's profile, and nothing is added there. That one's
/// hooks find the pane they run in by its environment, so they reach this app. Without it either
/// (`there` is false), Codex starts with no profile.
#[must_use]
pub fn with_released_profile(command: &str, there: bool) -> String {
    let own = format!(" -p {}", codex_profile_name(Channel::Test));
    let released = if there { format!(" -p {}", codex_profile_name(Channel::Released)) } else { String::new() };
    command.replacen(&own, &released, 1)
}

/// `command`, which starts an agent as Akyba writes it (`claude …`, `codex -p akyba resume …`),
/// started with `own` instead: the person's own command for that agent, an alias such as `cdsk`.
/// Akyba keeps writing the agent's own name until the last moment, so it can still tell which
/// agent a command starts. Anything else, or an empty `own`, is left as it is.
#[must_use]
pub fn with_own_command(command: &str, own: &str) -> String {
    let own = own.trim();
    let Some(agent) = Agent::of_command(command) else { return command.to_owned() };
    match command.strip_prefix(agent.program()) {
        Some(rest) if !own.is_empty() && (rest.is_empty() || rest.starts_with(' ')) => format!("{own}{rest}"),
        _ => command.to_owned(),
    }
}

/// What Codex's `notify` program gets as a turn ends (`agent-turn-complete`), as the hook input
/// Akyba reads from Claude Code: a `Stop` with the session's id, its folder and its last answer.
/// The turn Codex runs on the side to name a thread (its answer `{"title": …}`) is none of the
/// session's: it has a thread of its own that keeps no rollout, and taken as the pane's session it
/// hid the conversation from phones until the next real turn ended.
#[must_use]
pub fn codex_turn_as_hook(notification: &serde_json::Value) -> Option<serde_json::Value> {
    if notification.get("type").and_then(serde_json::Value::as_str) != Some("agent-turn-complete") {
        return None;
    }
    let answer = notification.get("last-assistant-message").and_then(serde_json::Value::as_str).unwrap_or_default();
    if names_the_thread(answer) {
        return None;
    }
    Some(serde_json::json!({
        "hook_event_name": "Stop",
        "session_id": notification.get("thread-id")?,
        "cwd": notification.get("cwd"),
        "last_assistant_message": notification.get("last-assistant-message"),
    }))
}

/// Whether a Codex answer is its side request's name for the thread: a JSON object with a title and
/// nothing else.
fn names_the_thread(answer: &str) -> bool {
    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(answer.trim())
        .is_ok_and(|object| object.len() == 1 && object.get("title").is_some_and(serde_json::Value::is_string))
}

/// The profile file `profile` with Akyba's simulator tools in it (`[mcp_servers.simulator]`), `mcp`
/// being Akyba's MCP server; without one, without them. Codex starts a server with a bare
/// environment, so the two variables that tell it which window and pane it serves are passed on.
#[must_use]
pub fn codex_with_simulator(profile: &str, mcp: Option<&str>) -> String {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let mut document = profile.parse::<DocumentMut>().unwrap_or_default();
    match mcp {
        Some(program) => {
            if !document.contains_table("mcp_servers") {
                let mut servers = Table::new();
                servers.set_implicit(true);
                document.insert("mcp_servers", Item::Table(servers));
            }
            let mut server = Table::new();
            server["command"] = value(program);
            server["env_vars"] = value(Array::from_iter(["AKYBA_SOCKET", "AKYBA_PANE_ID"]));
            // Installing an app can take a minute.
            server["tool_timeout_sec"] = value(150);
            document["mcp_servers"][crate::machines::simulator::SERVER] = Item::Table(server);
        }
        None => {
            if let Some(servers) = document.get_mut("mcp_servers").and_then(Item::as_table_mut) {
                servers.remove(crate::machines::simulator::SERVER);
            }
        }
    }
    document.to_string()
}

/// The settings Akyba gives each Antigravity session it starts, for that session only (`agy
/// --settings`, never saved): its title command, `title`, which tells Akyba what the session is
/// doing, and drawing inline, so the session's history stays in the pane's scrollback and the
/// wheel scrolls it.
#[must_use]
pub fn antigravity_settings(title: Option<&str>) -> String {
    let mut settings = serde_json::json!({ "altScreenMode": "never" });
    if let Some(title) = title {
        settings["title"] = serde_json::json!({ "type": "command", "command": title });
    }
    settings.to_string()
}

/// `command` with Antigravity's session settings, when it starts Antigravity (`agy …`) and doesn't
/// give settings of its own.
#[must_use]
pub fn with_antigravity_settings(command: &str, settings: &str) -> String {
    let Some(rest) = command.strip_prefix("agy") else { return command.to_owned() };
    if !(rest.is_empty() || rest.starts_with(' ')) || rest.split_whitespace().any(|word| word == "--settings") {
        return command.to_owned();
    }
    format!("agy --settings '{}'{rest}", settings.replace('\'', "'\\''"))
}

/// What an Antigravity session says about itself (the input of its title command), as the hook
/// it amounts to: waiting for a confirmation is a `PermissionRequest`, working a `PostToolUse`,
/// idle after a turn a `Stop`, idle before the first a `SessionStart`. With it go the
/// conversation (`session_id`) and its transcript, which Antigravity keeps in its home folder,
/// `home`. Nothing else of what it says (the account, for one) is kept.
#[must_use]
pub fn antigravity_state_as_hook(state: &serde_json::Value, home: Option<&Path>) -> Option<serde_json::Value> {
    use serde_json::Value;
    let field = |name: &str| state.get(name).and_then(Value::as_str).unwrap_or_default();
    let conversation = field("conversation_id");
    let event = if state.get("tool_confirmation_pending").and_then(Value::as_bool) == Some(true) {
        "PermissionRequest"
    } else {
        match field("agent_state") {
            "working" | "tool_use" | "reviewing" => "PostToolUse",
            "idle" if conversation.is_empty() => "SessionStart",
            "idle" => "Stop",
            _ => return None,
        }
    };
    let transcript = home.filter(|_| !conversation.is_empty()).map(|home| {
        home.join("brain")
            .join(conversation)
            .join(".system_generated/logs/transcript.jsonl")
            .to_string_lossy()
            .into_owned()
    });
    Some(serde_json::json!({
        "hook_event_name": event,
        "session_id": (!conversation.is_empty()).then_some(conversation),
        "transcript_path": transcript,
        "tool_name": "Antigravity",
        "session_title": state.get("conversation_title"),
    }))
}

/// What Akyba found of an agent on this Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub agent: Agent,
    /// Its program is on the login `PATH`.
    pub installed: bool,
    /// It says it's logged in, so it can run.
    pub logged_in: bool,
}

impl Found {
    /// Installed and logged in: an agent Akyba can start.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.installed && self.logged_in
    }
}

/// Finds each agent with `path` as the `PATH` (the login shell's: Akyba started from Finder has
/// little of its own). Runs their login checks, which take a moment: off the main thread.
#[must_use]
pub fn detect(path: &str) -> Vec<Found> {
    Agent::ALL
        .into_iter()
        .map(|agent| {
            let output = Command::new(agent.program()).args(agent.login_check()).env("PATH", path).output();
            match output {
                Ok(output) => {
                    // Codex says it on stderr, Claude Code on stdout.
                    let said = [output.stdout, output.stderr].concat();
                    Found {
                        agent,
                        installed: true,
                        logged_in: agent.logged_in_from(&String::from_utf8_lossy(&said), output.status.success()),
                    }
                }
                Err(_) => Found { agent, installed: false, logged_in: false },
            }
        })
        .collect()
}

/// The agent a new pane starts: the one chosen last when it's ready, else the first ready one, else
/// Claude Code (whose missing program the shell then reports).
#[must_use]
pub fn pick(found: &[Found], last: Option<Agent>) -> Agent {
    let ready = |agent: Agent| found.iter().any(|found| found.agent == agent && found.ready());
    last.filter(|agent| ready(*agent))
        .or_else(|| Agent::ALL.into_iter().find(|agent| ready(*agent)))
        .unwrap_or(Agent::Claude)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(text: &str) -> String {
        format!("'{text}'")
    }

    #[test]
    fn starts_and_resumes_each_agent() {
        assert_eq!(Agent::Claude.start(Some("Fix the login"), quote), "claude 'Fix the login'");
        assert_eq!(Agent::Codex.start(Some("Fix the login"), quote), "codex 'Fix the login'");
        assert_eq!(Agent::Codex.start(None, quote), "codex");
        assert_eq!(Agent::Claude.resume("0b6f7c2e"), "claude --resume 0b6f7c2e");
        assert_eq!(Agent::Codex.resume("019d7c54"), "codex resume 019d7c54");
        assert_eq!(Agent::of_program("-codex"), Some(Agent::Codex));
        assert_eq!(Agent::of_command("claude -n ABC-123"), Some(Agent::Claude));
        assert_eq!(Agent::of_command("aider"), None);
        assert_eq!(Agent::Codex.answer_keys(true), b"y");
        assert_eq!(Agent::Claude.answer_keys(false), b"\x1b");
    }

    #[test]
    fn starts_an_agent_with_the_persons_own_command() {
        assert_eq!(with_own_command("claude --resume 0b6f7c2e", "cdsk"), "cdsk --resume 0b6f7c2e");
        assert_eq!(with_own_command("claude", " cdsk "), "cdsk");
        assert_eq!(with_own_command("codex -p akyba 'Fix it'", "cx --yolo"), "cx --yolo -p akyba 'Fix it'");
        assert_eq!(with_own_command("claude 'Fix it'", ""), "claude 'Fix it'");
        assert_eq!(with_own_command("aider 'Fix it'", "cdsk"), "aider 'Fix it'");
    }

    #[test]
    fn antigravity_says_what_it_does_through_its_title_command() {
        let settings = antigravity_settings(Some("/Applications/Akyba.app/Contents/Resources/plugin/bin/agy-title"));
        assert!(settings.contains("\"altScreenMode\":\"never\""));
        assert_eq!(with_antigravity_settings("agy -i 'Fix it'", "{\"a\":1}"), "agy --settings '{\"a\":1}' -i 'Fix it'");
        assert_eq!(with_antigravity_settings("agy --settings x", "{}"), "agy --settings x", "its own stay");
        assert_eq!(with_antigravity_settings("agyx", "{}"), "agyx");
        let home = Path::new("/Users/sam/.gemini/antigravity-cli");
        let state = |json: &str| {
            antigravity_state_as_hook(&serde_json::from_str(json).expect("json"), Some(home))
                .map(|hook| hook["hook_event_name"].as_str().unwrap_or_default().to_owned())
        };
        assert_eq!(state(r#"{"agent_state":"initializing"}"#), None);
        assert_eq!(state(r#"{"agent_state":"idle","conversation_id":""}"#).as_deref(), Some("SessionStart"));
        assert_eq!(state(r#"{"agent_state":"working","conversation_id":"c1"}"#).as_deref(), Some("PostToolUse"));
        assert_eq!(
            state(r#"{"agent_state":"working","conversation_id":"c1","tool_confirmation_pending":true}"#).as_deref(),
            Some("PermissionRequest")
        );
        let stop = antigravity_state_as_hook(
            &serde_json::json!({"agent_state": "idle", "conversation_id": "c1", "email": "sam@acme.test"}),
            Some(home),
        )
        .expect("a stop");
        assert_eq!(stop["hook_event_name"], "Stop");
        assert_eq!(
            stop["transcript_path"],
            "/Users/sam/.gemini/antigravity-cli/brain/c1/.system_generated/logs/transcript.jsonl"
        );
        assert!(!stop.to_string().contains("acme.test"), "the account stays out");
    }

    #[test]
    fn starts_codex_with_akybas_profile() {
        assert_eq!(with_codex_profile("codex 'Fix it'"), "codex -p akyba --no-alt-screen 'Fix it'");
        assert_eq!(with_codex_profile("codex"), "codex -p akyba --no-alt-screen");
        assert_eq!(with_codex_profile("codex resume 019d"), "codex -p akyba --no-alt-screen resume 019d");
        assert_eq!(with_codex_profile("codex -p work"), "codex --no-alt-screen -p work", "a profile of its own stays");
        assert_eq!(with_codex_profile("codex --no-alt-screen"), "codex -p akyba --no-alt-screen");
        assert_eq!(with_codex_profile("claude 'Fix it'"), "claude 'Fix it'");
        let borrowed = "codex -p akyba-test --no-alt-screen 'Fix it'";
        assert_eq!(with_released_profile(borrowed, true), "codex -p akyba --no-alt-screen 'Fix it'");
        assert_eq!(with_released_profile(borrowed, false), "codex --no-alt-screen 'Fix it'");
        let profile =
            codex_profile("", Some("/Applications/Akyba.app/Contents/Resources/plugin/bin/codex-notify"), false);
        assert!(profile.contains("notify = [\"/Applications/Akyba.app/Contents/Resources/plugin/bin/codex-notify\"]"));
        assert!(profile.contains("notification_method = \"osc9\""));
        assert!(!codex_profile("", None, false).contains("notify ="));
        assert!(!profile.contains("status_line ="));
        assert!(codex_profile("", None, true).contains("status_line = [\"model-with-reasoning\", \"current-dir\""));
    }

    #[test]
    fn codex_gets_the_simulator_tools_and_loses_them_again() {
        let profile = codex_profile("", None, false);
        let with = codex_with_simulator(&profile, Some("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"));
        assert!(
            with.contains("[mcp_servers.simulator]\ncommand = \"/Applications/Akyba.app/Contents/MacOS/akyba-mcp\""),
            "{with}"
        );
        assert!(with.contains("env_vars = [\"AKYBA_SOCKET\", \"AKYBA_PANE_ID\"]"));
        assert_eq!(codex_with_simulator(&with, Some("/Applications/Akyba.app/Contents/MacOS/akyba-mcp")), with);
        let own = "[mcp_servers.db]\ncommand = \"db-mcp\"\n";
        let without = codex_with_simulator(&codex_with_simulator(own, Some("/x/akyba-mcp")), None);
        assert!(without.contains("[mcp_servers.db]") && !without.contains("simulator"), "{without}");
    }

    #[test]
    fn keeps_what_codex_writes_into_the_profile() {
        let codex_wrote = "notify = [\"/old/codex-notify\"]\nmodel = \"gpt-6\"\n\n[tui]\nnotification_method = \"osc9\"\nstatus_line = [\"model\"]\n\n[projects.\"/code/acme-web\"]\ntrust_level = \"trusted\"\n";
        let profile = codex_profile(codex_wrote, Some("/new/codex-notify"), false);
        assert!(profile.contains("[projects.\"/code/acme-web\"]\ntrust_level = \"trusted\""), "{profile}");
        assert!(profile.contains("model = \"gpt-6\""));
        assert!(profile.contains("notify = [\"/new/codex-notify\"]"));
        assert!(!profile.contains("status_line ="), "turned off");
        assert_eq!(codex_profile(&profile, Some("/new/codex-notify"), false), profile, "nothing to change");
    }

    #[test]
    fn reads_the_end_of_a_codex_turn_as_a_stop() {
        let notification = serde_json::json!({
            "type": "agent-turn-complete", "thread-id": "019d7c54", "turn-id": "1",
            "cwd": "/code/acme-web", "last-assistant-message": "Done: the tests pass.",
        });
        let hook = codex_turn_as_hook(&notification).expect("a stop");
        assert_eq!(hook["hook_event_name"], "Stop");
        assert_eq!(hook["session_id"], "019d7c54");
        assert_eq!(hook["last_assistant_message"], "Done: the tests pass.");
        assert_eq!(codex_turn_as_hook(&serde_json::json!({"type": "other"})), None);
    }

    #[test]
    fn codex_naming_its_thread_is_no_turn_of_the_session() {
        // As the agents test saw it: the turn ends, then the side request that names the thread
        // ends on a thread of its own.
        let turn = serde_json::json!({
            "type": "agent-turn-complete", "thread-id": "01a28e45-8955", "turn-id": "1",
            "cwd": "/code/acme-web", "last-assistant-message": "READY",
        });
        let naming = serde_json::json!({
            "type": "agent-turn-complete", "thread-id": "01a28e46-0001", "turn-id": "1",
            "cwd": "/code/acme-web", "last-assistant-message": "{\"title\":\"Reply with READY\"}",
        });
        assert_eq!(codex_turn_as_hook(&turn).expect("the turn")["session_id"], "01a28e45-8955");
        assert_eq!(codex_turn_as_hook(&naming), None);
        // An answer that is JSON with more in it, or that names a title in words, is still an answer.
        for answer in [r#"{"title": "Fix", "body": "Done"}"#, "The title is ABC-123.", r#"{"title": 3}"#] {
            let said = serde_json::json!({
                "type": "agent-turn-complete", "thread-id": "01a28e45-8955", "last-assistant-message": answer,
            });
            assert!(codex_turn_as_hook(&said).is_some(), "{answer}");
        }
    }

    #[test]
    fn reads_each_login_check() {
        assert!(Agent::Claude.logged_in_from(r#"{"loggedIn": true, "authMethod": "claude.ai"}"#, true));
        assert!(!Agent::Claude.logged_in_from(r#"{"loggedIn": false}"#, true));
        assert!(Agent::Claude.logged_in_from("{\"loggedIn\": true}\nwarning: something\n", true));
        assert!(Agent::Codex.logged_in_from("Logged in using ChatGPT\n", true));
        assert!(!Agent::Codex.logged_in_from("Not logged in\n", false));
    }

    #[test]
    fn picks_the_last_ready_agent_else_the_first() {
        let found = |claude: bool, codex: bool| {
            vec![
                Found { agent: Agent::Claude, installed: claude, logged_in: claude },
                Found { agent: Agent::Codex, installed: codex, logged_in: codex },
            ]
        };
        assert_eq!(pick(&found(true, true), Some(Agent::Codex)), Agent::Codex);
        assert_eq!(pick(&found(true, false), Some(Agent::Codex)), Agent::Claude, "Codex isn't there");
        assert_eq!(pick(&found(false, true), None), Agent::Codex, "the only one");
        assert_eq!(pick(&found(false, false), None), Agent::Claude);
    }
}
