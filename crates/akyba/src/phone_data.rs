//! What a phone reads about a pane besides its terminal: its changes and a file's diff, and its
//! conversation. Each is read off the main thread from what the Mac already
//! reads (the Changes tab's git calls, the transcripts it reads tokens from) and sent as one
//! message. Kept apart from `phone.rs`, which runs the connection.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_core::phone::protocol::{self, DiffScope, ToPhone};
use akyba_core::phone::status::Status;
use akyba_core::phone::subagents::Subagent;
use akyba_core::phone::{changes, conversation};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _};

use crate::workspace::SessionFile;

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

fn failed(server: &Server, client: ClientId, message: &str) {
    send(server, client, &ToPhone::Failed { message: message.to_owned() });
}

/// The git scope a phone's scope reads.
fn git_scope(scope: DiffScope) -> git::Scope {
    match scope {
        DiffScope::Uncommitted => git::Scope::Uncommitted,
        DiffScope::Branch => git::Scope::Branch,
    }
}

/// Sends the changed files in `folder` (a pane's), read off the main thread.
pub fn changes(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    folder: Option<PathBuf>,
    scope: DiffScope,
    cx: &mut App,
) {
    let Some(folder) = folder else { return failed(&server, client, "That pane has closed.") };
    let read = cx.background_spawn(async move {
        let top = git::toplevel(&folder)?;
        let patch = git::patch(&top, git_scope(scope));
        let untracked: HashSet<String> =
            git::changes(&top).into_iter().filter(|change| change.untracked).map(|change| change.path).collect();
        let conflicts = akyba_core::conflicts::read(&top).as_ref().map(protocol::ConflictsRow::from);
        Some((changes::files(&patch, &untracked), git::branch(&top), conflicts))
    });
    cx.spawn(async move |_| match read.await {
        Some(((files, truncated), branch, conflicts)) => {
            send(&server, client, &ToPhone::Changes { pane, scope, branch, files, truncated, conflicts });
        }
        None => failed(&server, client, "That pane isn't in a git repository."),
    })
    .detach();
}

/// Sends one file's diff in `folder` (a pane's), read off the main thread.
pub fn diff(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    folder: Option<PathBuf>,
    path: String,
    scope: DiffScope,
    cx: &mut App,
) {
    let Some(folder) = folder else { return failed(&server, client, "That pane has closed.") };
    let wanted = path.clone();
    let read = cx.background_spawn(async move {
        let top = git::toplevel(&folder)?;
        changes::diff(&git::patch(&top, git_scope(scope)), &wanted)
    });
    cx.spawn(async move |_| match read.await {
        Some((hunks, binary, truncated)) => {
            send(&server, client, &ToPhone::Diff { pane, path, scope, hunks, binary, truncated });
        }
        None => failed(&server, client, "That file has no changes any more."),
    })
    .detach();
}

/// Where a session's conversation is: Claude Code's transcript, or the Codex rollout with that id.
/// Finding a rollout looks through Codex's folders: off the main thread.
pub(crate) fn conversation_file(session: &SessionFile) -> Option<(PathBuf, Agent)> {
    match session {
        SessionFile::Claude(path) => Some((path.clone(), Agent::Claude)),
        SessionFile::Antigravity(path) => Some((path.clone(), Agent::Antigravity)),
        SessionFile::Codex(id) => Agent::Codex
            .home()
            .and_then(|home| akyba_core::codex_sessions::rollout(&home, id))
            .map(|path| (path, Agent::Codex)),
    }
}

/// How many Claude sessions keep their turns read, for the phone to open again quickly: enough
/// for every pane a phone follows without having it open (`chats`), which would otherwise read a
/// long transcript whole again each time it grows.
const KEPT_SESSIONS: usize = 32;

