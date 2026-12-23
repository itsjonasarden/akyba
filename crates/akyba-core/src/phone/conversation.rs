//! A pane's conversation as a phone shows it: what you said (and the pictures you gave), what the
//! agent answered, and its tool calls, each with what it worked on, how it went and, for a command
//! or a failure, the start of its output. From Claude Code's transcript or Codex's rollout; the
//! agent's thinking is left out. Read in pages from the newest back, and followed live by
//! [`upserts`].

use serde::Serialize;
use serde_json::Value;

use crate::agents::session_usage::iso_to_unix;

/// The turns in one page.
pub const PAGE: usize = 40;
/// The most characters of one turn's text.
pub const TURN_CHARS: usize = 4_000;
/// The most characters of an agent's answer: kept whole for the phone to render, up to this.
pub const AGENT_CHARS: usize = 32_768;
/// The most lines of a command's output, or of a failure, shown under it.
const OUTPUT_LINES: usize = 20;
/// The most characters of a command shown in full.
const COMMAND_CHARS: usize = 2_000;
/// The most characters of a tool call's line.
const TOOL_CHARS: usize = 200;

/// One turn: `you`, `agent` or `tool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Turn {
    /// Stable for the transcript, so pages can be put together and live updates replace a turn.
    pub id: String,
    pub who: &'static str,
    /// What you said, the agent's answer (Markdown), or a tool call on one line: what every phone
    /// reads, the older ones only this.
    pub text: String,
    /// Unix seconds, when the transcript says.
    pub at: Option<i64>,
    /// The pictures you gave with what you said.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Image>,
    /// A tool call's details.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub call: Option<Call>,
    /// The subagent a `Task` call started, for the phone to open its own conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

impl Turn {
    /// A turn as another Mac sent it over the phone's protocol: what [`Turn`]'s `Serialize` writes,
    /// read back. None for one without an id. Words it doesn't know (a kind of turn, a call's status)
    /// read as the nearest it does, so a newer Mac's turns still show.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let count = |key: &str| value.get(key).and_then(Value::as_u64).and_then(|count| usize::try_from(count).ok());
        let who = match value.get("who").and_then(Value::as_str) {
            Some("you") => "you",
            Some("tool") => "tool",
            _ => "agent",
        };
        let images = value
            .get("images")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|image| {
                let field = |key: &str| image.get(key).and_then(Value::as_str).map(str::to_owned);
                Some(Image {
                    id: field("id")?,
                    name: field("name").unwrap_or_default(),
                    mime: field("mime").unwrap_or_default(),
                })
            })
            .collect();
        let call = text("tool").map(|tool| Call {
            // An older Mac sends no kind: it's read from the tool's name, as that Mac would have.
            kind: text("kind").map_or_else(
                || crate::agents::steps::Kind::of(&tool).name(),
                |kind| crate::agents::steps::Kind::named(&kind).name(),
            ),
            server: text("server"),
            tool,
            title: text("title").unwrap_or_default(),
            path: text("path"),
            command: text("command"),
            added: count("added"),
            removed: count("removed"),
            status: match value.get("status").and_then(Value::as_str) {
                Some("running") => "running",
                Some("error") => "error",
                _ => "ok",
            },
            output: text("output"),
            diff: value
                .get("diff")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|line| DiffLine {
                    kind: match line.get("kind").and_then(Value::as_str) {
                        Some("added") => "added",
                        Some("removed") => "removed",
                        _ => "context",
                    },
                    text: line.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                })
                .collect(),
            use_id: None,
        });
        Some(Self {
            id: text("id")?,
            who,
            text: text("text").unwrap_or_default(),
            at: value.get("at").and_then(Value::as_i64),
            images,
            call,
            agent: text("agent"),
        })
    }

    fn said(id: String, who: &'static str, text: String, at: Option<i64>) -> Self {
        Self { id, who, text, at, images: Vec::new(), call: None, agent: None }
    }

    fn tool(id: String, at: Option<i64>, call: Call) -> Self {
        Self { id, who: "tool", text: call.title.clone(), at, images: Vec::new(), call: Some(call), agent: None }
    }
}

/// A picture in the conversation: one given with a prompt, or one a tool showed the agent (an
/// image it read, a screenshot). Its bytes are asked for by `id` ([`picture`]), not sent with the
/// turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Image {
    /// `<turn id>/<n>`.
    pub id: String,
    /// The name the agent shows it under.
    pub name: String,
    pub mime: String,
}

/// A picture's bytes, as the transcript holds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// Base64, with its kind.
    Inline { mime: String, data: String },
    /// A file on the Mac (Codex's `local_image`).
    File(std::path::PathBuf),
}

impl Picture {
    /// Where the picture can be shown from: a file already on the Mac as it is, an inline one
    /// written once into `folder` as `<name>.<kind>` (written again only when missing). None when
    /// its bytes can't be read. Blocks.
    pub fn saved_in(&self, folder: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
        use base64::Engine as _;
        match self {
            Self::File(path) => path.exists().then(|| path.clone()),
            Self::Inline { mime, data } => {
                let kind = mime.rsplit('/').next().filter(|kind| kind.chars().all(char::is_alphanumeric));
                let name: String =
                    name.chars().map(|letter| if letter.is_alphanumeric() { letter } else { '-' }).collect();
                let path = folder.join(format!("{name}.{}", kind.unwrap_or("png")));
                if !path.exists() {
                    let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
                    std::fs::create_dir_all(folder).ok()?;
                    std::fs::write(&path, bytes).ok()?;
                }
                Some(path)
            }
        }
    }
}

/// What a read keeps besides the turns: the picture wanted, if one is (reading for the chat keeps
/// none, so the transcript's base64 isn't held), and the model that answered last. A subagent's
/// own transcript is all side chain, which the main conversation skips.
#[derive(Default)]
struct Reading {
    wanted: Option<String>,
    found: Option<Picture>,
    model: Option<String>,
    sidechain: bool,
}

impl Reading {
    fn none() -> Self {
        Self::default()
    }

    /// Notes the picture `id`, kept when it's the one wanted.
    fn met(&mut self, id: &str, picture: impl FnOnce() -> Option<Picture>) {
        if self.found.is_none() && self.wanted.as_deref() == Some(id) {
            self.found = picture();
        }
    }
}

/// An image block's kind and base64 (`{"type":"image","source":{"type":"base64",…}}`).
fn inline_image(part: &Value) -> Option<Picture> {
    let source = part.get("source")?;
    (source.get("type")?.as_str()? == "base64").then_some(())?;
    Some(Picture::Inline {
        mime: source.get("media_type")?.as_str()?.to_owned(),
        data: source.get("data")?.as_str()?.to_owned(),
    })
}

/// A `data:image/png;base64,…` address as a picture.
fn data_url(url: &str) -> Option<Picture> {
    let (head, data) = url.strip_prefix("data:")?.split_once(',')?;
    let mime = head.strip_suffix(";base64")?;
    Some(Picture::Inline { mime: mime.to_owned(), data: data.to_owned() })
}

/// A picture's kind, by its file's extension.
fn mime_of_path(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let kind = match lower.rsplit('.').next().unwrap_or_default() {
        "jpg" | "jpeg" => "jpeg",
        "gif" => "gif",
        "webp" => "webp",
        "heic" => "heic",
        _ => "png",
    };
    format!("image/{kind}")
}

/// The pictures in a Codex user message: `input_image` data addresses and `local_image` files.
fn codex_images(payload: &Value, id: &str, pictures: &mut Reading) -> Vec<Image> {
    let parts = payload.get("content").and_then(Value::as_array).into_iter().flatten();
    parts
        .filter_map(|part| match part.get("type").and_then(Value::as_str) {
            Some("input_image") => {
                let url = part.get("image_url").and_then(Value::as_str).unwrap_or_default();
                let mime = url.strip_prefix("data:").and_then(|rest| rest.split(';').next()).unwrap_or("image/png");
                Some((mime.to_owned(), data_url(url)))
            }
            Some("local_image") => {
                let path = part.get("path").and_then(Value::as_str).unwrap_or_default();
                Some((mime_of_path(path), Some(Picture::File(path.into()))))
            }
            _ => None,
        })
        .enumerate()
        .map(|(index, (mime, picture))| {
            let image_id = format!("{id}/{index}");
            pictures.met(&image_id, || picture);
            Image { id: image_id, name: format!("Image #{}", index + 1), mime }
        })
        .collect()
}

/// The picture `id` (an [`Image`]'s) in a conversation's lines: Codex's rollout when `codex`, else
/// Claude Code's transcript.
#[profiling::function]
pub fn picture(lines: impl Iterator<Item = String>, codex: bool, id: &str) -> Option<Picture> {
    let mut pictures = Reading { wanted: Some(id.to_owned()), ..Reading::default() };
    if codex {
        codex_reading(lines, &mut pictures);
    } else {
        claude_reading(lines, &mut pictures);
    }
    pictures.found
}

