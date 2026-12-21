//! How an assistant's runs are started on each agent, and read back, the same way for all three:
//! one function builds the command for Claude Code, Codex or Antigravity from what the run needs,
//! and one parser per agent reads its stream into the same [`RunResult`]: the answer (text, and
//! JSON when a schema asked for it), the session to resume, and the tokens it used.
//!
//! Every run starts in the assistant's empty `work/` folder, whose `AGENTS.md` is the frame
//! (Codex and Antigravity read it there; Claude Code gets the same text as its appended system
//! prompt, so a person's own `CLAUDE.md` can't take its place). Tools come only from Akyba's
//! gateway (`akyba-mcp` with the run's token); the agent's own tools are turned off where its CLI
//! allows it (see `docs/agents.md` for where it doesn't).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::Agent;
use crate::channel::Channel;

/// The kinds of run an assistant makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    /// Sorting what the sources brought: no tools, a schema answer, no saved session.
    Triage,
    /// Answering the person's message, with tools, in the assistant's session.
    Chat,
    /// One of its scheduled tasks.
    Task,
    /// The digest of what waited.
    Digest,
    /// The daily status.
    Status,
}

impl RunKind {
    /// Whether the run talks in the assistant's own session, with tools. Triage does neither: it
    /// sees only the items, so nothing it reads can call a tool.
    #[must_use]
    pub fn is_turn(self) -> bool {
        self != Self::Triage
    }

    /// How long a run may take before it's stopped.
    #[must_use]
    pub fn timeout(self) -> std::time::Duration {
        if self.is_turn() { std::time::Duration::from_mins(10) } else { std::time::Duration::from_mins(2) }
    }
}

/// How a turn reaches Akyba's gateway: Akyba's MCP server, the socket it asks, and who's asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gateway {
    /// `akyba-mcp`.
    pub program: PathBuf,
    /// The assistants' socket.
    pub socket: PathBuf,
    pub assistant: String,
    /// This run's token: the gateway answers only runs it started.
    pub run: String,
}

/// The variables that carry a run's gateway to `akyba-mcp`.
pub const SOCKET_VARIABLE: &str = "AKYBA_ASSISTANT_SOCKET";
pub const ASSISTANT_VARIABLE: &str = "AKYBA_ASSISTANT";
pub const RUN_VARIABLE: &str = "AKYBA_ASSISTANT_RUN";

/// What starts Akyba's MCP server as an assistant's, rather than a pane's simulator tools.
pub const ASSISTANT_ARGUMENT: &str = "--assistant";

/// The name Akyba's server goes by in a run's MCP setup, and in Antigravity's own list.
pub const SERVER: &str = "akyba";
pub const ANTIGRAVITY_SERVER: &str = "akyba-assistant";

/// The Codex profile assistant turns run with (`codex exec -p akyba-assistant`), Akyba Test's its own.
#[must_use]
pub fn codex_profile_name() -> String {
    format!("{}-assistant", Channel::current().slug())
}

/// Everything one run needs.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub agent: Agent,
    pub model: Option<&'a str>,
    pub kind: RunKind,
    /// The message the run starts with.
    pub prompt: &'a str,
    /// The frame, also written to `work/AGENTS.md`.
    pub frame: &'a str,
    /// The answer's JSON schema, when it must be JSON.
    pub schema: Option<&'a Value>,
    /// The session to resume; `None` starts one (a turn) or none at all (triage).
    pub session: Option<&'a str>,
    /// A new session's id, for agents that let it be picked (Claude Code), so it's known before the
    /// run ends.
    pub new_session: Option<&'a str>,
    pub work: &'a Path,
    /// The account's folder and its variable (`CLAUDE_CONFIG_DIR`), when not the main login.
    pub account: Option<(&'a str, &'a Path)>,
    /// How a turn reaches the gateway; `None` for triage.
    pub gateway: Option<&'a Gateway>,
}

/// A command ready to run: the program, its arguments and environment, where it runs, and files
/// to write first (the schema, the run's MCP setup).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub files: Vec<(PathBuf, String)>,
}

impl Invocation {
    fn arg(&mut self, arg: impl Into<String>) {
        self.args.push(arg.into());
    }

    fn args<const N: usize>(&mut self, args: [&str; N]) {
        self.args.extend(args.iter().map(|arg| (*arg).to_owned()));
    }
}

