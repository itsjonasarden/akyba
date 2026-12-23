//! Antigravity's sessions on this Mac, to search and resume like Claude Code's and Codex's: each
//! conversation's transcript under `~/.gemini/antigravity-cli/brain/<id>/`, summed up by its title
//! (from `annotations/<id>.pbtxt`) and the prompts you typed. Antigravity doesn't write down the
//! folder a conversation ran in; Akyba remembers it for the ones it starts, and the rest resume
//! where you search from.

use std::collections::HashMap;
use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::agents::Agent;
use crate::agents::past_sessions::Session;

/// How much of a session's prompts is kept to search, as for Claude Code's.
const KEPT: usize = 16_000;

/// What you asked in a step of yours: Antigravity wraps it in `<USER_REQUEST>`, with notes of its
/// own after it.
#[must_use]
pub fn asked(content: &str) -> &str {
    content
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
        .map_or(content, |(asked, _)| asked)
        .trim()
}

/// Where a conversation's transcript is.
#[must_use]
pub fn transcript(home: &Path, id: &str) -> PathBuf {
    home.join("brain").join(id).join(".system_generated/logs/transcript.jsonl")
}

/// The title Antigravity gave a conversation: `title:"…"` in its annotations.
#[must_use]
pub fn title(home: &Path, id: &str) -> Option<String> {
    let text = std::fs::read_to_string(home.join("annotations").join(format!("{id}.pbtxt"))).ok()?;
    let rest = text.split_once("title:\"")?.1;
    let title = rest.split_once('"')?.0.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// A transcript summed up as a session: `id`, its prompts, when it last did something; `title` and
/// `cwd` when known.
#[profiling::function]
pub fn summarize(
    id: &str,
    lines: impl Iterator<Item = String>,
    title: Option<String>,
    cwd: Option<PathBuf>,
) -> Option<Session> {
    let mut session = Session { agent: Agent::Antigravity, id: id.to_owned(), cwd, ..Session::default() };
    let mut kept = 0;
    for line in lines {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(at) = entry.get("created_at").and_then(Value::as_str) {
            at.clone_into(&mut session.at);
        }
        if entry.get("type").and_then(Value::as_str) != Some("USER_INPUT") || kept >= KEPT {
            continue;
        }
        let prompt = asked(entry.get("content").and_then(Value::as_str).unwrap_or_default());
        if !prompt.is_empty() {
            kept += prompt.len();
            session.prompts.push(prompt.to_owned());
        }
    }
    if session.prompts.is_empty() {
        return None;
    }
    let first = session.prompts.first().map(|prompt| prompt.lines().next().unwrap_or_default().to_owned());
    session.title = title.or(first).unwrap_or_else(|| id.to_owned());
    Some(session)
}

/// The sessions read so far, kept between searches so only changed transcripts are read again.
#[derive(Default)]
pub struct Index {
    read: HashMap<PathBuf, (SystemTime, Option<Session>)>,
}

impl Index {
    /// Reads what changed under `home`, then gives every session, newest first, each in the folder
    /// `folders` knows it by. Slow the first time: off the main thread.
    #[profiling::function]
    pub fn refresh(&mut self, home: &Path, folders: &HashMap<String, PathBuf>) -> Vec<Session> {
        let ids: Vec<String> = std::fs::read_dir(home.join("brain"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .collect();
        let mut seen = Vec::new();
        for id in ids {
            let path = transcript(home, &id);
            let Some(modified) = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok() else { continue };
            seen.push(path.clone());
            if self.read.get(&path).is_some_and(|(when, _)| *when == modified) {
                continue;
            }
            let session = std::fs::File::open(&path).ok().and_then(|file| {
                let lines = std::io::BufReader::new(file).lines().map_while(Result::ok);
                summarize(&id, lines, title(home, &id), None)
                    .map(|session| Session { modified: Some(modified), ..session })
            });
            self.read.insert(path, (modified, session));
        }
        self.read.retain(|path, _| seen.contains(path));
        let mut sessions: Vec<Session> = self
            .read
            .values()
            .filter_map(|(_, session)| session.clone())
            .map(|session| Session { cwd: folders.get(&session.id).cloned(), ..session })
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.modified));
        sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_up_a_conversation_by_its_title_and_what_you_asked() {
        let transcript = r#"{"type":"USER_INPUT","created_at":"2026-12-13T10:47:32Z","content":"<USER_REQUEST>\nFix the badge colour\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nnow\n</ADDITIONAL_METADATA>"}
{"type":"PLANNER_RESPONSE","created_at":"2026-12-13T10:47:40Z","content":"Done."}"#;
        let session = summarize(
            "c1",
            transcript.lines().map(str::to_owned),
            Some("Badge Colour Fix".to_owned()),
            Some(PathBuf::from("/code/acme-web")),
        )
        .expect("a session");
        assert_eq!(session.agent, Agent::Antigravity);
        assert_eq!(session.title, "Badge Colour Fix");
        assert_eq!(session.prompts, ["Fix the badge colour"]);
        assert_eq!(session.at, "2026-12-13T10:47:40Z");
        assert!(session.matches("badge"));
        let untitled = summarize("c2", transcript.lines().map(str::to_owned), None, None).expect("a session");
        assert_eq!(untitled.title, "Fix the badge colour");
    }

    #[test]
    fn reads_the_title_from_its_annotations() {
        let home = std::env::temp_dir().join(format!("akyba-agy-title-{}", std::process::id()));
        std::fs::create_dir_all(home.join("annotations")).expect("folder");
        std::fs::write(home.join("annotations/c1.pbtxt"), "title:\"Badge Colour Fix\"").expect("file");
        assert_eq!(title(&home, "c1").as_deref(), Some("Badge Colour Fix"));
        assert_eq!(title(&home, "c2"), None);
        let _ = std::fs::remove_dir_all(home);
    }
}