/// Claude sessions as last read, by file, with when each was last asked for: a long session is read
/// whole once, then only what's appended to it. Each has a lock of its own, so reading one doesn't
/// hold up another.
type Kept = std::sync::Arc<std::sync::Mutex<conversation::ClaudeFile>>;
static CLAUDE_READ: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, (Kept, std::time::Instant)>>,
> = std::sync::LazyLock::new(std::sync::Mutex::default);

/// A Claude session's turns and its last model, reading only what was appended since it was last
/// read. Blocks.
fn claude_turns(path: &std::path::Path) -> (Vec<conversation::Turn>, Option<String>) {
    let session = {
        let mut kept = CLAUDE_READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !kept.contains_key(path) && kept.len() >= KEPT_SESSIONS {
            let oldest = kept.iter().min_by_key(|(_, (_, asked))| *asked).map(|(oldest, _)| oldest.clone());
            if let Some(oldest) = oldest {
                kept.remove(&oldest);
            }
        }
        let (session, asked) =
            kept.entry(path.to_owned()).or_insert_with(|| (Kept::default(), std::time::Instant::now()));
        *asked = std::time::Instant::now();
        session.clone()
    };
    let mut session = session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if session.read(path).is_err() {
        *session = conversation::ClaudeFile::default();
        return (Vec::new(), None);
    }
    (session.turns().to_vec(), session.model().map(str::to_owned))
}

/// Reads Claude sessions' transcripts into what's kept, off the main thread, one after another, so a
/// phone that opens one finds it read.
pub fn read_ahead(sessions: &[SessionFile], cx: &App) {
    let paths: Vec<PathBuf> = sessions
        .iter()
        .filter_map(conversation_file)
        .filter(|(_, agent)| *agent == Agent::Claude)
        .map(|(path, _)| path)
        .take(KEPT_SESSIONS)
        .collect();
    if paths.is_empty() {
        return;
    }
    cx.background_spawn(async move {
        for path in paths {
            claude_turns(&path);
        }
    })
    .detach();
}

/// A conversation's turns, read from its file, and the model that answered last.
/// Blocks.
pub(crate) fn read_turns(path: &std::path::Path, agent: Agent) -> (Vec<conversation::Turn>, Option<String>) {
    if agent == Agent::Claude {
        return claude_turns(path);
    }
    let lines: Vec<String> = std::fs::File::open(path)
        .map(|file| std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok).collect())
        .unwrap_or_default();
    match agent {
        Agent::Claude => conversation::claude_with_model(lines.into_iter()),
        Agent::Codex => conversation::codex_with_model(lines.into_iter()),
        Agent::Antigravity => conversation::antigravity(lines.into_iter()),
    }
}

/// Which page of a conversation a phone asks for: before a turn, and a subagent's instead of the
/// pane's own.
pub struct PageAsked {
    pub before: Option<String>,
    pub agent: Option<String>,
}

fn agent_name(agent: Option<Agent>) -> Option<&'static str> {
    agent.map(akyba_core::phone::protocol::agent_name)
}

/// Sends a page of a pane's conversation from its agent's session, read off the main thread. A
/// pane with no session yet gets no turns.
pub fn conversation(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    agent: Option<Agent>,
    session: Option<SessionFile>,
    asked: PageAsked,
    cx: &mut App,
) {
    let PageAsked { before, agent: subagent } = asked;
    let agent_id = subagent.clone();
    let read = cx.background_spawn(async move {
        let file = session.as_ref().and_then(conversation_file);
        let turns = match (file, subagent) {
            (Some((path, Agent::Claude)), Some(id)) => {
                crate::phone_agents::conversation_of(&path, &id).unwrap_or_default()
            }
            (Some((path, agent)), None) => {
                let (mut turns, _) = read_turns(&path, agent);
                if agent == Agent::Claude {
                    conversation::link_agents(&mut turns, &crate::phone_agents::links(&path));
                }
                turns
            }
            _ => Vec::new(),
        };
        conversation::page(turns, before.as_deref())
    });
    cx.spawn(async move |_| {
        let found = read.await;
        send(
            &server,
            client,
            &ToPhone::Conversation {
                pane,
                agent: agent_name(agent),
                turns: found.turns,
                earlier: found.earlier,
                truncated_turns: found.truncated_turns,
                agent_id,
            },
        );
    })
    .detach();
}

