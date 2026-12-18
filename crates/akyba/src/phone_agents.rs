//! What a pane's Claude Code session shows the phone besides its turns: the model and how full
//! the context is, and the subagents it started. Everything here blocks: it runs off the main
//! thread.

use std::collections::HashMap;
use std::io::{Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use akyba_core::phone::conversation::{self, Turn};
use akyba_core::phone::status::{self, Status};
use akyba_core::phone::subagents::{self, Meta, Subagent};

use crate::workspace::SessionFile;

/// How much of a transcript's end is read for its model.
const TAIL_BYTES: u64 = 256 * 1024;

/// What Akyba's status line last kept for a session.
fn kept(transcript: &Path) -> Option<Status> {
    let session = transcript.file_stem()?.to_str()?;
    let file = crate::agents::status_line::statuses_dir()?.join(format!("{session}.json"));
    status::read(&std::fs::read_to_string(file).ok()?)
}

/// The model in a transcript's last answer, read from its end.
fn tail_model(transcript: &Path) -> Option<String> {
    let mut file = std::fs::File::open(transcript).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(std::io::SeekFrom::Start(length.saturating_sub(TAIL_BYTES))).ok()?;
    let mut tail = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut tail).ok()?;
    status::last_model(&String::from_utf8_lossy(&tail))
}

/// A pane's status, for the pane list: for Codex and Antigravity, the model the last turn ran on.
pub fn pane_status(session: &SessionFile) -> Status {
    match session {
        SessionFile::Claude(transcript) => status::status(kept(transcript), tail_model(transcript).as_deref()),
        SessionFile::Antigravity(transcript) => status::status(None, tail_model(transcript).as_deref()),
        SessionFile::Codex(id) => {
            let rollout = akyba_core::agents::Agent::Codex
                .home()
                .and_then(|home| akyba_core::agents::codex_sessions::rollout(&home, id));
            status::status(None, rollout.and_then(|rollout| tail_model(&rollout)).as_deref())
        }
    }
}

/// A conversation's status when its turns have just been read, with the model they named.
pub fn status_with(transcript: &Path, model: Option<&str>) -> Status {
    status::status(kept(transcript), model)
}

/// The folder a session keeps its subagents in.
fn folder(transcript: &Path) -> PathBuf {
    transcript.with_extension("").join("subagents")
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// A subagent's own turns, by its id.
pub fn conversation_of(transcript: &Path, id: &str) -> Option<Vec<Turn>> {
    if !subagents::valid_id(id) {
        return None;
    }
    let file = std::fs::File::open(folder(transcript).join(format!("agent-{id}.jsonl"))).ok()?;
    let lines = std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok);
    Some(conversation::subagent(lines))
}

/// Which call started each subagent (the call's tool use → the subagent), from their records
/// alone.
pub fn links(transcript: &Path) -> HashMap<String, String> {
    let folder = folder(transcript);
    std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = subagents::id_of(&entry.file_name().to_string_lossy())?.to_owned();
            let meta = subagents::meta(&std::fs::read_to_string(folder.join(format!("agent-{id}.meta.json"))).ok()?)?;
            Some((meta.tool_use_id?, id))
        })
        .collect()
}

/// One subagent as last read: when its files changed, and what they said.
struct Seen {
    changed: (Option<SystemTime>, Option<SystemTime>),
    meta: Meta,
    summary: Subagent,
}

/// A session's subagents, each read again only when its files change.
#[derive(Default)]
pub struct Agents {
    seen: HashMap<String, Seen>,
}

impl Agents {
    /// The session's subagents in the phone's order, and which call started each (the call's tool
    /// use → the subagent), given the conversation's turns.
    pub fn read(&mut self, transcript: &Path, parent: &[Turn]) -> (Vec<Subagent>, HashMap<String, String>) {
        let folder = folder(transcript);
        let ids: Vec<String> = std::fs::read_dir(&folder)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| subagents::id_of(&entry.file_name().to_string_lossy()).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        self.seen.retain(|id, _| ids.contains(id));
        let mut agents = Vec::new();
        let mut links = HashMap::new();
        for id in ids {
            let (log, record) =
                (folder.join(format!("agent-{id}.jsonl")), folder.join(format!("agent-{id}.meta.json")));
            let changed = (modified(&log), modified(&record));
            if self.seen.get(&id).is_none_or(|seen| seen.changed != changed) {
                let meta = std::fs::read_to_string(&record)
                    .ok()
                    .and_then(|text| subagents::meta(&text))
                    .unwrap_or_else(|| Meta {
                        kind: "agent".to_owned(),
                        description: String::new(),
                        tool_use_id: None,
                        finished: false,
                    });
                let turns = conversation_of(transcript, &id).unwrap_or_default();
                let summary = subagents::summary(&id, &meta, &turns, false);
                self.seen.insert(id.clone(), Seen { changed, meta, summary });
            }
            let Some(seen) = self.seen.get(&id) else { continue };
            let mut summary = seen.summary.clone();
            if subagents::call_failed(parent, seen.meta.tool_use_id.as_deref()) {
                summary.status = "error";
            }
            if let Some(call) = &seen.meta.tool_use_id {
                links.insert(call.clone(), id.clone());
            }
            agents.push(summary);
        }
        subagents::sort(&mut agents);
        (agents, links)
    }
}