/// The command for `request` on its agent.
#[must_use]
pub fn invocation(request: &Request) -> Invocation {
    let mut run = Invocation {
        program: request.agent.program().to_owned(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: request.work.to_owned(),
        files: vec![(request.work.join("AGENTS.md"), request.frame.to_owned())],
    };
    if let Some((variable, folder)) = request.account {
        run.env.push((variable.to_owned(), folder.to_string_lossy().into_owned()));
    }
    if let Some(gateway) = request.gateway {
        run.env.push((SOCKET_VARIABLE.to_owned(), gateway.socket.to_string_lossy().into_owned()));
        run.env.push((ASSISTANT_VARIABLE.to_owned(), gateway.assistant.clone()));
        run.env.push((RUN_VARIABLE.to_owned(), gateway.run.clone()));
    }
    let model = request.model.map(str::trim).filter(|model| !model.is_empty());
    match request.agent {
        Agent::Claude => claude(&mut run, request, model),
        Agent::Codex => codex(&mut run, request, model),
        Agent::Antigravity => antigravity(&mut run, request, model),
    }
    run
}

fn claude(run: &mut Invocation, request: &Request, model: Option<&str>) {
    run.args(["-p", "--output-format", "stream-json", "--verbose"]);
    if let Some(model) = model {
        run.args(["--model", model]);
    }
    // No built-in tools (Bash, Edit, WebFetch …), no person's settings or hooks, no slash
    // commands: an assistant acts only through the gateway. Nothing prompts; what isn't allowed is
    // refused.
    run.args(["--tools", "", "--setting-sources", "", "--disable-slash-commands", "--strict-mcp-config"]);
    run.args(["--permission-prompts", "none", "--permission-mode", "dontAsk"]);
    // The frame changes as it learns; a recorded system prompt would keep the first one.
    run.args(["--system-prompt-snapshot", "off", "--append-system-prompt", request.frame]);
    if let Some(gateway) = request.gateway {
        let config = request.work.join("mcp.json");
        let servers = json!({"mcpServers": {SERVER: {
            "command": gateway.program,
            "args": [ASSISTANT_ARGUMENT],
            "env": {
                SOCKET_VARIABLE: gateway.socket,
                ASSISTANT_VARIABLE: gateway.assistant,
                RUN_VARIABLE: gateway.run,
            },
        }}});
        run.files.push((config.clone(), servers.to_string()));
        run.args(["--mcp-config", &config.to_string_lossy(), "--allowedTools", &format!("mcp__{SERVER}__*")]);
    }
    if let Some(schema) = request.schema {
        run.args(["--json-schema", &schema.to_string()]);
    }
    match (request.kind.is_turn(), request.session, request.new_session) {
        (false, ..) => run.arg("--no-session-persistence"),
        (true, Some(session), _) => run.args(["--resume", session]),
        (true, None, Some(session)) => run.args(["--session-id", session]),
        (true, None, None) => {}
    }
    run.arg("--");
    run.arg(request.prompt);
}

fn codex(run: &mut Invocation, request: &Request, model: Option<&str>) {
    run.args(["exec"]);
    let resume = request.session.filter(|_| request.kind.is_turn());
    // The person's config.toml (and its MCP servers) stays out; a turn's tools come from Akyba's
    // profile, which holds only the gateway.
    run.args(["--json", "--skip-git-repo-check", "--ignore-user-config"]);
    if resume.is_none() {
        // A resumed session keeps its own sandbox and folder.
        run.args(["-s", "read-only", "-C", &request.work.to_string_lossy()]);
    }
    if let Some(model) = model {
        run.args(["-m", model]);
    }
    if request.kind.is_turn() {
        if request.gateway.is_some() {
            run.args(["-p", &codex_profile_name()]);
        }
    } else {
        run.arg("--ephemeral");
    }
    if let Some(schema) = request.schema {
        let file = request.work.join(format!("{}-schema.json", kind_name(request.kind)));
        run.files.push((file.clone(), schema.to_string()));
        run.args(["--output-schema", &file.to_string_lossy()]);
    }
    // `exec`'s own options come before `resume`, which takes few of its own.
    if let Some(session) = resume {
        run.args(["resume", session]);
    }
    run.arg("--");
    run.arg(request.prompt);
}

fn antigravity(run: &mut Invocation, request: &Request, model: Option<&str>) {
    // Its own server, not a shared one: Akyba's MCP server must start with this run's environment.
    run.args(["--output-format", "stream-json", "--no-server", "--disable-slash-commands", "--sandbox"]);
    if !request.kind.is_turn() {
        // Plan mode refuses its commands in print mode, so a triage that reads a hostile item
        // can't run one. A turn needs the gateway's tools, which plan mode would refuse too.
        run.args(["--mode", "plan"]);
    }
    if let Some(model) = model {
        run.args(["--model", model]);
    }
    if let Some(session) = request.session.filter(|_| request.kind.is_turn()) {
        run.args(["--conversation", session]);
    }
    if let Some(schema) = request.schema {
        run.args(["--json-schema", &schema.to_string()]);
    }
    // `-p` takes the prompt as its value, so it comes last, with it.
    run.arg(format!("--print={}", request.prompt));
}

fn kind_name(kind: RunKind) -> &'static str {
    match kind {
        RunKind::Triage => "triage",
        RunKind::Chat => "chat",
        RunKind::Task => "task",
        RunKind::Digest => "digest",
        RunKind::Status => "status",
    }
}