/// A tool call: which tool, on one line, what it worked on and how it went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Call {
    /// `Read`, `Edit`, `Write`, `Bash`, `Grep`, `WebFetch`, `Task`…: Codex's tools by the
    /// same names where they do the same.
    pub tool: String,
    /// What the step did, as a run's summary counts it (`agents::steps::Kind::name`): `read`,
    /// `command`, `mcp`…, the same for every agent.
    pub kind: &'static str,
    /// The MCP server a tool comes from, as people know it (`ClickUp`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// For an edit: lines it adds and removes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<usize>,
    /// `running` until its result is in, then `ok` or `error`.
    pub status: &'static str,
    /// The start of a command's output, or of a failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// An edit's lines, as a diff shows them: at most [`DIFF_LINES`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diff: Vec<DiffLine>,
    /// The transcript's id for the call, which its result and a subagent's record name.
    #[serde(skip)]
    pub use_id: Option<String>,
}

/// One line of an edit: `context`, `added` or `removed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    pub kind: &'static str,
    pub text: String,
}

/// The most lines of an edit's diff a turn carries.
pub const DIFF_LINES: usize = 40;

/// Lines of `text`, all of one kind, onto `diff` while it has room.
fn diff_lines(diff: &mut Vec<DiffLine>, kind: &'static str, text: &str) {
    for line in text.lines() {
        if diff.len() >= DIFF_LINES {
            return;
        }
        diff.push(DiffLine { kind, text: line.to_owned() });
    }
}

impl Call {
    /// A call of `tool`, its kind read from the name; an MCP tool's line names its server, when
    /// the line has nothing else to say.
    fn new(tool: &str, title: String) -> Self {
        let server = crate::agents::steps::mcp(tool);
        let title = match &server {
            Some((server, name)) if title == tool => format!("{server}: {name}"),
            _ => title,
        };
        Self {
            tool: tool.to_owned(),
            kind: crate::agents::steps::Kind::of(tool).name(),
            server: server.map(|(server, _)| server),
            title,
            path: None,
            command: None,
            added: None,
            removed: None,
            status: "running",
            output: None,
            diff: Vec::new(),
            use_id: None,
        }
    }

    /// Takes in the call's result: how it went, and what of it to show.
    fn finish(&mut self, failed: bool, text: &str) {
        self.status = if failed { "error" } else { "ok" };
        if failed || self.tool == "Bash" {
            let lines: Vec<&str> = text.trim_end().lines().take(OUTPUT_LINES).collect();
            self.output = Some(lines.join("\n")).filter(|output| !output.trim().is_empty());
        }
    }
}

/// How many lines `text` has, an edit's count: none for nothing.
fn line_count(text: &str) -> usize {
    if text.is_empty() { 0 } else { text.lines().count().max(1) }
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

/// A Claude Code tool call with what it works on: the file, the command, an edit's lines.
fn claude_call(name: &str, input: &Value) -> Call {
    let field = |key: &str| input.get(key).and_then(Value::as_str);
    let tool = if name == "Agent" { "Task" } else { name };
    let mut call = Call::new(tool, tool_line(name, input));
    call.path = field("file_path").or_else(|| field("notebook_path")).or_else(|| field("path")).map(str::to_owned);
    if name == "Bash" {
        call.command = field("command").map(|command| cut(command, COMMAND_CHARS).0);
    }
    let edits: Vec<&Value> = match name {
        "Edit" => vec![input],
        "MultiEdit" => {
            input.get("edits").and_then(Value::as_array).map(|edits| edits.iter().collect()).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    for edit in &edits {
        let text = |key: &str| edit.get(key).and_then(Value::as_str).unwrap_or_default();
        diff_lines(&mut call.diff, "removed", text("old_string"));
        diff_lines(&mut call.diff, "added", text("new_string"));
    }
    if !edits.is_empty() {
        let count = |key: &str| {
            edits.iter().map(|edit| line_count(edit.get(key).and_then(Value::as_str).unwrap_or_default())).sum()
        };
        call.removed = Some(count("old_string"));
        call.added = Some(count("new_string"));
    }
    if name == "Write" {
        call.added = Some(line_count(field("content").unwrap_or_default()));
        diff_lines(&mut call.diff, "added", field("content").unwrap_or_default());
    }
    call
}

/// A tool result's text: a string, or the text of its parts.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            parts.iter().filter_map(|part| part.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// The turns of a Claude Code transcript (its JSON lines), in order. Subagents' own turns are left
/// out, as are notes Claude Code adds itself.
pub fn claude(lines: impl Iterator<Item = String>) -> Vec<Turn> {
    claude_reading(lines, &mut Reading::none())
}

/// [`claude`], with the model that answered last (`claude-opus-5-5`), when the transcript says.
#[profiling::function]
pub fn claude_with_model(lines: impl Iterator<Item = String>) -> (Vec<Turn>, Option<String>) {
    let mut reading = Reading::none();
    let turns = claude_reading(lines, &mut reading);
    (turns, reading.model)
}

/// A conversation's file (Claude Code's transcript, a Codex rollout, an Antigravity transcript)
/// read as it grows: each read parses only what was appended since the last, on top of the turns
/// already read, and starts over when the file was replaced or got shorter. A long session is tens
/// of megabytes, too slow to read whole each time it grows or a phone opens it.
pub struct TranscriptFile {
    agent: crate::agents::Agent,
    turns: Vec<Turn>,
    /// Where each tool call is, by its id, for its result to find: Claude's, and Codex's (a code
    /// cell can make several).
    claude_calls: std::collections::HashMap<String, usize>,
    codex_calls: std::collections::HashMap<String, Vec<usize>>,
    /// Antigravity's calls still waiting for their results, oldest first.
    waiting: std::collections::VecDeque<usize>,
    reading: Reading,
    /// Which file was read (its inode), and how far: to the end of its last whole line.
    read: Option<(u64, u64)>,
    /// The whole lines read so far: a Codex turn's id is the number of its line.
    lines: usize,
}

impl TranscriptFile {
    #[must_use]
    pub fn new(agent: crate::agents::Agent) -> Self {
        Self {
            agent,
            turns: Vec::new(),
            claude_calls: std::collections::HashMap::new(),
            codex_calls: std::collections::HashMap::new(),
            waiting: std::collections::VecDeque::new(),
            reading: Reading::none(),
            read: None,
            lines: 0,
        }
    }

    /// Reads what was appended to `path` since the last read. A line still being written is left
    /// for the next. Answers the first turn that's new or changed (0 when it started over), or none
    /// when nothing is. Blocks.
    #[profiling::function]
    pub fn read(&mut self, path: &std::path::Path) -> std::io::Result<Option<usize>> {
        use std::io::{Read as _, Seek as _};
        use std::os::unix::fs::MetadataExt as _;
        let mut file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        let (from, restarted) = match self.read {
            Some((inode, offset)) if inode == meta.ino() && offset <= meta.len() => (offset, false),
            _ => {
                *self = Self::new(self.agent);
                (0, true)
            }
        };
        file.seek(std::io::SeekFrom::Start(from))?;
        let mut added = Vec::new();
        file.read_to_end(&mut added)?;
        let whole = added.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1);
        // Every whole line, empty ones too, so a Codex line keeps its number; what follows the last
        // newline is nothing.
        let mut lines: Vec<String> = added[..whole]
            .split(|byte| *byte == b'\n')
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect();
        lines.pop();
        let before = self.turns.len();
        let mut touched = before;
        let first = self.lines;
        self.lines += lines.len();
        match self.agent {
            crate::agents::Agent::Claude => claude_more(
                lines.into_iter().filter(|line| !line.is_empty()),
                &mut self.turns,
                &mut self.claude_calls,
                &mut self.reading,
                &mut touched,
            ),
            crate::agents::Agent::Codex => codex_more(
                lines.into_iter().enumerate().map(|(index, line)| (first + index, line)),
                &mut self.turns,
                &mut self.codex_calls,
                &mut self.reading,
                &mut touched,
            ),
            crate::agents::Agent::Antigravity => antigravity_more(
                lines.into_iter(),
                &mut self.turns,
                &mut self.waiting,
                &mut self.reading.model,
                &mut touched,
            ),
        }
        self.read = Some((meta.ino(), from + whole as u64));
        Ok(if restarted { Some(0) } else { (touched < self.turns.len()).then_some(touched) })
    }

    /// The agent whose file this is.
    #[must_use]
    pub fn agent(&self) -> crate::agents::Agent {
        self.agent
    }

    /// The turns read so far.
    #[must_use]
    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// The model that answered last.
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        self.reading.model.as_deref()
    }
}

/// A subagent's own transcript (`subagents/agent-<id>.jsonl`), whose lines are all its side chain.
pub fn subagent(lines: impl Iterator<Item = String>) -> Vec<Turn> {
    claude_reading(lines, &mut Reading { sidechain: true, ..Reading::default() })
}

/// Marks each subagent's call in the conversation with its id: `links` maps the call's tool use
/// to the subagent.
#[profiling::function]
pub fn link_agents<S: std::hash::BuildHasher>(
    turns: &mut [Turn],
    links: &std::collections::HashMap<String, String, S>,
) {
    for turn in turns {
        if let Some(agent) = turn.call.as_ref().and_then(|call| call.use_id.as_ref()).and_then(|id| links.get(id)) {
            turn.agent = Some(agent.clone());
        }
    }
}

/// A message you typed while the agent was working, as the user entry it stands for: Claude Code
/// hands such a message over mid-turn and records it as a `queued_command` attachment, with your
/// text and pictures as its prompt. Messages from other sessions (`peer`) and task notifications are
/// queued the same way but aren't yours, so they stay out.
fn queued_prompt(entry: &Value) -> Option<Value> {
    let attachment = entry.get("attachment")?;
    let yours = attachment.pointer("/origin/kind").and_then(Value::as_str) == Some("human")
        || attachment.get("humanTurn").and_then(Value::as_bool) == Some(true);
    if attachment.get("type").and_then(Value::as_str) != Some("queued_command")
        || attachment.get("commandMode").and_then(Value::as_str) != Some("prompt")
        || !yours
    {
        return None;
    }
    let message = serde_json::json!({ "role": "user", "content": attachment.get("prompt")?.clone() });
    let mut user = entry.clone();
    let fields = user.as_object_mut()?;
    fields.remove("attachment");
    fields.insert("type".to_owned(), Value::from("user"));
    fields.insert("message".to_owned(), message);
    Some(user)
}

fn claude_reading(lines: impl Iterator<Item = String>, pictures: &mut Reading) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    claude_more(lines, &mut turns, &mut std::collections::HashMap::new(), pictures, &mut 0);
    turns
}

