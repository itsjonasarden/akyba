//! Where an assistant lives: a folder of its own under Akyba's data folder
//! (`…/Akyba/assistants/asst-1797000000/`), outside every repository, so nothing is lost when a
//! checkout goes. Settings, instructions, rules and memory are files a person could read; the
//! thread only grows; secrets are never here (what a server signs in with stays with the agent).
//!
//! Every file but the append-only ones is written whole and then renamed into place, so a crash
//! or two writes close together never leave half a file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::policy::{Known, ToolPolicy};
use super::{Assistant, Source};
use crate::agents::Agent;

/// The folder all assistants live in, under Akyba's data folder.
#[must_use]
pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("assistants")
}

/// What an assistant may do with one agent's servers, kept while it runs on another: two agents'
/// servers may share a name and be different ones.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Lent {
    servers: Vec<String>,
    tools: Vec<ToolPolicy>,
    sources: Vec<Source>,
    known: Known,
}

/// The agent and account an assistant is set to run on, as [`Home::other_agents`] names them.
fn runs_with(assistant: &Assistant) -> String {
    let engine = &assistant.engine;
    format!("{}/{}", engine.agent.program(), engine.account.as_deref().unwrap_or_default())
}

/// One assistant's folder and the files in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub dir: PathBuf,
}

impl Home {
    /// The home of assistant `id` under `root`.
    #[must_use]
    pub fn of(root: &Path, id: &str) -> Self {
        Self { dir: root.join(id) }
    }

    #[must_use]
    pub fn settings(&self) -> PathBuf {
        self.dir.join("assistant.json")
    }

    #[must_use]
    pub fn instructions(&self) -> PathBuf {
        self.dir.join("instructions.md")
    }

    #[must_use]
    pub fn rules(&self) -> PathBuf {
        self.dir.join("rules.json")
    }

    #[must_use]
    pub fn memory(&self) -> PathBuf {
        self.dir.join("memory.md")
    }

    #[must_use]
    pub fn cursors(&self) -> PathBuf {
        self.dir.join("cursors.json")
    }

    /// New items waiting for triage.
    #[must_use]
    pub fn pending(&self) -> PathBuf {
        self.dir.join("pending.jsonl")
    }

    /// Triaged items waiting for the digest.
    #[must_use]
    pub fn inbox(&self) -> PathBuf {
        self.dir.join("inbox.jsonl")
    }

    #[must_use]
    pub fn thread(&self) -> PathBuf {
        self.dir.join("thread.jsonl")
    }

    /// What it was asked to say later ([`super::reminders`]).
    #[must_use]
    pub fn reminders(&self) -> PathBuf {
        self.dir.join("reminders.json")
    }

    /// What its jobs are in words, beside what runs them ([`super::jobs`]).
    #[must_use]
    pub fn jobs(&self) -> PathBuf {
        self.dir.join("jobs.json")
    }

    /// What came of its jobs' last runs ([`super::job_runs`]).
    #[must_use]
    pub fn job_runs(&self) -> PathBuf {
        self.dir.join("job-runs.json")
    }

    /// The jobs that can't do their work now, each with why, once the person was told.
    #[must_use]
    pub fn troubles(&self) -> PathBuf {
        self.dir.join("troubles.json")
    }

    /// What it asks once a week to remember ([`super::noticing`]).
    #[must_use]
    pub fn noticing(&self) -> PathBuf {
        self.dir.join("noticing.json")
    }

    /// The weekly look's own folder, as triage has one.
    #[must_use]
    pub fn notice_work(&self) -> PathBuf {
        self.dir.join("work-notice")
    }

    /// How it talks, as the person chose ([`super::personality`]).
    #[must_use]
    pub fn personality(&self) -> PathBuf {
        self.dir.join("personality.json")
    }

    /// How long its messages are, as the person chose ([`super::length`]).
    #[must_use]
    pub fn length(&self) -> PathBuf {
        self.dir.join("length.json")
    }

    /// What it was told it does, and its jobs, as they were ([`super::versions`]).
    #[must_use]
    pub fn versions(&self) -> PathBuf {
        self.dir.join("versions.json")
    }

    #[must_use]
    pub fn sessions(&self) -> PathBuf {
        self.dir.join("sessions.json")
    }

    #[must_use]
    pub fn actions(&self) -> PathBuf {
        self.dir.join("actions.json")
    }

    /// The tools it has met, by server ([`super::policy::Known`]).
    #[must_use]
    pub fn known(&self) -> PathBuf {
        self.dir.join("known.json")
    }

    /// What it was given and told of the servers of each other agent it ran on ([`Lent`]).
    #[must_use]
    pub fn other_agents(&self) -> PathBuf {
        self.dir.join("other-agents.json")
    }

    #[must_use]
    pub fn clock(&self) -> PathBuf {
        self.dir.join("clock.json")
    }

    #[must_use]
    pub fn runs(&self) -> PathBuf {
        self.dir.join("log/runs.jsonl")
    }