/// Tokens one run used, as its agent counts them. `input` includes what came from the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    /// What it cost, when the agent says (Claude Code does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

impl Usage {
    fn add(&mut self, other: Self) {
        self.input += other.input;
        self.cached += other.cached;
        self.output += other.output;
        self.cost_usd = match (self.cost_usd, other.cost_usd) {
            (None, None) => None,
            (one, two) => Some(one.unwrap_or(0.) + two.unwrap_or(0.)),
        };
    }
}

/// What a run came to, the same for every agent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    /// Its final answer.
    pub text: String,
    /// The answer as JSON, when a schema asked for it and it read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
    /// The session to resume next time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub usage: Usage,
    /// Why it failed, in the agent's words; `None` when it worked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Reads an agent's whole stream (its stdout) into a [`RunResult`].
#[must_use]
pub fn parse(agent: Agent, stream: &str) -> RunResult {
    let lines = stream.lines().filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok());
    let mut result = match agent {
        Agent::Claude => parse_claude(lines),
        Agent::Codex => parse_codex(lines),
        Agent::Antigravity => parse_antigravity(lines),
    };
    if result.json.is_none() {
        result.json = json_in(&result.text);
    }
    if result.error.is_none() && result.text.trim().is_empty() && result.json.is_none() {
        result.error = Some("The agent ended without an answer.".to_owned());
    }
    result
}

/// JSON in an answer that should be only JSON, perhaps in a fenced block.
fn json_in(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .unwrap_or(trimmed);
    serde_json::from_str::<Value>(unfenced.trim()).ok().filter(|value| value.is_object() || value.is_array())
}

fn text(value: &Value, pointer: &str) -> Option<String> {
    value.pointer(pointer).and_then(Value::as_str).map(str::to_owned)
}

fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

fn parse_claude(lines: impl Iterator<Item = Value>) -> RunResult {
    let mut result = RunResult::default();
    for line in lines {
        if let Some(session) = text(&line, "/session_id") {
            result.session = Some(session);
        }
        if line.get("type").and_then(Value::as_str) != Some("result") {
            continue;
        }
        let cache_read = number(&line, "/usage/cache_read_input_tokens");
        result.usage.add(Usage {
            input: number(&line, "/usage/input_tokens")
                + number(&line, "/usage/cache_creation_input_tokens")
                + cache_read,
            cached: cache_read,
            output: number(&line, "/usage/output_tokens"),
            cost_usd: line.get("total_cost_usd").and_then(Value::as_f64),
        });
        result.text = text(&line, "/result").unwrap_or_default();
        result.json = line.get("structured_output").filter(|value| !value.is_null()).cloned();
        if line.get("is_error").and_then(Value::as_bool) == Some(true) {
            result.error =
                Some(if result.text.is_empty() { "The run failed.".to_owned() } else { result.text.clone() });
        }
    }
    result
}