/// Reads more of a Claude transcript on top of `turns`: `calls` says where each tool call is, by its
/// id, for its result to find, even one read before. `touched` is lowered to the first turn read
/// before that a result changed.
fn claude_more(
    lines: impl Iterator<Item = String>,
    turns: &mut Vec<Turn>,
    calls: &mut std::collections::HashMap<String, usize>,
    pictures: &mut Reading,
    touched: &mut usize,
) {
    for line in lines {
        // A background agent's line is left out of the main conversation: not even parsed, as
        // a long session holds hundreds of megabytes of them.
        if !pictures.sidechain && line.contains("\"isSidechain\":true") {
            continue;
        }
        let Ok(mut entry) = serde_json::from_str::<Value>(&line) else { continue };
        if entry.get("type").and_then(Value::as_str) == Some("attachment") {
            let Some(queued) = queued_prompt(&entry) else { continue };
            entry = queued;
        }
        if !pictures.sidechain && entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let id = entry.get("uuid").and_then(Value::as_str).unwrap_or_default().to_owned();
        let at = entry.get("timestamp").and_then(Value::as_str).and_then(iso_to_unix);
        let parts = entry.get("message").and_then(|message| message.get("content")).and_then(Value::as_array);
        match entry.get("type").and_then(Value::as_str) {
            Some("user") => {
                for part in parts.into_iter().flatten() {
                    if part.get("type").and_then(Value::as_str) == Some("tool_result")
                        && let Some(&at) = part.get("tool_use_id").and_then(Value::as_str).and_then(|id| calls.get(id))
                        && let Some(call) = turns[at].call.as_mut()
                    {
                        *touched = (*touched).min(at);
                        let failed = part.get("is_error").and_then(Value::as_bool) == Some(true);
                        call.finish(failed, &result_text(part.get("content").unwrap_or(&Value::Null)));
                        // What the tool showed the agent: an image it read, a screenshot.
                        let shown = part.get("content").and_then(Value::as_array).into_iter().flatten();
                        for image in shown.filter(|part| part.get("type").and_then(Value::as_str) == Some("image")) {
                            let turn = &mut turns[at];
                            let id = format!("{}/{}", turn.id, turn.images.len());
                            pictures.met(&id, || inline_image(image));
                            let mime =
                                image.pointer("/source/media_type").and_then(Value::as_str).unwrap_or("image/png");
                            turn.images.push(Image {
                                id,
                                name: format!("Image #{}", turn.images.len() + 1),
                                mime: mime.to_owned(),
                            });
                        }
                    }
                }
                let images = parts
                    .into_iter()
                    .flatten()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("image"))
                    .enumerate()
                    .map(|(index, image)| {
                        let image_id = format!("{id}/{index}");
                        pictures.met(&image_id, || inline_image(image));
                        let mime = image.pointer("/source/media_type").and_then(Value::as_str).unwrap_or("image/png");
                        Image { id: image_id, name: format!("Image #{}", index + 1), mime: mime.to_owned() }
                    })
                    .collect::<Vec<_>>();
                // A subagent's task is its first prompt, on its side chain like the rest of it.
                let typed = if pictures.sidechain {
                    let mut own = entry.clone();
                    if let Some(fields) = own.as_object_mut() {
                        fields.remove("isSidechain");
                    }
                    crate::agents::prompts::typed_prompt(&own)
                } else {
                    crate::agents::prompts::typed_prompt(&entry)
                };
                if typed.is_some() || !images.is_empty() {
                    let mut turn = Turn::said(id, "you", typed.unwrap_or_default(), at);
                    turn.images = images;
                    turns.push(turn);
                }
            }
            Some("assistant") => {
                if let Some(model) =
                    entry.pointer("/message/model").and_then(Value::as_str).filter(|model| !model.starts_with('<'))
                {
                    pictures.model = Some(model.to_owned());
                }
                for (index, part) in parts.into_iter().flatten().enumerate() {
                    let id = format!("{id}-{index}");
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let text = part.get("text").and_then(Value::as_str).unwrap_or_default().trim();
                            if !text.is_empty() {
                                turns.push(Turn::said(id, "agent", text.to_owned(), at));
                            }
                        }
                        Some("tool_use") => {
                            let name = part.get("name").and_then(Value::as_str).unwrap_or("Tool");
                            let mut call = claude_call(name, part.get("input").unwrap_or(&Value::Null));
                            if let Some(use_id) = part.get("id").and_then(Value::as_str) {
                                calls.insert(use_id.to_owned(), turns.len());
                                call.use_id = Some(use_id.to_owned());
                            }
                            turns.push(Turn::tool(id, at, call));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// What a Codex shell call runs: the script `bash -lc` is given, or the words joined.
pub(crate) fn codex_command(command: &Value) -> Option<String> {
    let words: Vec<&str> = command.as_array()?.iter().filter_map(Value::as_str).collect();
    match words.as_slice() {
        [_, flag, script] if flag.starts_with('-') && flag.contains('c') => Some((*script).to_owned()),
        _ => Some(words.join(" ")),
    }
}

/// What an `apply_patch` patch does: the first file it touches, whether it only adds files, and the
/// lines it adds and removes.
fn patch_counts(patch: &str) -> (Option<String>, bool, usize, usize) {
    let (mut first, mut only_new, mut added, mut removed) = (None, true, 0, 0);
    for line in patch.lines() {
        for (marker, new) in [("*** Update File: ", false), ("*** Add File: ", true), ("*** Delete File: ", false)] {
            if let Some(touched) = line.strip_prefix(marker) {
                first.get_or_insert_with(|| touched.trim().to_owned());
                only_new &= new;
            }
        }
        if line.starts_with('+') && !line.starts_with("+++") {
            added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            removed += 1;
        }
    }
    let only_new = only_new && first.is_some();
    (first, only_new, added, removed)
}

/// A patch's hunk lines as a diff shows them, its markers left out: at most [`DIFF_LINES`].
fn patch_diff(patch: &str) -> Vec<DiffLine> {
    patch
        .lines()
        .filter(|line| !line.starts_with("***") && !line.starts_with("@@"))
        .filter_map(|line| {
            let (kind, text) = match line.chars().next() {
                Some('+') => ("added", &line[1..]),
                Some('-') => ("removed", &line[1..]),
                Some(' ') => ("context", &line[1..]),
                _ => return None,
            };
            Some(DiffLine { kind, text: text.to_owned() })
        })
        .take(DIFF_LINES)
        .collect()
}

/// A Codex tool call as the same tools Claude names: a shell command is `Bash`, a patch an `Edit`
/// (a `Write` when it only adds files).
fn codex_call(name: &str, arguments: &Value, patch: Option<&str>) -> Call {
    if let Some(patch) =
        patch.or_else(|| (name == "apply_patch").then(|| arguments.get("input").and_then(Value::as_str)).flatten())
    {
        let (file, only_new, added, removed) = patch_counts(patch);
        let tool = if only_new { "Write" } else { "Edit" };
        let title = file.as_deref().map_or_else(|| tool.to_owned(), |file| format!("{tool}: {file}"));
        let mut call = Call::new(tool, cut(&title, TOOL_CHARS).0);
        (call.path, call.added, call.removed) = (file, Some(added), Some(removed));
        call.diff = patch_diff(patch);
        return call;
    }
    let command = arguments
        .get("command")
        .and_then(codex_command)
        .or_else(|| arguments.get("cmd").and_then(Value::as_str).map(str::to_owned));
    match command {
        Some(command) => {
            let mut call =
                Call::new("Bash", cut(&format!("Bash: {}", command.lines().next().unwrap_or_default()), TOOL_CHARS).0);
            call.command = Some(cut(&command, COMMAND_CHARS).0);
            call
        }
        None => Call::new(name, name.to_owned()),
    }
}

/// A Codex tool result: whether it failed, and its output. Older rollouts give JSON with the exit
/// code in `metadata`, newer ones text with "Exit code: N" and the output after "Output:".
fn codex_result(output: &str) -> (bool, String) {
    if let Ok(json) = serde_json::from_str::<Value>(output)
        && let Some(text) = json.get("output").and_then(Value::as_str)
    {
        let code = json.get("metadata").and_then(|metadata| metadata.get("exit_code")).and_then(Value::as_i64);
        return (code.is_some_and(|code| code != 0), text.to_owned());
    }
    let code = output.lines().find_map(|line| {
        line.strip_prefix("Exit code: ")
            .or_else(|| line.strip_prefix("Process exited with code "))
            .and_then(|code| code.trim().parse::<i64>().ok())
    });
    let text = output.split_once("Output:\n").map_or(output, |(_, text)| text);
    (code.is_some_and(|code| code != 0), text.to_owned())
}

/// The turns of a Codex rollout (its JSON lines), in order. Lines are numbered for ids, as Codex
/// gives its items none.
pub fn codex(lines: impl Iterator<Item = String>) -> Vec<Turn> {
    codex_reading(lines, &mut Reading::none())
}

/// A Codex conversation's turns, and the model its last turn ran on.
#[profiling::function]
pub fn codex_with_model(lines: impl Iterator<Item = String>) -> (Vec<Turn>, Option<String>) {
    let mut reading = Reading::none();
    let turns = codex_reading(lines, &mut reading);
    (turns, reading.model)
}

/// A tool a Codex code cell calls, with its arguments as far as they're plain string literals.
pub(crate) struct CellCall {
    pub name: String,
    pub command: Option<String>,
    /// Where the command runs, when it's not the session's folder.
    pub workdir: Option<String>,
    pub patch: Option<String>,
}

/// The tools a Codex code cell calls (`exec`, where Codex writes a little JavaScript that calls
/// `tools.exec_command({cmd: "…"})` and `tools.apply_patch("…")`), in order.
/// Code that calls no tool (Codex looking at its own tools) gives none.
pub(crate) fn exec_cell_calls(code: &str) -> Vec<CellCall> {
    let mut found = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("tools.") {
        rest = &rest[at + "tools.".len()..];
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let after = rest[name.len()..].trim_start();
        let Some(arguments) = after.strip_prefix('(') else { continue };
        let arguments = arguments.trim_start();
        found.push(if arguments.starts_with('{') {
            let (command, workdir) = (js_field(arguments, "cmd"), js_field(arguments, "workdir"));
            CellCall { name, command, workdir, patch: None }
        } else {
            CellCall { name, command: None, workdir: None, patch: js_string(arguments) }
        });
    }
    found
}

/// The string a call's object gives `key` (`{cmd:"…"}`, `{"cmd": "…"}`), in this call alone.
fn js_field(arguments: &str, key: &str) -> Option<String> {
    let own = arguments.split("tools.").next().unwrap_or(arguments);
    own.match_indices(key).find_map(|(at, _)| {
        let value = own[at + key.len()..].trim_start_matches(['"', '\'']).trim_start().strip_prefix(':')?;
        js_string(value.trim_start())
    })
}

/// The JavaScript string literal `text` starts with ("…", '…' or `…`), its escapes read.
fn js_string(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let quote = chars.next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let code: String = chars.by_ref().take(4).collect();
                    out.push(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32)?);
                }
                other => out.push(other),
            },
            c if c == quote => return Some(out),
            c => out.push(c),
        }
    }
    None
}