/// Sends a file the phone opened from the conversation, read off the main thread: inside the
/// pane's worktree, or a path its conversation names (see [`akyba_core::phone::file`]).
pub fn file(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    folder: Option<PathBuf>,
    session: Option<SessionFile>,
    asked: Asked,
    cx: &mut App,
) {
    use akyba_core::phone::file;
    let Asked { path, range } = asked;
    let asked = path.clone();
    let read = cx.background_spawn(async move {
        let worktree =
            folder.and_then(|folder| git::toplevel(&folder).or(Some(folder))).ok_or(file::Refused::NotFound)?;
        // Named in the conversation: the path, as written, in the session's file.
        let conversation = session
            .as_ref()
            .and_then(conversation_file)
            .and_then(|(file, _)| std::fs::read_to_string(file).ok())
            .unwrap_or_default();
        let mentioned = |path: &str| conversation.contains(path);
        let Some((offset, length)) = range else {
            let (real, size) = file::resolve(&worktree, &asked, mentioned)?;
            let bytes = std::fs::read(&real).map_err(|_| file::Refused::NotFound)?;
            let mime = file::mime(&real, &bytes);
            return Ok::<_, file::Refused>((mime, size, None, file::encoded(&bytes)));
        };
        let (real, size) = file::resolve_ranged(&worktree, &asked, mentioned)?;
        let (offset, length) = file::range(size, offset, length)?;
        let (head, bytes) = read_range(&real, offset, length).map_err(|_| file::Refused::NotFound)?;
        Ok((file::mime(&real, &head), size, Some(offset), file::encoded(&bytes)))
    });
    cx.spawn(async move |_| {
        let message = match read.await {
            Ok((mime, size, offset, data)) => {
                ToPhone::File { pane, path, offset, mime: Some(mime), size: Some(size), data: Some(data), error: None }
            }
            Err(refused) => ToPhone::File {
                pane,
                path,
                offset: None,
                mime: None,
                size: None,
                data: None,
                error: Some(refused.code()),
            },
        };
        send(&server, client, &message);
    })
    .detach();
}

/// The file a phone asks for, whole or a range of it: from an offset, at most a length.
pub struct Asked {
    pub path: String,
    pub range: Option<(u64, Option<u64>)>,
}

/// A file's first bytes (to tell its kind by) and `length` bytes from `offset`. Blocks.
fn read_range(path: &std::path::Path, offset: u64, length: u64) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
    use std::io::{Read as _, Seek as _};
    let mut file = std::fs::File::open(path)?;
    let mut head = Vec::new();
    (&mut file).take(4096).read_to_end(&mut head)?;
    file.seek(std::io::SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    Ok((head, bytes))
}

/// Sends the slash commands the pane's agent takes, read off the main thread: Claude Code's from
/// Claude Code itself, in the pane's folder (so the project's own are there too), Codex's built-ins.
pub fn commands(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    agent: Option<Agent>,
    folder: Option<PathBuf>,
    cx: &mut App,
) {
    use akyba_core::phone::commands;
    let read = cx.background_spawn(async move {
        match agent {
            Some(Agent::Codex) => commands::codex(),
            Some(Agent::Claude) => claude_commands(folder.as_deref()).unwrap_or_default(),
            Some(Agent::Antigravity) | None => Vec::new(),
        }
    });
    cx.spawn(async move |_| {
        let found = read.await;
        send(&server, client, &ToPhone::Commands { pane, agent: agent_name(agent), commands: found });
    })
    .detach();
}