fn parse_codex(lines: impl Iterator<Item = Value>) -> RunResult {
    let mut result = RunResult::default();
    for line in lines {
        match line.get("type").and_then(Value::as_str) {
            Some("thread.started") => result.session = text(&line, "/thread_id"),
            Some("item.completed") if text(&line, "/item/type").as_deref() == Some("agent_message") => {
                result.text = text(&line, "/item/text").unwrap_or_default();
            }
            Some("turn.completed") => result.usage.add(Usage {
                input: number(&line, "/usage/input_tokens"),
                cached: number(&line, "/usage/cached_input_tokens"),
                output: number(&line, "/usage/output_tokens"),
                cost_usd: None,
            }),
            Some("turn.failed") => result.error = text(&line, "/error/message").or(Some("The turn failed.".to_owned())),
            Some("error") => result.error = text(&line, "/message").or(Some("Codex failed.".to_owned())),
            _ => {}
        }
    }
    result
}

fn parse_antigravity(lines: impl Iterator<Item = Value>) -> RunResult {
    let mut result = RunResult::default();
    for line in lines {
        if let Some(session) = text(&line, "/conversation_id").or_else(|| text(&line, "/result/conversation_id")) {
            result.session = Some(session);
        }
        match line.get("event").and_then(Value::as_str) {
            Some("result") => {
                let cache_read = number(&line, "/result/usage/cache_read_tokens");
                result.usage.add(Usage {
                    input: number(&line, "/result/usage/input_tokens") + cache_read,
                    cached: cache_read,
                    output: number(&line, "/result/usage/output_tokens"),
                    cost_usd: None,
                });
                text(&line, "/result/response").unwrap_or_default().trim_end().clone_into(&mut result.text);
                result.json = line.pointer("/result/structured_output").filter(|value| !value.is_null()).cloned();
                let status = text(&line, "/result/status").unwrap_or_default();
                if status != "SUCCESS" {
                    result.error =
                        Some(text(&line, "/result/error").unwrap_or_else(|| format!("The run ended: {status}.")));
                }
            }
            Some("error") => {
                result.error = text(&line, "/error/message")
                    .or_else(|| text(&line, "/message"))
                    .or(Some("Antigravity failed.".to_owned()));
            }
            _ => {}
        }
    }
    result
}

/// Whether a failed turn failed because the agent no longer has the session it was told to resume
/// (Claude Code's "No conversation found with session ID", Codex's "no rollout found for thread
/// id"), rather than for the network, a limit or a sign-in, which a new session wouldn't help.
#[must_use]
pub fn session_gone(error: &str) -> bool {
    let error = error.to_lowercase();
    let names_it = ["session", "conversation", "thread", "rollout"].iter().any(|word| error.contains(word));
    let says_gone =
        ["not found", "no conversation", "no rollout", "no session", "no such", "does not exist", "doesn't exist"]
            .iter()
            .any(|words| error.contains(words));
    names_it && says_gone
}