fn codex_reading(lines: impl Iterator<Item = String>, pictures: &mut Reading) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    codex_more(lines.enumerate(), &mut turns, &mut std::collections::HashMap::new(), pictures, &mut 0);
    turns
}

/// Reads more of a Codex rollout on top of `turns`, each line with its number in the file (a turn's
/// id is the line it came from). `calls` says where each tool call's turns are, by its id, for its
/// result to find: a code cell can make several. `touched` is lowered to the first turn read before
/// that a result changed.
fn codex_more(
    lines: impl Iterator<Item = (usize, String)>,
    turns: &mut Vec<Turn>,
    calls: &mut std::collections::HashMap<String, Vec<usize>>,
    pictures: &mut Reading,
    touched: &mut usize,
) {
    for (number, line) in lines {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        if entry.get("type").and_then(Value::as_str) == Some("turn_context") {
            if let Some(model) = entry.pointer("/payload/model").and_then(Value::as_str) {
                pictures.model = Some(model.to_owned());
            }
            continue;
        }
        if entry.get("type").and_then(Value::as_str) != Some("response_item") {
            continue;
        }
        let payload = entry.get("payload").unwrap_or(&Value::Null);
        let id = format!("c-{number}");
        let at = entry.get("timestamp").and_then(Value::as_str).and_then(iso_to_unix);
        let field = |key: &str| payload.get(key).and_then(Value::as_str);
        let mut push_call = |turn_id: String, call: Call, turns: &mut Vec<Turn>| {
            if let Some(call_id) = field("call_id") {
                calls.entry(call_id.to_owned()).or_default().push(turns.len());
            }
            turns.push(Turn::tool(turn_id, at, call));
        };
        match field("type") {
            Some("message") => {
                let text = payload
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("output_text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                match field("role") {
                    Some("user") => {
                        let images = codex_images(payload, &id, pictures);
                        let typed = crate::agents::codex_sessions::typed(payload);
                        if typed.is_some() || !images.is_empty() {
                            let mut turn = Turn::said(id, "you", typed.unwrap_or_default(), at);
                            turn.images = images;
                            turns.push(turn);
                        }
                    }
                    Some("assistant") if !text.trim().is_empty() => {
                        turns.push(Turn::said(id, "agent", text.trim().to_owned(), at));
                    }
                    _ => {}
                }
            }
            Some("function_call") => {
                let name = field("name").unwrap_or("tool");
                let arguments: Value = field("arguments")
                    .and_then(|arguments| serde_json::from_str(arguments).ok())
                    .unwrap_or(Value::Null);
                push_call(id, codex_call(name, &arguments, None), turns);
            }
            Some("custom_tool_call") if field("name") == Some("exec") => {
                for (index, cell) in exec_cell_calls(field("input").unwrap_or_default()).into_iter().enumerate() {
                    let arguments = cell.command.map_or(Value::Null, |command| serde_json::json!({ "cmd": command }));
                    push_call(
                        format!("{id}-{index}"),
                        codex_call(&cell.name, &arguments, cell.patch.as_deref()),
                        turns,
                    );
                }
            }
            Some("custom_tool_call") => {
                let name = field("name").unwrap_or("tool");
                let patch = (name == "apply_patch").then(|| field("input")).flatten();
                push_call(id, codex_call(name, &Value::Null, patch), turns);
            }
            Some("local_shell_call") => {
                let arguments = payload.get("action").cloned().unwrap_or(Value::Null);
                let mut call = codex_call("shell", &arguments, None);
                if field("status") == Some("completed") {
                    call.status = "ok";
                }
                push_call(id, call, turns);
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let output = match payload.get("output") {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    None => String::new(),
                };
                let (failed, text) = codex_result(&output);
                for &at in field("call_id").and_then(|call_id| calls.get(call_id)).into_iter().flatten() {
                    if let Some(call) = turns[at].call.as_mut() {
                        *touched = (*touched).min(at);
                        call.finish(failed, &text);
                    }
                }
            }
            _ => {}
        }
    }
}