    #[must_use]
    pub fn calls(&self) -> PathBuf {
        self.dir.join("log/calls.jsonl")
    }

    /// The commands it ran on this Mac ([`super::commands::Line`]).
    #[must_use]
    pub fn commands(&self) -> PathBuf {
        self.dir.join("log/commands.jsonl")
    }

    /// The empty folder its turns start in, where the frame is written as `AGENTS.md`.
    #[must_use]
    pub fn work(&self) -> PathBuf {
        self.dir.join("work")
    }

    /// Triage's own: it runs beside a turn, and each writes its frame where it starts.
    #[must_use]
    pub fn triage_work(&self) -> PathBuf {
        self.dir.join("work-triage")
    }

    /// Its settings; `None` when the folder has none that read.
    #[must_use]
    pub fn load(&self) -> Option<Assistant> {
        read_json(&self.settings())
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, assistant: &Assistant) -> std::io::Result<()> {
        write_json(&self.settings(), assistant)
    }

    /// `assistant` as it's to be saved. Where it was moved to another agent or account, that one's
    /// servers with what was chosen of them take the place of the ones it leaves, which are kept for
    /// when it comes back; an agent new to it starts with every server off.
    ///
    /// # Errors
    /// When what's kept can't be written.
    pub fn settled(&self, assistant: &Assistant) -> std::io::Result<Assistant> {
        let mut assistant = assistant.clone();
        let Some(before) = self.load() else { return Ok(assistant) };
        let (from, to) = (runs_with(&before), runs_with(&assistant));
        if from == to {
            return Ok(assistant);
        }
        let mut kept: BTreeMap<String, Lent> = read_json(&self.other_agents()).unwrap_or_default();
        let next = kept.remove(&to).unwrap_or_default();
        let known = read_json(&self.known()).unwrap_or_default();
        kept.insert(from, Lent { servers: before.servers, tools: before.tools, sources: before.sources, known });
        write_json(&self.other_agents(), &kept)?;
        write_json(&self.known(), &next.known)?;
        (assistant.servers, assistant.tools, assistant.sources) = (next.servers, next.tools, next.sources);
        Ok(assistant)
    }

    /// Its instructions, in the person's words; empty when there are none yet.
    #[must_use]
    pub fn load_instructions(&self) -> String {
        std::fs::read_to_string(self.instructions()).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save_instructions(&self, text: &str) -> std::io::Result<()> {
        write_atomic(&self.instructions(), text.as_bytes())
    }

    /// The agent sessions it talks in, so a conversation resumes.
    #[must_use]
    pub fn load_sessions(&self) -> Sessions {
        read_json(&self.sessions()).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save_sessions(&self, sessions: &Sessions) -> std::io::Result<()> {
        write_json(&self.sessions(), sessions)
    }
}

/// The agent sessions an assistant's thread runs on, one per agent and account (`claude/main`), so
/// changing its engine starts a new session there and changing back resumes the old one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions {
    #[serde(default)]
    pub by_engine: BTreeMap<String, String>,
    /// The newest thread message each session knows of; what came after is told to it on its next
    /// turn.
    #[serde(default)]
    pub seen: BTreeMap<String, u64>,
    /// How many turns in a row each session has failed.
    #[serde(default)]
    pub failures: BTreeMap<String, u32>,
}

/// After this many failed turns in a row a session is given up for a new one, which is told the
/// thread so far. Once or twice is the network or a plan's limit; a session that can't go on would
/// otherwise fail forever.
const FAILURES: u32 = 3;

impl Sessions {
    /// The key a session is kept under.
    #[must_use]
    pub fn key(agent: Agent, account: Option<&str>) -> String {
        format!("{}/{}", agent.program(), account.unwrap_or(crate::agents::accounts::MAIN))
    }

    #[must_use]
    pub fn get(&self, agent: Agent, account: Option<&str>) -> Option<&str> {
        self.by_engine.get(&Self::key(agent, account)).map(String::as_str)
    }

    /// The session a turn that worked ran in.
    pub fn set(&mut self, agent: Agent, account: Option<&str>, session: &str) {
        let key = Self::key(agent, account);
        self.failures.remove(&key);
        self.by_engine.insert(key, session.to_owned());
    }

    /// Forgets a session the agent no longer resumes, so the next turn starts a new one.
    pub fn forget(&mut self, agent: Agent, account: Option<&str>) {
        let key = Self::key(agent, account);
        self.by_engine.remove(&key);
        self.seen.remove(&key);
        self.failures.remove(&key);
    }

    /// Counts a failed turn; a session that keeps failing is forgotten.
    pub fn failed(&mut self, agent: Agent, account: Option<&str>) {
        let failures = self.failures.entry(Self::key(agent, account)).or_default();
        *failures += 1;
        if *failures >= FAILURES {
            self.forget(agent, account);
        }
    }
}

/// Every assistant under `root`, by id; folders whose settings don't read are left out.
#[must_use]
pub fn list(root: &Path) -> Vec<Assistant> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<Assistant> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| Home { dir: entry.path() }.load())
        .collect();
    found.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    found
}

