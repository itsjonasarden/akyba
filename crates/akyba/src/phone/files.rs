//! Another Mac's Akyba using this Mac's repos (Machines): their trees, a file's text, saving it
//! with the repo's formatter, making, renaming and trashing entries, hearing of changes, and
//! staging or reverting what changed (`akyba_core::phone::repo_files`). A root is one of the repos
//! open here or the folder of one of their panes; nothing outside them is served.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use akyba_core::phone::protocol::ToPhone;
use akyba_core::phone::repo_files::{self, Op, Refused};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _, Task};

use crate::workspace;

/// A root watched for a client: the watcher and the task telling it.
pub type Watching = (notify::RecommendedWatcher, Task<()>);

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

fn failed(server: &Server, client: ClientId, refused: &Refused) {
    send(server, client, &ToPhone::Failed { message: refused.words() });
}

/// The folder `root` names, when it's a repo open here or the folder of one of their panes.
pub fn root_of(root: &str, cx: &App) -> Option<PathBuf> {
    let asked = Path::new(root);
    workspace::all().into_iter().find_map(|(_, workspace)| {
        let workspace = workspace.read(cx);
        if workspace.repos().iter().any(|repo| repo == asked) {
            return Some(asked.to_owned());
        }
        workspace
            .phone_panes(cx)
            .into_iter()
            .flat_map(|pane| [Some(pane.view.read(cx).cwd.clone()), workspace.phone_reading(pane.tab, cx).0])
            .flatten()
            .find(|folder| folder == asked)
    })
}

/// A folder's entries, with git's word on each.
pub fn list(server: Rc<Server>, client: ClientId, root: String, dir: String, cx: &mut App) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let listed = cx.background_spawn(async move {
        let states = akyba_core::git::toplevel(&folder).map(|top| akyba_core::git::status(&top)).unwrap_or_default();
        repo_files::list(&folder, &dir, &states).map(|(entries, truncated)| (dir, entries, truncated))
    });
    cx.spawn(async move |_| match listed.await {
        Ok((dir, entries, truncated)) => send(&server, client, &ToPhone::Files { root, dir, entries, truncated }),
        Err(refused) => failed(&server, client, &refused),
    })
    .detach();
}

/// A file's text, to edit.
pub fn read(server: Rc<Server>, client: ClientId, root: String, path: String, cx: &mut App) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let reading = cx.background_spawn(async move { repo_files::read(&folder, &path).map(|read| (path, read)) });
    cx.spawn(async move |_| match reading.await {
        Ok((path, (text, version))) => send(&server, client, &ToPhone::FileText { root, path, text, version }),
        Err(refused) => failed(&server, client, &refused),
    })
    .detach();
}

/// Saves a file unless it moved on since it was read; formats it after when asked, as
/// format-on-save does here, and sends the formatted text back when the formatter changed it.
#[expect(clippy::too_many_arguments, reason = "one save, as the message carries it")]
pub fn write(
    server: Rc<Server>,
    client: ClientId,
    root: String,
    path: String,
    text: String,
    version: Option<String>,
    format: bool,
    cx: &mut App,
) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let saving = cx.background_spawn(async move {
        let mut saved = repo_files::write(&folder, &path, &text, version.as_deref())?;
        let mut formatted = None;
        if format
            && let Ok(real) = repo_files::resolve(&folder, &path, true)
            && let Some(formatter) = akyba_core::format::formatter_for(&real, &folder)
        {
            let mut command = std::process::Command::new(&formatter.program);
            command.args(&formatter.args).current_dir(&formatter.dir);
            if let Some(login) = crate::known_login_path() {
                command.env("PATH", login);
            }
            if command.output().is_ok_and(|output| output.status.success())
                && let Ok((after, version)) = repo_files::read(&folder, &path)
                && after != text
            {
                saved = version;
                formatted = Some(after);
            }
        }
        Ok::<_, Refused>((path, saved, formatted))
    });
    cx.spawn(async move |_| match saving.await {
        Ok((path, version, text)) => send(&server, client, &ToPhone::FileWritten { root, path, version, text }),
        Err(refused) => failed(&server, client, &refused),
    })
    .detach();
}