/// Asks Claude Code in `folder` for its commands: its SDK's `initialize`, answered at once without
/// a model call, with MCP servers and hooks off so asking starts nothing. Blocks, ten seconds at
/// most.
fn claude_commands(folder: Option<&std::path::Path>) -> Option<Vec<akyba_core::phone::commands::Command>> {
    use std::io::{BufRead as _, Write as _};
    let mut child = std::process::Command::new(Agent::Claude.program())
        .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
        .args(["--strict-mcp-config", "--settings", r#"{"disableAllHooks":true}"#])
        .current_dir(folder.unwrap_or_else(|| std::path::Path::new("/")))
        // The login shell's: Akyba opened from Finder has a short PATH without the agents.
        .env("PATH", crate::lsp::login_path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let _ = writeln!(stdin, "{}", akyba_core::phone::commands::CLAUDE_ASK);
    let stdout = child.stdout.take()?;
    let (answer, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let found = std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
            .find_map(|line| akyba_core::phone::commands::claude(&line));
        let _ = answer.send(found);
    });
    let found = answered.recv_timeout(std::time::Duration::from_secs(10)).ok().flatten();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    found
}

/// Sends a picture from a pane's conversation, read off the main thread: the transcript's own
/// base64, or the file a Codex `local_image` names, at most 20 MB.
pub fn image(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    session: Option<SessionFile>,
    id: String,
    cx: &mut App,
) {
    use akyba_core::phone::{conversation::Picture, file};
    let wanted = id.clone();
    let read = cx.background_spawn(async move {
        let (path, agent) = session.as_ref().and_then(conversation_file).ok_or(file::Refused::NotFound)?;
        let codex = agent == Agent::Codex;
        let lines: Vec<String> = std::fs::File::open(path)
            .map(|file| std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok).collect())
            .map_err(|_| file::Refused::NotFound)?;
        match conversation::picture(lines.into_iter(), codex, &wanted).ok_or(file::Refused::NotFound)? {
            Picture::Inline { mime, data } if data.len() as u64 <= file::MOST_BYTES * 4 / 3 => Ok((mime, data)),
            Picture::Inline { .. } => Err(file::Refused::TooBig),
            Picture::File(path) => {
                let size = std::fs::metadata(&path).map_err(|_| file::Refused::NotFound)?.len();
                if size > file::MOST_BYTES {
                    return Err(file::Refused::TooBig);
                }
                let bytes = std::fs::read(&path).map_err(|_| file::Refused::NotFound)?;
                Ok((file::mime(&path, &bytes).to_owned(), file::encoded(&bytes)))
            }
        }
    });
    cx.spawn(async move |_| {
        let message = match read.await {
            Ok((mime, data)) => ToPhone::Image { pane, id, mime: Some(mime), data: Some(data), error: None },
            Err(refused) => ToPhone::Image { pane, id, mime: None, data: None, error: Some(refused.code()) },
        };
        send(&server, client, &message);
    })
    .detach();
}

/// How often a followed conversation's file is looked at.
const FOLLOW_EVERY: std::time::Duration = std::time::Duration::from_millis(500);
/// How often the conversation of a pane that isn't open on the phone is looked at: a new turn
/// there can wait a moment more, and a phone may follow every pane on the Mac this way.
const QUIET_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// How a pane is followed for a phone that doesn't have it open (`chats`).
pub struct Quiet {
    /// The turn the phone has the conversation up to: only those after it are sent at first.
    pub since: Option<String>,
    /// How long to wait before the first look, so a phone's many panes are read a few at a time.
    pub after: std::time::Duration,
    /// Whether the phone has the pane open meanwhile, and follows it in full: then that sends the
    /// turns, and this only keeps up with what was sent.
    pub muted: Box<dyn Fn(&App) -> bool>,
}

/// The turns after `since`, when the conversation has that turn and no more than a page after it:
/// what a phone that has the conversation up to `since` lacks.
fn after(turns: &[conversation::Turn], since: &str) -> Option<Vec<conversation::Turn>> {
    let at = turns.iter().position(|turn| turn.id == since)?;
    let newer = &turns[at + 1..];
    (newer.len() <= conversation::PAGE).then(|| newer.to_vec())
}

/// Follows a pane's conversation for a phone: the newest page now (as `chat`), then, whenever its
/// file changes, the turns that are new or changed (`chat_update`). `session` says where the
/// pane's conversation is now: asked again until it has one, so following a pane before its agent
/// starts works. `quiet`, for a pane that isn't open on the phone, sends only what comes after the
/// turn the phone has, and nothing while the phone follows the pane in full. Dropping the task
/// stops it.
pub fn follow(
    server: Rc<Server>,
    client: ClientId,
    pane: String,
    agent: Option<Agent>,
    session: impl Fn(&App) -> Option<SessionFile> + 'static,
    quiet: Option<Quiet>,
    cx: &mut App,
) -> gpui_kit::Task<()> {
    cx.spawn(async move |cx| {
        let mut file: Option<(PathBuf, Agent)> = None;
        let mut watch = Watch::default();
        let mut sent: Option<std::collections::HashMap<String, conversation::Turn>> = None;
        let mut shown: (Status, Vec<Subagent>) = (Status::default(), Vec::new());
        let every = if quiet.is_some() { QUIET_EVERY } else { FOLLOW_EVERY };
        if let Some(quiet) = &quiet {
            cx.background_executor().timer(quiet.after).await;
        }
        loop {
            let muted = quiet.as_ref().is_some_and(|quiet| cx.update(|cx| (quiet.muted)(cx)));
            if file.is_none()
                && let Some(found) = cx.update(|cx| session(cx))
            {
                file = cx.background_spawn(async move { conversation_file(&found) }).await;
            }
            let path = file.clone();
            let (looked, back) = cx
                .background_spawn(async move {
                    let looked = watch.look(path.as_ref());
                    (looked, watch)
                })
                .await;
            watch = back;
            match (&mut sent, looked) {
                // A pane the phone hasn't open waits for its session: an empty page would take the
                // place of what the phone has.
                (None, None) if quiet.is_some() => {}
                (sent @ None, looked) => {
                    // The first look: the newest page, whatever there is yet, or only what the
                    // phone lacks.
                    let looked = looked.unwrap_or_default();
                    let turns = looked.turns.unwrap_or_default();
                    let trimmed: Vec<conversation::Turn> =
                        turns.iter().cloned().map(|turn| conversation::trimmed(turn).0).collect();
                    let newer = quiet
                        .as_ref()
                        .and_then(|quiet| quiet.since.as_deref())
                        .and_then(|since| after(&trimmed, since));
                    *sent = Some(trimmed.into_iter().map(|turn| (turn.id.clone(), turn)).collect());
                    let message = if let Some(newer) = newer {
                        ToPhone::ChatUpdate {
                            pane: pane.clone(),
                            turns: newer,
                            model: looked.status.model.clone(),
                            context: looked.status.context,
                            agents: Some(looked.agents.clone()),
                        }
                    } else {
                        let newest = conversation::page(turns, None);
                        ToPhone::Chat {
                            pane: pane.clone(),
                            agent: agent_name(agent),
                            turns: newest.turns,
                            earlier: newest.earlier,
                            truncated_turns: newest.truncated_turns,
                            model: looked.status.model.clone(),
                            context: looked.status.context,
                            agents: looked.agents.clone(),
                        }
                    };
                    if !muted {
                        send(&server, client, &message);
                    }
                    shown = (looked.status, looked.agents);
                }
                (Some(sent), Some(looked)) => {
                    let turns: Vec<conversation::Turn> = looked
                        .turns
                        .unwrap_or_default()
                        .into_iter()
                        .map(|turn| conversation::trimmed(turn).0)
                        .collect();
                    let updates = conversation::upserts(sent, &turns);
                    for turn in &updates {
                        sent.insert(turn.id.clone(), turn.clone());
                    }
                    let status = (looked.status != shown.0).then(|| looked.status.clone());
                    let agents = (looked.agents != shown.1).then(|| looked.agents.clone());
                    if !muted && (!updates.is_empty() || status.is_some() || agents.is_some()) {
                        send(
                            &server,
                            client,
                            &ToPhone::ChatUpdate {
                                pane: pane.clone(),
                                turns: updates,
                                model: status.as_ref().and_then(|status| status.model.clone()),
                                context: status.as_ref().and_then(|status| status.context),
                                agents,
                            },
                        );
                    }
                    shown = (looked.status, looked.agents);
                }
                (Some(_), None) => {}
            }
            cx.background_executor().timer(every).await;
        }
    })
}

/// What a followed conversation was when last looked at, to tell what changed.
#[derive(Default)]
struct Watch {
    seen: Option<std::time::SystemTime>,
    turns: Vec<conversation::Turn>,
    model: Option<String>,
    agents: crate::phone_agents::Agents,
    links: std::collections::HashMap<String, String>,
}

/// One look at a followed conversation: its turns when they (or which call started which subagent)
/// changed, its status and its subagents.
#[derive(Default)]
struct Looked {
    turns: Option<Vec<conversation::Turn>>,
    status: Status,
    agents: Vec<Subagent>,
}

impl Watch {
    /// Looks at the conversation's file, its subagents and its status. Blocks.
    fn look(&mut self, file: Option<&(PathBuf, Agent)>) -> Option<Looked> {
        let (path, agent) = file?;
        let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
        let changed = modified != self.seen || self.seen.is_none();
        if changed {
            self.seen = modified;
            (self.turns, self.model) = read_turns(path, *agent);
        }
        if *agent != Agent::Claude {
            // Codex and Antigravity have no subagents or status line here; the model is the one the
            // last turn ran on.
            let status =
                Status { model: self.model.as_deref().map(akyba_core::phone::status::display_name), context: None };
            return Some(Looked { turns: changed.then(|| self.turns.clone()), status, ..Looked::default() });
        }
        let (agents, links) = self.agents.read(path, &self.turns);
        let relinked = links != self.links;
        self.links = links;
        let turns = (changed || relinked).then(|| {
            let mut turns = self.turns.clone();
            conversation::link_agents(&mut turns, &self.links);
            turns
        });
        Some(Looked { turns, status: crate::phone_agents::status_with(path, self.model.as_deref()), agents })
    }
}

#[cfg(test)]
mod tests {
    use akyba_core::phone::conversation::{self, Turn};

    fn turns(count: usize) -> Vec<Turn> {
        (0..count)
            .map(|index| Turn {
                id: format!("u{index}"),
                who: "you",
                text: format!("Turn {index}"),
                at: None,
                images: Vec::new(),
                call: None,
                agent: None,
            })
            .collect()
    }

    #[test]
    fn sends_only_the_turns_after_the_one_the_phone_has() {
        let all = turns(5);
        let since = all[2].id.clone();
        let newer = super::after(&all, &since).expect("it has that turn");
        assert_eq!(
            newer.iter().map(|turn| turn.id.clone()).collect::<Vec<_>>(),
            vec![all[3].id.clone(), all[4].id.clone()]
        );
        assert_eq!(super::after(&all, &all[4].id), Some(Vec::new()), "nothing new");
    }

    #[test]
    fn sends_the_newest_page_instead_when_the_phone_is_far_behind_or_lost() {
        let all = turns(conversation::PAGE + 5);
        assert_eq!(super::after(&all, &all[0].id), None, "more than a page after it");
        assert_eq!(super::after(&all, "a-turn-from-another-session"), None);
    }
}