/// An Antigravity tool call's argument: Antigravity writes each one as JSON (`"\"ls src\""`), so
/// the string inside, else the value as it is.
pub(crate) fn antigravity_argument(arguments: &Value, name: &str) -> Option<String> {
    let value = arguments.get(name)?.as_str()?;
    Some(serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned()))
}

/// An Antigravity tool call as the same tools Claude names: a command is `Bash`, a new file a
/// `Write`, a read a `Read`; anything else by its own name.
fn antigravity_call(name: &str, arguments: &Value) -> Call {
    let path = antigravity_argument(arguments, "Path").or_else(|| antigravity_argument(arguments, "TargetFile"));
    let file_name = path.as_deref().map(|path| path.rsplit('/').next().unwrap_or(path).to_owned());
    match name {
        "run_command" => {
            let command = antigravity_argument(arguments, "CommandLine").unwrap_or_default();
            let mut call =
                Call::new("Bash", cut(&format!("Bash: {}", command.lines().next().unwrap_or_default()), TOOL_CHARS).0);
            call.command = Some(cut(&command, COMMAND_CHARS).0);
            call
        }
        "write_file" => {
            let content = antigravity_argument(arguments, "Content").unwrap_or_default();
            let mut call = Call::new("Write", cut(&format!("Write: {}", file_name.unwrap_or_default()), TOOL_CHARS).0);
            (call.path, call.added, call.removed) = (path, Some(line_count(&content)), Some(0));
            diff_lines(&mut call.diff, "added", &content);
            call
        }
        "read_file" => {
            let mut call = Call::new("Read", cut(&format!("Read: {}", file_name.unwrap_or_default()), TOOL_CHARS).0);
            call.path = path;
            call
        }
        // A tool of an MCP server, by the server's name.
        "call_mcp_tool" => {
            let server = antigravity_argument(arguments, "ServerName").unwrap_or_default();
            let tool = antigravity_argument(arguments, "ToolName").unwrap_or_default();
            let line = if tool.is_empty() { server.clone() } else { format!("{server}: {tool}") };
            let mut call = Call::new(name, cut(&line, TOOL_CHARS).0);
            call.kind = crate::agents::steps::Kind::Mcp.name();
            call.server = Some(crate::agents::steps::server_name(&server));
            call
        }
        _ => {
            let mut call = Call::new(name, name.to_owned());
            call.path = path;
            call
        }
    }
}

/// What a step's result says: for a command, its output after "Command output:".
fn antigravity_output(content: &str) -> String {
    content.split_once("Command output:").map_or(content, |(_, output)| output).trim().replace('\r', "")
}

/// An Antigravity conversation, from its `transcript.jsonl`: what you asked (inside
/// `<USER_REQUEST>`), the agent's answers and its tool steps, each finished by the result that
/// follows it; and the model it last ran on.
#[profiling::function]
pub fn antigravity(lines: impl Iterator<Item = String>) -> (Vec<Turn>, Option<String>) {
    let mut turns: Vec<Turn> = Vec::new();
    let mut model = None;
    antigravity_more(lines, &mut turns, &mut std::collections::VecDeque::new(), &mut model, &mut 0);
    (turns, model)
}

/// Reads more of an Antigravity transcript on top of `turns`: `waiting` holds the calls still
/// waiting for their results, oldest first. `touched` is lowered to the first turn read before that
/// a result changed.
fn antigravity_more(
    lines: impl Iterator<Item = String>,
    turns: &mut Vec<Turn>,
    waiting: &mut std::collections::VecDeque<usize>,
    model: &mut Option<String>,
    touched: &mut usize,
) {
    for line in lines {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        let field = |key: &str| entry.get(key).and_then(Value::as_str);
        let step = entry.get("step_index").and_then(Value::as_u64).unwrap_or_default();
        let at = field("created_at").and_then(iso_to_unix);
        let content = field("content").unwrap_or_default();
        match field("type") {
            Some("USER_INPUT") => {
                let asked = crate::agents::antigravity_sessions::asked(content);
                if !asked.is_empty() {
                    turns.push(Turn::said(format!("a-{step}"), "you", asked.to_owned(), at));
                }
            }
            Some("PLANNER_RESPONSE") => {
                if let Some(name) = field("model") {
                    *model = Some(name.to_owned());
                }
                if !content.trim().is_empty() {
                    turns.push(Turn::said(format!("a-{step}"), "agent", content.trim().to_owned(), at));
                }
                for (index, call) in entry.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate()
                {
                    let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let call = antigravity_call(name, call.get("args").unwrap_or(&Value::Null));
                    waiting.push_back(turns.len());
                    turns.push(Turn::tool(format!("a-{step}-{index}"), at, call));
                }
            }
            Some("GENERIC") => {
                if let Some(at) = waiting.pop_front()
                    && let Some(call) = turns[at].call.as_mut()
                {
                    *touched = (*touched).min(at);
                    let failed = entry.get("exit_code").and_then(Value::as_i64).is_some_and(|code| code != 0);
                    call.finish(failed, &antigravity_output(content));
                }
            }
            _ => {}
        }
    }
}

/// The turns that are new or changed since `before` (a tool call finishing changes it), in order:
/// what a phone following a pane is sent.
pub fn upserts<S: std::hash::BuildHasher>(
    before: &std::collections::HashMap<String, Turn, S>,
    now: &[Turn],
) -> Vec<Turn> {
    now.iter().filter(|turn| before.get(&turn.id) != Some(*turn)).cloned().collect()
}

/// A turn as sent: its text cut to what a phone is given (an agent's answer kept whole up to
/// [`AGENT_CHARS`]), and whether it was.
pub fn trimmed(mut turn: Turn) -> (Turn, bool) {
    let most = if turn.who == "agent" { AGENT_CHARS } else { TURN_CHARS };
    let (text, was_cut) = cut(&turn.text, most);
    turn.text = text;
    (turn, was_cut)
}