/// Makes, renames or trashes an entry; whoever watches the root hears of it.
pub fn apply(server: Rc<Server>, client: ClientId, root: &str, op: Op, path: String, to: Option<String>, cx: &mut App) {
    let Some(folder) = root_of(root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let done = cx.background_spawn(async move {
        let target = repo_files::apply(&folder, op, &path, to.as_deref())?;
        if op == Op::Delete {
            let _ = crate::editor::files_view::trash(&target);
        }
        Ok::<_, Refused>(())
    });
    cx.spawn(async move |_| {
        if let Err(refused) = done.await {
            failed(&server, client, &refused);
        }
    })
    .detach();
}

/// Tells a client of changes under a root, a moment after they settle, as paths relative to it.
/// Runs until dropped.
pub fn watch(server: Rc<Server>, client: ClientId, root: String, cx: &mut App) -> Option<Watching> {
    use notify::Watcher as _;
    let folder = root_of(&root, cx)?.canonicalize().ok()?;
    let (tell, heard) = async_channel::unbounded::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        for path in event.map(|event| event.paths).unwrap_or_default() {
            let _ = tell.try_send(path);
        }
    })
    .ok()?;
    watcher.watch(&folder, notify::RecursiveMode::Recursive).ok()?;
    let task = cx.spawn(async move |cx| {
        while let Ok(first) = heard.recv().await {
            // What changes together goes together: an agent's edit touches several files.
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let mut changed = vec![first];
            while let Ok(more) = heard.try_recv() {
                changed.push(more);
            }
            let mut paths: Vec<String> = changed
                .iter()
                .filter_map(|path| path.strip_prefix(&folder).ok())
                .filter(|path| !path.starts_with(".git"))
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            paths.sort();
            paths.dedup();
            if !paths.is_empty() {
                send(&server, client, &ToPhone::FilesChanged { root: root.clone(), paths });
                // What changed may change what git says: the Changes list gets it without asking.
                let reading = folder.clone();
                let state = cx.background_spawn(async move { repo_files::git_state(&reading, false) }).await;
                send(&server, client, &ToPhone::GitState { root: root.clone(), state });
            }
        }
    });
    Some((watcher, task))
}

/// Stages (`on`) or unstages files, or reverts them, under a root; then its git state again.
pub fn stage_or_revert(
    server: Rc<Server>,
    client: ClientId,
    root: String,
    paths: Vec<String>,
    stage: Option<bool>,
    cx: &mut App,
) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let done = cx.background_spawn({
        let folder = folder.clone();
        async move {
            match stage {
                Some(true) => akyba_core::git::stage(&folder, &paths),
                Some(false) => akyba_core::git::unstage(&folder, &paths),
                // As this Mac's Changes reverts: new files to the Trash, tracked ones to the last commit.
                None => {
                    let untracked: Vec<String> = akyba_core::git::changes(&folder)
                        .into_iter()
                        .filter(|change| change.untracked && paths.contains(&change.path))
                        .map(|change| change.path)
                        .collect();
                    for path in &untracked {
                        if let Ok(real) = repo_files::resolve(&folder, path, true) {
                            let _ = crate::editor::files_view::trash(&real);
                        }
                    }
                    let tracked: Vec<String> = paths.iter().filter(|path| !untracked.contains(path)).cloned().collect();
                    akyba_core::git::discard(&folder, &tracked)
                }
            }
        }
    });
    cx.spawn(async move |cx| {
        if let Err(why) = done.await {
            failed(&server, client, &Refused::Failed(why));
        }
        cx.update(|cx| git_state(server, client, root, false, cx));
    })
    .detach();
}

/// Stages, reverts or puts back one change of a review; then the root's git state, which shows
/// the change as it is now when git refused it.
pub fn hunk(server: Rc<Server>, client: ClientId, root: String, op: repo_files::HunkOp, patch: String, cx: &mut App) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let done = cx.background_spawn(async move { repo_files::apply_hunk(&folder, op, &patch) });
    cx.spawn(async move |cx| {
        if let Err(refused) = done.await {
            failed(&server, client, &refused);
        }
        cx.update(|cx| git_state(server, client, root, false, cx));
    })
    .detach();
}

/// A root's git state, as a Changes list reads it.
pub fn git_state(server: Rc<Server>, client: ClientId, root: String, branch: bool, cx: &mut App) {
    let Some(folder) = root_of(&root, cx) else { return failed(&server, client, &Refused::NotAllowed) };
    let reading = cx.background_spawn(async move { repo_files::git_state(&folder, branch) });
    cx.spawn(async move |_| {
        let state = reading.await;
        send(&server, client, &ToPhone::GitState { root, state });
    })
    .detach();
}