/// Makes the home of a new assistant: its settings, its instructions and its empty work folder.
///
/// # Errors
/// When the folder or its files can't be written, or an assistant with that id is already there.
pub fn create(root: &Path, assistant: &Assistant, instructions: &str) -> std::io::Result<Home> {
    let home = Home::of(root, &assistant.id);
    if home.settings().exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "an assistant with this id is there"));
    }
    std::fs::create_dir_all(home.work())?;
    home.save(assistant)?;
    home.save_instructions(instructions)?;
    Ok(home)
}

/// Deletes an assistant's home whole.
///
/// # Errors
/// When it can't be removed.
pub fn delete(root: &Path, id: &str) -> std::io::Result<()> {
    // An id is a folder name, never a path: nothing outside the root may go.
    if !super::is_id(id) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not an assistant's id"));
    }
    let home = Home::of(root, id);
    match std::fs::remove_dir_all(&home.dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Reads a JSON file into `T`; `None` when it's missing or doesn't read.
#[must_use]
pub fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok())
}

/// Writes `value` as JSON, whole, then into place.
///
/// # Errors
/// When the file can't be written.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, text.as_bytes())
}

/// Counts the writes, to name each one's temporary file.
static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Writes `bytes` to a file beside `path` and renames it over `path`, so a reader sees the old
/// file or the new one, never a mix.
///
/// # Errors
/// When the file can't be written.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    // A name of its own for each write: two at once must not share a half-written file.
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = path.with_file_name(format!(".{name}.{}-{write}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

/// Appends one JSON line to `path`.
///
/// # Errors
/// When the file can't be written.
pub fn append_line<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let line = serde_json::to_string(value).map_err(std::io::Error::other)?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    // A line a crash cut short gets its end first, so it costs only itself, not the next line too.
    let torn = last_byte(path).is_some_and(|last| last != b'\n');
    if torn {
        writeln!(file)?;
    }
    writeln!(file, "{line}")
}

/// The last byte of a file, without reading the rest; `None` when it's empty or missing.
fn last_byte(path: &Path) -> Option<u8> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::End(-1)).ok()?;
    let mut byte = [0];
    file.read_exact(&mut byte).ok()?;
    Some(byte[0])
}

/// Every line of a JSON-lines file that reads as `T`; a line cut short by a crash is skipped.
#[must_use]
pub fn read_lines<T: for<'de> Deserialize<'de>>(path: &Path) -> Vec<T> {
    std::fs::read_to_string(path)
        .map(|text| text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assistant_is_made_listed_reloaded_and_deleted_whole() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = root(dir.path());
        let mut first = Assistant::new("asst-2".into(), "Spool", Agent::Codex, 2);
        first.engine.triage_model = Some("gpt-6.2-sol".into());
        let home = create(&root, &first, "Watch my mail for acme-web outages.").expect("made");
        create(&root, &Assistant::new("asst-1".into(), "Yin", Agent::Claude, 1), "").expect("made");
        assert!(home.work().is_dir(), "runs start in an empty folder of its own");
        assert!(create(&root, &first, "").is_err(), "an id is never made twice");
        std::fs::create_dir_all(root.join("stray")).expect("a folder with no settings");
        let names: Vec<String> = list(&root).into_iter().map(|assistant| assistant.name).collect();
        assert_eq!(names, ["Yin", "Spool"], "oldest first; a folder without settings isn't one");
        assert_eq!(home.load(), Some(first));
        assert_eq!(home.load_instructions(), "Watch my mail for acme-web outages.");
        delete(&root, "asst-2").expect("deleted");
        assert!(!home.dir.exists());
        assert!(delete(&root, "../asst-1").is_err(), "never a path outside the root");
        assert_eq!(list(&root).len(), 1);
    }

    #[test]
    fn settings_from_before_a_field_was_added_still_read() {
        let older = r#"{"id": "asst-9", "name": "Spool", "engine": {"agent": "antigravity"}}"#;
        let assistant: Assistant = serde_json::from_str(older).expect("reads");
        assert!(assistant.on, "on unless it says otherwise");
        assert_eq!(assistant.notify, crate::assistants::NotifyPolicy::default());
        assert_eq!(assistant.engine.agent, Agent::Antigravity);
    }

    #[test]
    fn a_session_is_kept_per_agent_and_account() {
        let mut sessions = Sessions::default();
        sessions.set(Agent::Claude, None, "0b6f");
        sessions.set(Agent::Claude, Some("3f9a1c"), "77aa");
        assert_eq!(sessions.get(Agent::Claude, None), Some("0b6f"));
        assert_eq!(sessions.get(Agent::Claude, Some("main")), Some("0b6f"), "no account is the main one");
        assert_eq!(sessions.get(Agent::Codex, None), None);
        sessions.forget(Agent::Claude, None);
        assert_eq!(sessions.get(Agent::Claude, None), None);
    }
}