/// The page of `turns` that ends just before the turn `before` (the newest page without one),
/// at most `PAGE` turns, with long texts cut.
#[profiling::function]
pub fn page(turns: Vec<Turn>, before: Option<&str>) -> Page {
    let end = before.and_then(|id| turns.iter().position(|turn| turn.id == id)).unwrap_or(turns.len());
    let start = end.saturating_sub(PAGE);
    let earlier = (start > 0).then(|| turns[start].id.clone());
    let mut truncated_turns = Vec::new();
    let turns = turns
        .into_iter()
        .skip(start)
        .take(end - start)
        .map(|turn| {
            let (turn, was_cut) = trimmed(turn);
            if was_cut {
                truncated_turns.push(turn.id.clone());
            }
            turn
        })
        .collect();
    Page { turns, earlier, truncated_turns }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_sent_to_another_mac_reads_back_the_same() {
        let turns = claude(CLAUDE_TOOLS.lines().map(str::to_owned));
        assert_ne!(turns.len(), 0);
        for mut turn in turns {
            let sent = serde_json::to_value(&turn).expect("a turn serializes");
            // The transcript's own id for a call stays on the Mac that read it.
            if let Some(call) = turn.call.as_mut() {
                call.use_id = None;
            }
            assert_eq!(Turn::from_json(&sent), Some(turn));
        }
        // An older Mac's turn has no kind: it's read from the tool's name.
        let older =
            serde_json::json!({"id": "a1-0", "who": "tool", "text": "Bash: ls", "tool": "Bash", "status": "ok"});
        assert_eq!(Turn::from_json(&older).and_then(|turn| turn.call).map(|call| call.kind), Some("command"));
    }

    #[test]
    fn an_inline_picture_is_saved_once_under_its_name() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let picture = Picture::Inline { mime: "image/png".into(), data: "aGVsbG8=".into() };
        let path = picture.saved_in(folder.path(), "u1/0").expect("it's saved");
        assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("u1-0.png"));
        assert_eq!(std::fs::read(&path).ok().as_deref(), Some(&b"hello"[..]));
        let broken = Picture::Inline { mime: "image/png".into(), data: "not base64!".into() };
        assert_eq!(broken.saved_in(folder.path(), "u2/0"), None);
    }

    const CLAUDE: &str = r#"{"type":"user","uuid":"u1","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"Fix the failing filter test"}}
{"type":"assistant","uuid":"a1","timestamp":"2026-12-12T10:00:02Z","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"tool_use","name":"Read","input":{"file_path":"src/lists/filter.ts"}}]}}
{"type":"user","uuid":"r1","timestamp":"2026-12-12T10:00:03Z","message":{"role":"user","content":[{"type":"tool_result","content":"…"}]}}
{"type":"assistant","uuid":"a2","timestamp":"2026-12-12T10:00:05Z","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"pnpm test filter\npnpm lint"}}]}}
{"type":"assistant","uuid":"a3","isSidechain":true,"message":{"content":[{"type":"text","text":"a subagent's words"}]}}
{"type":"user","uuid":"m1","isMeta":true,"message":{"role":"user","content":"<system-reminder>note</system-reminder>"}}
{"type":"assistant","uuid":"a4","timestamp":"2026-12-12T10:00:20Z","message":{"content":[{"type":"text","text":"The test expected the old order."}]}}"#;

    #[test]
    fn a_growing_transcript_reads_only_what_was_appended() {
        use std::io::Write as _;
        let call = r#"{"type":"assistant","uuid":"a1","message":{"model":"claude-opus","content":[{"type":"text","text":"Running the tests."},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}]}}"#;
        let prompt = r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"Fix the retry"}}"#;
        let result = r#"{"type":"user","uuid":"r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#;
        let side = r#"{"type":"assistant","uuid":"s1","isSidechain":true,"message":{"content":[{"type":"text","text":"in the background"}]}}"#;
        let all = [prompt, call, side, result];
        let whole = claude(all.iter().map(|line| (*line).to_owned()));
        let folder = tempfile::tempdir().expect("a temp folder");
        let path = folder.path().join("session.jsonl");
        let mut file = std::fs::File::create(&path).expect("the transcript");
        // The tool call first, and its result half written: the half line waits.
        write!(file, "{prompt}\n{call}\n{side}\n{}", &result[..20]).expect("written");
        let mut growing = TranscriptFile::new(crate::agents::Agent::Claude);
        growing.read(&path).expect("read");
        // You, the agent's words and its tool call, the call still running.
        assert_eq!(growing.turns().len(), 3);
        assert_eq!(growing.model(), Some("claude-opus"));
        writeln!(file, "{}", &result[20..]).expect("written");
        growing.read(&path).expect("read again");
        assert_eq!(growing.turns(), whole.as_slice());
        // Replaced by a shorter one: read from the start.
        std::fs::write(&path, format!("{prompt}\n")).expect("replaced");
        growing.read(&path).expect("read the new one");
        assert_eq!(growing.turns().len(), 1);
    }

    /// Writes `text` to the end of the file at `path`.
    fn append(path: &std::path::Path, text: &str) {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new().append(true).open(path).expect("the file");
        file.write_all(text.as_bytes()).expect("written");
    }

    #[test]
    fn a_growing_codex_rollout_reads_as_the_whole_and_says_what_changed() {
        let lines: Vec<&str> = CODEX_TOOLS.lines().collect();
        // An empty line too: a turn's id is its line's number, and that counts it.
        let all = [lines[0], "", lines[1], lines[2], lines[3], lines[4], lines[5]];
        let folder = tempfile::tempdir().expect("a temp folder");
        let path = folder.path().join("rollout.jsonl");
        std::fs::write(&path, format!("{}\n{}\n{}\n", all[0], all[1], all[2])).expect("written");
        let mut growing = TranscriptFile::new(crate::agents::Agent::Codex);
        assert_eq!(growing.read(&path).expect("read"), Some(0), "the first read is all of it");
        assert_eq!(growing.read(&path).expect("read"), None, "nothing new");
        // The shell call's result, and half the patch: the result changes the call, turn 1.
        append(&path, &format!("{}\n{}", all[3], &all[4][..30]));
        assert_eq!(growing.read(&path).expect("read"), Some(1));
        append(&path, &format!("{}\n{}\n{}\n", &all[4][30..], all[5], all[6]));
        assert_eq!(growing.read(&path).expect("read"), Some(2));
        let whole = codex(all.iter().map(|line| (*line).to_owned()));
        assert_eq!(growing.turns(), whole.as_slice());
        assert_eq!(growing.turns()[1].id, "c-2");
        // Replaced: read from the start.
        std::fs::remove_file(&path).expect("removed");
        std::fs::write(&path, format!("{}\n", all[0])).expect("replaced");
        assert_eq!(growing.read(&path).expect("read"), Some(0));
        assert_eq!(growing.turns().len(), 1);
    }

    /// What following eight working Codex panes costs, a look a second each: the whole rollout
    /// parsed at every change and every turn compared, as before, against reading what was
    /// appended and comparing from the first call still running. By hand, in release:
    /// `cargo test --release -p akyba-core eight_working -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, run by hand"]
    #[allow(clippy::cast_precision_loss, reason = "a measurement, printed")]
    fn eight_working_codex_panes() {
        use std::time::{Duration, Instant};
        const PANES: usize = 8;
        const LOOKS: usize = 60;
        // Lines in each rollout to begin with; `AKYBA_BENCH_LINES` for another size.
        let start: usize =
            std::env::var("AKYBA_BENCH_LINES").ok().and_then(|lines| lines.parse().ok()).unwrap_or(1_500);
        let output = "x".repeat(1_500);
        let said = |n: usize| {
            format!(
                r#"{{"timestamp":"2026-12-18T10:00:00Z","type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"Step {n} done: the filter keeps empty names now, and the tests pass."}}]}}}}"#
            )
        };
        let call = |n: usize| {
            format!(
                r#"{{"timestamp":"2026-12-18T10:00:00Z","type":"response_item","payload":{{"type":"function_call","name":"shell","call_id":"k{n}","arguments":"{{\"command\":[\"pnpm\",\"test\",\"step{n}\"]}}"}}}}"#
            )
        };
        let result = |n: usize| {
            format!(
                r#"{{"timestamp":"2026-12-18T10:00:00Z","type":"response_item","payload":{{"type":"function_call_output","call_id":"k{n}","output":"{output}"}}}}"#
            )
        };
        let folder = tempfile::tempdir().expect("a temp folder");
        let paths: Vec<std::path::PathBuf> =
            (0..PANES).map(|pane| folder.path().join(format!("rollout-{pane}.jsonl"))).collect();
        let fill = || {
            for path in &paths {
                let lines: Vec<String> = (0..start / 3).flat_map(|n| [call(n), result(n), said(n)]).collect();
                std::fs::write(path, lines.join("\n") + "\n").expect("written");
            }
        };
        // One look's change on every pane: a call, and on the next look its result and an answer.
        let grow = |look: usize| {
            for path in &paths {
                let n = start + look;
                let text =
                    if look.is_multiple_of(2) { call(n) + "\n" } else { format!("{}\n{}\n", result(n - 1), said(n)) };
                append(path, &text);
            }
        };
        // Before: the whole rollout parsed on every change, every turn cut and compared.
        fill();
        let size = std::fs::metadata(&paths[0]).map(|meta| meta.len()).unwrap_or_default();
        let mut sent: Vec<std::collections::HashMap<String, Turn>> = vec![std::collections::HashMap::new(); PANES];
        let mut before = Duration::ZERO;
        for look in 0..LOOKS {
            grow(look);
            let started = Instant::now();
            for (pane, path) in paths.iter().enumerate() {
                let lines: Vec<String> =
                    std::fs::read_to_string(path).expect("read").lines().map(str::to_owned).collect();
                let (turns, _) = codex_with_model(lines.into_iter());
                let turns: Vec<Turn> = turns.into_iter().map(|turn| trimmed(turn).0).collect();
                for turn in upserts(&sent[pane], &turns) {
                    sent[pane].insert(turn.id.clone(), turn);
                }
            }
            before += started.elapsed();
        }

        // Now: what was appended, compared from the first call still running.
        fill();
        let mut files: Vec<TranscriptFile> =
            (0..PANES).map(|_| TranscriptFile::new(crate::agents::Agent::Codex)).collect();
        let mut held: Vec<Vec<Turn>> = vec![Vec::new(); PANES];
        let mut sent: Vec<std::collections::HashMap<String, Turn>> = vec![std::collections::HashMap::new(); PANES];
        let mut now = Duration::ZERO;
        for look in 0..LOOKS {
            grow(look);
            let started = Instant::now();
            for (pane, path) in paths.iter().enumerate() {
                let open = held[pane]
                    .iter()
                    .position(|turn| turn.call.as_ref().is_some_and(|call| call.status == "running"))
                    .unwrap_or(held[pane].len());
                files[pane].read(path).expect("read");
                let tail = files[pane].turns()[open..].to_vec();
                held[pane].truncate(open);
                held[pane].extend(tail.iter().cloned());
                let tail: Vec<Turn> = tail.into_iter().map(|turn| trimmed(turn).0).collect();
                for turn in upserts(&sent[pane], &tail) {
                    sent[pane].insert(turn.id.clone(), turn);
                }
            }
            now += started.elapsed();
        }
        // The first look of each reads the whole file in both; the rest is what a second costs.
        let per_look = |total: Duration| total.as_secs_f64() * 1000.0 / LOOKS as f64;
        println!(
            "{PANES} working Codex panes, {start} lines ({:.1} MB) each, {LOOKS} looks: before {:.1} ms a look ({:.1}% of a core at one a second), now {:.2} ms a look ({:.2}%)",
            size as f64 / 1e6,
            per_look(before),
            per_look(before) / 10.0,
            per_look(now),
            per_look(now) / 10.0
        );
    }

    #[test]
    fn a_growing_antigravity_transcript_reads_as_the_whole() {
        let lines = [
            r#"{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nList src\n</USER_REQUEST>"}"#,
            r#"{"step_index":1,"type":"PLANNER_RESPONSE","model":"gemini-4","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"ls src\""}}]}"#,
            r#"{"step_index":2,"type":"GENERIC","exit_code":0,"content":"Command output:\norders.ts"}"#,
            r#"{"step_index":3,"type":"PLANNER_RESPONSE","model":"gemini-4","content":"Done."}"#,
        ];
        let folder = tempfile::tempdir().expect("a temp folder");
        let path = folder.path().join("transcript.jsonl");
        std::fs::write(&path, format!("{}\n{}\n", lines[0], lines[1])).expect("written");
        let mut growing = TranscriptFile::new(crate::agents::Agent::Antigravity);
        growing.read(&path).expect("read");
        assert_eq!(growing.turns()[1].call.as_ref().map(|call| call.status), Some("running"));
        append(&path, &format!("{}\n{}\n", lines[2], lines[3]));
        assert_eq!(growing.read(&path).expect("read"), Some(1), "the call finished");
        let (whole, model) = antigravity(lines.iter().map(|line| (*line).to_owned()));
        assert_eq!(growing.turns(), whole.as_slice());
        assert_eq!(growing.model(), model.as_deref());
    }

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
                ("c-4", "tool", "Bash: pnpm test login"),
                ("c-5", "tool", "Edit"),
                ("c-6", "agent", "Done."),
            ]
        );
    }

    const CLAUDE_TOOLS: &str = r#"{"type":"user","uuid":"u1","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":[{"type":"text","text":"Make the badge match this"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBOR"}}]}}
{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"pnpm test badge"}}]}}
{"type":"user","uuid":"r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","is_error":true,"content":"FAIL src/badge.test.ts\n  expected blue\n  got grey"}]}}
{"type":"assistant","uuid":"a2","message":{"content":[{"type":"tool_use","id":"tu2","name":"Edit","input":{"file_path":"src/badge.tsx","old_string":"color: grey","new_string":"color: blue\nweight: 500"}}]}}
{"type":"user","uuid":"r2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu2","content":[{"type":"text","text":"The file was updated."}]}]}}
{"type":"assistant","uuid":"a3","message":{"content":[{"type":"tool_use","id":"tu3","name":"Write","input":{"file_path":"src/badge.css","content":"a\nb\nc"}}]}}
{"type":"assistant","uuid":"a4","message":{"content":[{"type":"text","text":"**Done**\n\n- badge is *blue*"}]}}"#;

    #[test]
    fn claude_tool_calls_carry_what_they_worked_on_and_how_it_went() {
        let turns = claude(CLAUDE_TOOLS.lines().map(str::to_owned));
        assert_eq!(turns[0].images, [Image { id: "u1/0".into(), name: "Image #1".into(), mime: "image/png".into() }]);
        assert_eq!(
            picture(CLAUDE_TOOLS.lines().map(str::to_owned), false, "u1/0"),
            Some(Picture::Inline { mime: "image/png".into(), data: "iVBOR".into() })
        );
        assert_eq!(picture(CLAUDE_TOOLS.lines().map(str::to_owned), false, "u1/9"), None);
        assert_eq!(turns[0].text, "Make the badge match this");
        let bash = turns[1].call.as_ref().expect("a call");
        assert_eq!(
            (bash.tool.as_str(), bash.command.as_deref(), bash.status),
            ("Bash", Some("pnpm test badge"), "error")
        );
        assert_eq!(bash.output.as_deref(), Some("FAIL src/badge.test.ts\n  expected blue\n  got grey"));
        let edit = turns[2].call.as_ref().expect("a call");
        let lines: Vec<(&str, &str)> = edit.diff.iter().map(|line| (line.kind, line.text.as_str())).collect();
        assert_eq!(lines, [("removed", "color: grey"), ("added", "color: blue"), ("added", "weight: 500")]);
        assert_eq!(
            (edit.path.as_deref(), edit.added, edit.removed, edit.status, edit.output.as_deref()),
            (Some("src/badge.tsx"), Some(2), Some(1), "ok", None),
            "an edit that worked shows no output"
        );
        let write = turns[3].call.as_ref().expect("a call");
        assert_eq!((write.added, write.status), (Some(3), "running"), "no result yet");
        assert_eq!(write.diff.len(), 3);
        let long = claude_call("Write", &serde_json::json!({"file_path": "a", "content": "x\n".repeat(100)}));
        assert_eq!(long.diff.len(), DIFF_LINES);
        assert_eq!(turns[4].text, "**Done**\n\n- badge is *blue*");
        // Older phones still read the line.
        let json = serde_json::to_value(&turns[2]).expect("json");
        assert_eq!(json["text"], "Edit: src/badge.tsx");
        assert_eq!(json["tool"], "Edit");
        assert_eq!(json["kind"], "edit");
        assert!(json.get("command").is_none() && json.get("images").is_none() && json.get("server").is_none());
    }

    const CODEX_TOOLS: &str = r#"{"timestamp":"2026-12-12T10:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix the login redirect"}]}}
{"timestamp":"2026-12-12T10:00:04Z","type":"response_item","payload":{"type":"function_call","name":"shell","call_id":"k1","arguments":"{\"command\":[\"bash\",\"-lc\",\"pnpm test login\"]}"}}
{"timestamp":"2026-12-12T10:00:05Z","type":"response_item","payload":{"type":"function_call_output","call_id":"k1","output":"{\"output\":\"1 failed\\nlogin.test.ts\",\"metadata\":{\"exit_code\":1}}"}}
{"timestamp":"2026-12-12T10:00:06Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"k2","input":"*** Begin Patch\n*** Update File: src/login.ts\n@@\n-redirect('/')\n+redirect(next)\n+log(next)\n*** End Patch"}}
{"timestamp":"2026-12-12T10:00:07Z","type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"k2","output":"Exit code: 0\nOutput:\nSuccess."}}
{"timestamp":"2026-12-12T10:00:08Z","type":"response_item","payload":{"type":"function_call","name":"shell","call_id":"k3","arguments":"{\"command\":[\"pnpm\",\"test\"]}"}}"#;

    #[test]
    fn codex_tool_calls_map_to_the_same_tools() {
        let turns = codex(CODEX_TOOLS.lines().map(str::to_owned));
        let shell = turns[1].call.as_ref().expect("a call");
        assert_eq!(
            (shell.tool.as_str(), shell.status, shell.output.as_deref()),
            ("Bash", "error", Some("1 failed\nlogin.test.ts"))
        );
        let patch = turns[2].call.as_ref().expect("a call");
        assert_eq!(
            (patch.tool.as_str(), patch.path.as_deref(), patch.added, patch.removed, patch.status),
            ("Edit", Some("src/login.ts"), Some(2), Some(1), "ok")
        );
        assert_eq!(turns[2].text, "Edit: src/login.ts");
        let lines: Vec<(&str, &str)> = patch.diff.iter().map(|line| (line.kind, line.text.as_str())).collect();
        assert_eq!(lines, [("removed", "redirect('/')"), ("added", "redirect(next)"), ("added", "log(next)")]);
        assert_eq!(turns[3].call.as_ref().map(|call| call.status), Some("running"));
    }

    #[test]
    fn pictures_a_tool_showed_and_codex_images_are_named_and_found() {
        let screenshot = r#"{"type":"assistant","uuid":"a1","message":{"content":[{"type":"tool_use","id":"tu1","name":"Read","input":{"file_path":"shot.png"}}]}}
{"type":"user","uuid":"r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","content":[{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"/9j/"}}]}]}}"#;
        let turns = claude(screenshot.lines().map(str::to_owned));
        assert_eq!(turns[0].images.iter().map(|image| image.id.as_str()).collect::<Vec<_>>(), ["a1-0/0"]);
        assert_eq!(
            picture(screenshot.lines().map(str::to_owned), false, "a1-0/0"),
            Some(Picture::Inline { mime: "image/jpeg".into(), data: "/9j/".into() })
        );
        let rollout = r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Like this"},{"type":"input_image","image_url":"data:image/png;base64,iVBOR"},{"type":"local_image","path":"/code/acme-web/mock.jpg"}]}}"#;
        let turns = codex(rollout.lines().map(str::to_owned));
        let images: Vec<(&str, &str)> =
            turns[0].images.iter().map(|image| (image.id.as_str(), image.mime.as_str())).collect();
        assert_eq!(images, [("c-0/0", "image/png"), ("c-0/1", "image/jpeg")]);
        assert_eq!(
            picture(rollout.lines().map(str::to_owned), true, "c-0/1"),
            Some(Picture::File("/code/acme-web/mock.jpg".into()))
        );
    }

    #[test]
    fn what_you_type_while_the_agent_works_is_said_where_it_arrived() {
        let transcript = r#"{"type":"user","uuid":"u1","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"Add a filter to the orders page"}}
{"type":"assistant","uuid":"a1","timestamp":"2026-12-12T10:00:01Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"Read","input":{"file_path":"/code/acme-web/src/orders.ts"}}]}}
{"type":"attachment","uuid":"q1","timestamp":"2026-12-12T10:00:02Z","attachment":{"type":"queued_command","prompt":"Keep the old sort too","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}
{"type":"attachment","uuid":"q2","timestamp":"2026-12-12T10:00:03Z","attachment":{"type":"queued_command","prompt":[{"type":"text","text":"Like this one"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBOR"}}],"commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}
{"type":"attachment","uuid":"q3","timestamp":"2026-12-12T10:00:04Z","attachment":{"type":"queued_command","prompt":"A message from another session","commandMode":"prompt","origin":{"kind":"peer"}}}
{"type":"attachment","uuid":"q4","timestamp":"2026-12-12T10:00:05Z","attachment":{"type":"queued_command","prompt":"<task-notification>done</task-notification>","commandMode":"task-notification","origin":{"kind":"task-notification"}}}
{"type":"attachment","uuid":"n1","attachment":{"type":"edited_text_file","filename":"/code/acme-web/src/orders.ts"}}
{"type":"assistant","uuid":"a2","timestamp":"2026-12-12T10:00:06Z","message":{"role":"assistant","content":[{"type":"text","text":"Both sorts stay."}]}}"#;
        let turns = claude(transcript.lines().map(str::to_owned));
        let said: Vec<(&str, &str)> =
            turns.iter().map(|turn| (turn.who, turn.text.as_str())).filter(|(who, _)| *who != "tool").collect();
        assert_eq!(
            said,
            [
                ("you", "Add a filter to the orders page"),
                ("you", "Keep the old sort too"),
                ("you", "Like this one"),
                ("agent", "Both sorts stay."),
            ]
        );
        let with_picture = turns.iter().find(|turn| turn.id == "q2").expect("the queued message with a picture");
        assert_eq!(with_picture.images.len(), 1);
        assert_eq!(
            picture(transcript.lines().map(str::to_owned), false, "q2/0"),
            Some(Picture::Inline { mime: "image/png".into(), data: "iVBOR".into() })
        );
    }

    #[test]
    fn codex_code_cells_are_the_tools_they_call() {
        let rollout = r#"{"type":"turn_context","payload":{"model":"gpt-6.2-sol"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Add notes and run the tests"}]}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"x1","input":"text(ALL_TOOLS.map(tool => tool.name));\n"}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"x2","input":"text(await tools.apply_patch(\"*** Begin Patch\\n*** Add File: notes.txt\\n+hi\\n*** End Patch\"));\n"}}
{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"x2","output":"Success. Updated the following files:\nA notes.txt"}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"x3","input":"text(await tools.exec_command({cmd:\"pnpm test --filter 'acme'\",yield_time_ms:25000}));\n"}}
{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"x3","output":"Exit code: 0\nOutput:\n2 passed"}}"#;
        let (turns, model) = codex_with_model(rollout.lines().map(str::to_owned));
        assert_eq!(model.as_deref(), Some("gpt-6.2-sol"));
        let calls: Vec<&Call> = turns.iter().filter_map(|turn| turn.call.as_ref()).collect();
        assert_eq!(calls.len(), 2, "the cell that calls no tool shows nothing");
        assert_eq!((calls[0].tool.as_str(), calls[0].path.as_deref()), ("Write", Some("notes.txt")));
        assert_eq!(calls[0].diff.first().map(|line| line.text.as_str()), Some("hi"));
        assert_eq!(calls[0].status, "ok");
        assert_eq!(calls[1].command.as_deref(), Some("pnpm test --filter 'acme'"));
        assert_eq!((calls[1].status, calls[1].output.as_deref()), ("ok", Some("2 passed")));
    }

    #[test]
    fn antigravity_steps_are_you_the_agent_and_its_tools() {
        let transcript = r#"{"step_index":0,"type":"USER_INPUT","created_at":"2026-12-13T10:47:32Z","content":"<USER_REQUEST>\nList src, then add notes.txt\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: now.\n</ADDITIONAL_METADATA>"}
{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-12-13T10:47:32Z","model":"gemini-4-hydrogen-high","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"ls src\"","WaitMsBeforeAsync":"5000"}}]}
{"step_index":2,"type":"GENERIC","exit_code":0,"content":"Created At: now\nCommand exited with code 0.\n\nCommand output:\norders.ts\r\nbadge.ts\r\n"}
{"step_index":3,"type":"PLANNER_RESPONSE","model":"gemini-4-hydrogen-high","tool_calls":[{"name":"write_file","args":{"Content":"\"hi\"","Path":"\"/code/acme-web/notes.txt\""}}]}
{"step_index":4,"type":"GENERIC","content":"Created file."}
{"step_index":5,"type":"PLANNER_RESPONSE","model":"gemini-4-hydrogen-high","content":"Done: src has 2 files."}"#;
        let (turns, model) = antigravity(transcript.lines().map(str::to_owned));
        assert_eq!(model.as_deref(), Some("gemini-4-hydrogen-high"));
        let said: Vec<(&str, &str)> =
            turns.iter().filter(|turn| turn.call.is_none()).map(|turn| (turn.who, turn.text.as_str())).collect();
        assert_eq!(said, [("you", "List src, then add notes.txt"), ("agent", "Done: src has 2 files.")]);
        let calls: Vec<&Call> = turns.iter().filter_map(|turn| turn.call.as_ref()).collect();
        assert_eq!((calls[0].command.as_deref(), calls[0].status), (Some("ls src"), "ok"));
        assert_eq!(calls[0].output.as_deref(), Some("orders.ts\nbadge.ts"));
        assert_eq!((calls[1].tool.as_str(), calls[1].path.as_deref()), ("Write", Some("/code/acme-web/notes.txt")));
        assert_eq!(calls[1].diff.first().map(|line| line.text.as_str()), Some("hi"));
    }

    #[test]
    fn following_sends_only_new_and_changed_turns() {
        let lines: Vec<String> = CLAUDE_TOOLS.lines().map(str::to_owned).collect();
        let before: std::collections::HashMap<String, Turn> =
            claude(lines[..3].iter().cloned()).into_iter().map(|turn| (turn.id.clone(), turn)).collect();
        assert_eq!(upserts(&before, &claude(lines[..3].iter().cloned())), Vec::<Turn>::new());
        let now = claude(lines.iter().cloned());
        let ids: Vec<String> = upserts(&before, &now).into_iter().map(|turn| turn.id).collect();
        assert_eq!(ids, ["a2-0", "a3-0", "a4-0"]);
        // A call finishing is a change.
        let running: std::collections::HashMap<String, Turn> =
            claude(lines[..2].iter().cloned()).into_iter().map(|turn| (turn.id.clone(), turn)).collect();
        let finished = claude(lines[..3].iter().cloned());
        assert_eq!(upserts(&running, &finished).iter().map(|turn| turn.id.as_str()).collect::<Vec<_>>(), ["a1-0"]);
    }

    #[test]
    fn pages_go_back_from_the_newest() {
        let turns: Vec<Turn> =
            (0..100).map(|index| Turn::said(format!("t{index}"), "you", "hi".into(), None)).collect();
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
        let long = Turn::said("t1".into(), "you", "x".repeat(TURN_CHARS + 10), None);
        let answer = Turn::said("t2".into(), "agent", "y".repeat(TURN_CHARS + 10), None);
        let page = page(vec![long, answer], None);
        assert_eq!(page.truncated_turns, ["t1"], "an answer is kept whole up to 32 KB");
        assert_eq!(page.turns[0].text.chars().count(), TURN_CHARS + 1);
        assert_eq!(page.turns[1].text.chars().count(), TURN_CHARS + 10);
        assert_eq!(super::page(Vec::new(), None).turns, Vec::<Turn>::new());
    }
}