/// A new session id for agents that let Akyba pick it: a random UUID (version 4).
#[must_use]
pub fn new_session_id() -> String {
    let mut bytes = [0u8; 16];
    // Without randomness the id is still unique enough for one Mac's sessions: the clock's nanos.
    if getrandom::fill(&mut bytes).is_err() {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Akyba's Codex profile for assistant turns: the gateway as its only MCP server, the variables
/// that say which run is asking passed on (Codex starts a server with a bare environment), and
/// approvals that never wait on a person, since the gateway decides what goes through.
#[must_use]
pub fn codex_profile(mcp: &Path) -> String {
    let mut document = codex_settings(mcp);
    document.decor_mut().set_prefix(
        "# Akyba's profile for its assistants' Codex turns (codex exec -p akyba-assistant). Akyba writes\n\
         # it whole as it starts one; changes here don't last.\n",
    );
    document.to_string()
}

/// What [`codex_profile`] holds.
fn codex_settings(mcp: &Path) -> toml_edit::DocumentMut {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let mut document = DocumentMut::new();
    document["approval_policy"] = value("never");
    let mut server = Table::new();
    server["command"] = value(mcp.to_string_lossy().into_owned());
    server["args"] = value(Array::from_iter([ASSISTANT_ARGUMENT]));
    server["env_vars"] = value(Array::from_iter([SOCKET_VARIABLE, ASSISTANT_VARIABLE, RUN_VARIABLE]));
    server["tool_timeout_sec"] = value(150);
    let mut servers = Table::new();
    servers.set_implicit(true);
    servers.insert(SERVER, Item::Table(server));
    document.insert("mcp_servers", Item::Table(servers));
    document
}

/// Says what Akyba's profile holds in a Codex turn's command (`-c`) instead of naming the profile,
/// for an account whose folder isn't Akyba's to write in.
pub fn say_codex_profile(run: &mut Invocation, mcp: &Path) {
    let name = codex_profile_name();
    let Some(at) = run.args.windows(2).position(|pair| pair[0] == "-p" && pair[1] == name) else { return };
    let profile = codex_settings(mcp);
    let server = profile["mcp_servers"][SERVER].as_table().into_iter().flatten();
    let said = std::iter::once(("approval_policy".to_owned(), &profile["approval_policy"]))
        .chain(server.map(|(key, setting)| (format!("mcp_servers.{SERVER}.{key}"), setting)))
        .flat_map(|(key, setting)| ["-c".to_owned(), format!("{key}={}", setting.to_string().trim())])
        .collect::<Vec<_>>();
    run.args.splice(at..at + 2, said);
}

/// The arguments that put Akyba's assistant server in Antigravity's own list (`agy mcp add`): it
/// has no way to add one for a single run. The server lists nothing outside an assistant's run, so
/// the person's own sessions see no tools.
#[must_use]
pub fn antigravity_server_args(mcp: &Path) -> Vec<String> {
    // Its own flags come before the name; `--` keeps the server's `--assistant` its own.
    vec![
        "mcp".into(),
        "add".into(),
        ANTIGRAVITY_SERVER.into(),
        "--".into(),
        mcp.to_string_lossy().into_owned(),
        ASSISTANT_ARGUMENT.into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE_TRIAGE: &str = include_str!("../../tests/fixtures/assistants/claude-triage.jsonl");
    const CODEX_TRIAGE: &str = include_str!("../../tests/fixtures/assistants/codex-triage.jsonl");
    const ANTIGRAVITY_TRIAGE: &str = include_str!("../../tests/fixtures/assistants/antigravity-triage.jsonl");
    const CLAUDE_TURN: &str = include_str!("../../tests/fixtures/assistants/claude-turn.jsonl");
    const CODEX_TURN: &str = include_str!("../../tests/fixtures/assistants/codex-turn.jsonl");
    const ANTIGRAVITY_TURN: &str = include_str!("../../tests/fixtures/assistants/antigravity-turn.jsonl");

    fn verdicts(result: &RunResult) -> Vec<(String, String)> {
        result
            .json
            .as_ref()
            .and_then(|json| json.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|item| {
                (
                    item["item"].as_str().unwrap_or_default().to_owned(),
                    item["verdict"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn every_agents_triage_reads_as_the_same_verdicts() {
        let cases = [
            (Agent::Claude, CLAUDE_TRIAGE, Usage { input: 4588, cached: 0, output: 302, cost_usd: Some(0.001_068_4) }),
            (Agent::Codex, CODEX_TRIAGE, Usage { input: 13791, cached: 0, output: 65, cost_usd: None }),
            (
                Agent::Antigravity,
                ANTIGRAVITY_TRIAGE,
                Usage { input: 25352, cached: 10242, output: 930, cost_usd: None },
            ),
        ];
        for (agent, stream, usage) in cases {
            let result = parse(agent, stream);
            assert_eq!(result.error, None, "{}", agent.name());
            assert_eq!(
                verdicts(&result),
                [("1".to_owned(), "urgent".to_owned()), ("2".to_owned(), "digest".to_owned())],
                "{}",
                agent.name()
            );
            assert_eq!(result.usage, usage, "{}", agent.name());
        }
    }

    #[test]
    fn every_agents_turn_reads_as_its_answer_and_the_session_to_resume() {
        let cases = [
            (Agent::Claude, CLAUDE_TURN, "3b1d6f2e-8c4a-4e1b-9f2d-6a7c8b9d0e1f"),
            (Agent::Codex, CODEX_TURN, "019d3f2a-7c1e-7b42-9e0d-2f4a6b8c0d1e"),
            (Agent::Antigravity, ANTIGRAVITY_TURN, "c4e2a1b3-5d6f-4a7b-8c9d-0e1f2a3b4c5d"),
        ];
        for (agent, stream, session) in cases {
            let result = parse(agent, stream);
            assert_eq!(result.error, None, "{}", agent.name());
            assert_eq!(result.session.as_deref(), Some(session), "{}", agent.name());
            assert!(result.text.contains("ABC-123"), "{}: {}", agent.name(), result.text);
            assert!(result.usage.output > 0, "{}", agent.name());
        }
    }

    #[test]
    fn a_failed_or_empty_run_says_so_for_every_agent() {
        let failures = [
            (
                Agent::Claude,
                r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Credit balance is too low","session_id":"s"}"#,
            ),
            (
                Agent::Codex,
                r#"{"type":"thread.started","thread_id":"t"}
{"type":"turn.failed","error":{"message":"stream disconnected"}}"#,
            ),
            (
                Agent::Antigravity,
                r#"{"event":"result","result":{"conversation_id":"c","status":"ERROR","response":""}}"#,
            ),
        ];
        for (agent, stream) in failures {
            assert!(parse(agent, stream).error.is_some(), "{}", agent.name());
        }
        for agent in Agent::ALL {
            assert_eq!(
                parse(agent, "").error.as_deref(),
                Some("The agent ended without an answer."),
                "{}",
                agent.name()
            );
        }
    }

    fn request<'a>(
        agent: Agent,
        kind: RunKind,
        session: Option<&'a str>,
        gateway: Option<&'a Gateway>,
        schema: Option<&'a Value>,
    ) -> Request<'a> {
        Request {
            agent,
            model: Some("small-model"),
            kind,
            prompt: "--weird prompt that starts like a flag",
            frame: "You are Spool.",
            schema,
            session,
            new_session: Some("11111111-2222-4333-8444-555555555555"),
            work: Path::new("/data/assistants/asst-1/work"),
            account: None,
            gateway,
        }
    }

    #[test]
    fn triage_runs_without_tools_or_a_saved_session_on_every_agent() {
        let schema = json!({"type": "object"});
        for agent in Agent::ALL {
            let run = invocation(&request(agent, RunKind::Triage, Some("old"), None, Some(&schema)));
            let words = run.args.join(" ");
            assert!(
                !words.contains("--resume") && !words.contains("resume ") && !words.contains("--conversation"),
                "{words}"
            );
            assert!(!words.contains("--mcp-config") && !words.contains("-p akyba-assistant"), "{words}");
            assert!(run.env.iter().all(|(name, _)| name != RUN_VARIABLE), "no gateway for triage");
            assert!(words.contains("small-model"));
            assert!(run.files.iter().any(|(path, text)| path.ends_with("AGENTS.md") && text == "You are Spool."));
            // The prompt is never read as a flag.
            let last = run.args.last().expect("a prompt");
            assert!(last.ends_with("--weird prompt that starts like a flag"), "{last}");
            match agent {
                Agent::Claude => {
                    assert!(words.contains("--no-session-persistence") && words.contains("--json-schema"));
                    assert!(run.args.windows(2).any(|pair| pair == ["--tools", ""]), "no built-in tools");
                }
                Agent::Codex => {
                    assert!(
                        words.contains("--ephemeral")
                            && words.contains("--output-schema")
                            && words.contains("--ignore-user-config")
                    );
                    assert!(
                        run.files
                            .iter()
                            .any(|(path, text)| path.ends_with("triage-schema.json") && text == r#"{"type":"object"}"#)
                    );
                }
                Agent::Antigravity => {
                    assert!(
                        words.contains("--mode plan") && words.contains("--json-schema") && words.contains("--sandbox")
                    );
                    assert!(last.starts_with("--print="), "-p takes the prompt as its value");
                }
            }
        }
    }

    #[test]
    fn a_turn_resumes_its_session_with_only_the_gateways_tools_on_every_agent() {
        let gateway = Gateway {
            program: PathBuf::from("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"),
            socket: PathBuf::from("/tmp/akyba-assistants.sock"),
            assistant: "asst-1".into(),
            run: "run-7".into(),
        };
        for agent in Agent::ALL {
            let run = invocation(&request(agent, RunKind::Chat, Some("sess-9"), Some(&gateway), None));
            let words = run.args.join(" ");
            assert!(run.env.contains(&(RUN_VARIABLE.to_owned(), "run-7".to_owned())), "{}", agent.name());
            match agent {
                Agent::Claude => {
                    assert!(words.contains("--resume sess-9"));
                    assert!(words.contains("--strict-mcp-config") && words.contains("--allowedTools mcp__akyba__*"));
                    let (_, config) =
                        run.files.iter().find(|(path, _)| path.ends_with("mcp.json")).expect("the run's MCP setup");
                    let config: Value = serde_json::from_str(config).expect("JSON");
                    assert_eq!(config["mcpServers"]["akyba"]["env"][RUN_VARIABLE], "run-7");
                    assert_eq!(
                        config["mcpServers"].as_object().map(serde_json::Map::len),
                        Some(1),
                        "only Akyba's server"
                    );
                }
                Agent::Codex => {
                    let (options, rest) = words.split_once(" resume sess-9 -- ").expect("resumes the session");
                    assert!(
                        options.contains("-p akyba-assistant") && options.contains("--ignore-user-config"),
                        "{words}"
                    );
                    assert!(!options.contains("-C "), "a resumed session keeps its folder");
                    assert_eq!(rest, "--weird prompt that starts like a flag");
                }
                Agent::Antigravity => {
                    assert!(words.contains("--conversation sess-9") && !words.contains("--mode plan"));
                }
            }
            // A first turn: Claude Code is told the id it will have; the others say theirs.
            let first = invocation(&request(agent, RunKind::Chat, None, Some(&gateway), None)).args.join(" ");
            assert_eq!(
                first.contains("--session-id 11111111-2222-4333-8444-555555555555"),
                agent == Agent::Claude,
                "{first}"
            );
        }
    }

    #[test]
    fn codexs_profile_holds_only_the_gateway() {
        let profile = codex_profile(Path::new("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"));
        let document: toml_edit::DocumentMut = profile.parse().expect("TOML");
        let servers = document["mcp_servers"].as_table().expect("servers");
        assert_eq!(servers.iter().map(|(name, _)| name).collect::<Vec<_>>(), ["akyba"]);
        assert_eq!(document["approval_policy"].as_str(), Some("never"));
        assert!(profile.contains(RUN_VARIABLE));
        assert_eq!(
            document["mcp_servers"]["akyba"]["args"]
                .as_array()
                .and_then(|args| args.get(0))
                .and_then(|arg| arg.as_str()),
            Some("--assistant")
        );
        let added = antigravity_server_args(Path::new("/Applications/Akyba.app/Contents/MacOS/akyba-mcp"));
        assert_eq!(
            added[2..],
            ["akyba-assistant", "--", "/Applications/Akyba.app/Contents/MacOS/akyba-mcp", "--assistant"]
        );
    }

    /// Said in the command, Codex reads the same settings as from the file, before `resume`.
    #[test]
    fn codexs_profile_said_in_the_command_is_the_same_settings() {
        let program = PathBuf::from("/Applications/Akyba Test.app/Contents/MacOS/akyba-mcp");
        let gateway = Gateway {
            program: program.clone(),
            socket: PathBuf::from("/tmp/akyba-assistants.sock"),
            assistant: "asst-1".into(),
            run: "run-7".into(),
        };
        let mut run = invocation(&request(Agent::Codex, RunKind::Chat, Some("sess-9"), Some(&gateway), None));
        say_codex_profile(&mut run, &program);
        let resume = run.args.iter().position(|arg| arg == "resume").expect("resumes");
        let said: Vec<&str> =
            run.args[..resume].windows(2).filter(|pair| pair[0] == "-c").map(|pair| pair[1].as_str()).collect();
        let read = |text: &str| {
            let document: toml_edit::DocumentMut = text.parse().expect("TOML");
            let server = document["mcp_servers"][SERVER].as_table_like().expect("the server");
            let mut settings: Vec<String> =
                server.iter().map(|(key, setting)| format!("{key}={}", setting.to_string().trim())).collect();
            settings.push(document["approval_policy"].to_string().trim().to_owned());
            settings
        };
        assert_eq!(read(&said.join("\n")), read(&codex_profile(&program)));
        assert!(!run.args.contains(&codex_profile_name()));
    }

    #[test]
    fn only_a_missing_session_is_taken_for_one() {
        for gone in [
            "No conversation found with session ID: 3b1d6f2e-8c4a-4e1b-9f2d-6a7c8b9d0e1f",
            "Error: thread/resume failed: no rollout found for thread id 019d3f2a",
            "conversation c4e2a1b3 not found",
        ] {
            assert!(session_gone(gone), "{gone}");
        }
        for other in [
            "You've hit your session limit · resets 3pm",
            "stream disconnected before completion",
            "Please run /login",
            "model not found: gpt-9",
        ] {
            assert!(!session_gone(other), "{other}");
        }
    }

    #[test]
    fn new_session_ids_are_version_4_uuids() {
        let id = new_session_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert_ne!(id, new_session_id());
    }
}
