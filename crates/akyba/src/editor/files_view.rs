//! The file tree in the sidebar's well: a virtualized list of the open folders' entries, with git
//! badges, kept current by a file watcher. A right click on an entry makes a file or folder beside
//! it, renames it or moves it to the Trash; dragging one onto a folder moves it there.
//!
//! ⌘-click and ⇧-click pick several, as in Finder (`akyba_core::grid::selection`); a right click and a drag
//! then act on all of them. Esc picks none.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use akyba_core::files::icon::{FileIcon, file_icon};
use akyba_core::files::undo::{self, Change, History, Step};
use akyba_core::files::{self, FileTree, Ignored, Row};
use akyba_core::git::{self, FileState};
use akyba_core::grid::selection::Selection;
use akyba_core::phone::protocol::FromPhone;
use akyba_core::phone::repo_files::Op;
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, Modifiers, MouseButton, MouseDownEvent, ParentElement as _,
    Pixels, Point, Render, StatefulInteractiveElement as _, Styled as _, Window, actions, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use notify::Watcher as _;

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

const ROW_HEIGHT: f32 = akyba_design::size::ROW;
/// How far each level is indented.
const INDENT: f32 = 14.0;
/// File changes are gathered this long before the tree reads them, so a `git checkout` touching a
/// thousand files refreshes once.
const SETTLE: Duration = Duration::from_millis(150);

actions!(
    files,
    [
        NewFile,
        NewFolder,
        ShowInFinder,
        RenameEntry,
        TrashEntry,
        CopyPaths,
        ClearSelection,
        UndoFileChange,
        RedoFileChange
    ]
);

/// "Show in Finder" on files and folders, as a menu's line: the repository's menu says the same.
pub fn show_in_finder_item() -> (&'static str, &'static str, Box<dyn Action>) {
    ("folder-open", "Show in Finder", Box::new(ShowInFinder))
}

/// Opens Finder with `paths` selected, all at once, off the main thread: it asks the disk and waits
/// for Finder.
pub fn show_in_finder(paths: Vec<PathBuf>, cx: &App) {
    use objc2_foundation::{NSArray, NSString, NSURL};
    cx.background_spawn(async move {
        let urls: Vec<_> = files::to_show(&paths)
            .iter()
            .map(|path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())))
            .collect();
        if !urls.is_empty() {
            let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
            workspace.activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
        }
    })
    .detach();
}

/// Git's word on a file of another Mac's, as this Mac's git status would say it.
fn linked_state(state: &str) -> FileState {
    match state {
        "added" => FileState::Added,
        "deleted" => FileState::Deleted,
        "untracked" => FileState::Untracked,
        "conflicted" => FileState::Conflicted,
        "renamed" => FileState::Renamed,
        _ => FileState::Modified,
    }
}

/// Esc picks no files, and ⌘Z and ⇧⌘Z undo and redo what was done to them, while the tree has the
/// keyboard: elsewhere those keys are the editor's and the terminal's.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", ClearSelection, Some("Files")),
        KeyBinding::new("cmd-z", UndoFileChange, Some("Files")),
        KeyBinding::new("cmd-shift-z", RedoFileChange, Some("Files")),
    ]);
}

pub enum FilesEvent {
    Open(PathBuf),
    /// Git reported a new state: the Changes list and any review should read it again.
    GitChanged,
    /// Files changed on disk (not ignored ones); an open copy may need reloading.
    Changed(Vec<PathBuf>),
}

pub struct FilesView {
    tree: FileTree,
    rows: Vec<Row>,
    changes: HashMap<PathBuf, FileState>,
    /// The entry last clicked: where something new goes.
    selected: Option<PathBuf>,
    /// The entries picked, one or several.
    picked: Selection<PathBuf>,
    /// The menu a right click opened: on which entry (`None`: the folder's empty space), what it
    /// acts on (the picked entries, when the click fell on one of them), and where.
    menu: Option<(Option<Row>, Vec<PathBuf>, Point<Pixels>)>,
    focus: FocusHandle,
    /// Kept alive for as long as the view watches its root.
    _watcher: Option<notify::RecommendedWatcher>,
    /// Another Mac's root this tree shows, by the machine's key and the root's path there
    /// (Machines): its listings come through the link, and what's done to it goes back there.
    linked: Option<(u64, String)>,
    /// What was done to this Mac's files from the tree, to undo and redo.
    history: History,
    /// Why the last undo or redo couldn't happen, under the tree until the next one.
    problem: Option<String>,
}

impl EventEmitter<FilesEvent> for FilesView {}

impl FilesView {
    pub fn new(root: &Path, cx: &mut Context<Self>) -> Self {
        let mut tree = FileTree::new(root.to_owned());
        let rows = tree.rows();
        let (sender, events) = async_channel::unbounded::<PathBuf>();
        // A build or an install writes tens of thousands of ignored files at once (`target/`,
        // `node_modules/`). They're dropped here, on the watcher's own thread, by their path
        // alone, so they never queue up or reach the window.
        let ignored = Ignored::new(root);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                for path in event.paths {
                    if !ignored.is_ignored(&path) {
                        let _ = sender.send_blocking(path);
                    }
                }
            }
        })
        .and_then(|mut watcher| {
            watcher.watch(root, notify::RecursiveMode::Recursive)?;
            // A worktree's index and HEAD are in the main checkout's `.git`: a commit there changes
            // nothing under its own folder.
            if let Some(own) = git::worktrees::record(root) {
                let _ = watcher.watch(&own, notify::RecursiveMode::NonRecursive);
            }
            Ok(watcher)
        })
        .ok();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                cx.background_executor().timer(SETTLE).await;
                let mut batch = vec![first];
                while let Ok(path) = events.try_recv() {
                    batch.push(path);
                }
                // A file saved many times in the batch counts once.
                let changed: Vec<PathBuf> = batch.into_iter().collect::<HashSet<_>>().into_iter().collect();
                if this.update(cx, |this, cx| this.files_changed(&changed, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut view = Self {
            tree,
            rows,
            changes: HashMap::new(),
            selected: None,
            picked: Selection::default(),
            menu: None,
            focus: cx.focus_handle(),
            _watcher: watcher,
            linked: None,
            history: History::default(),
            problem: None,
        };
        view.read_git(Vec::new(), false, cx);
        // A spike shows what an undo that can't happen says (`AKYBA_FILES_UNDO_GONE=1`): a rename whose
        // file has gone since.
        if std::env::var_os("AKYBA_FILES_UNDO_GONE").is_some() {
            view.history.record(vec![Change::Moved { from: root.join("notes-draft.md"), to: root.join("notes.md") }]);
            view.undo_or_redo(false, cx);
        }
        view
    }

    /// The tree of another Mac's root (Machines): the same view, its listings and git's word on
    /// each entry fed by the link (`heard`), never read from this disk.
    pub fn linked(machine: u64, root: &str, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            tree: FileTree::fed(PathBuf::from(root)),
            rows: Vec::new(),
            changes: HashMap::new(),
            selected: None,
            picked: Selection::default(),
            menu: None,
            focus: cx.focus_handle(),
            _watcher: None,
            linked: Some((machine, root.to_owned())),
            history: History::default(),
            problem: None,
        };
        view.reflow(cx);
        view
    }

    /// The rows again; a linked tree asks for the folders it shows without listings.
    #[profiling::function]
    fn reflow(&mut self, cx: &mut Context<Self>) {
        self.rows = self.tree.rows();
        let Some((machine, root)) = self.linked.clone() else { return };
        for dir in self.tree.take_wanted() {
            let dir = dir.strip_prefix(&root).map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default();
            crate::machines::tell(
                machine,
                &akyba_core::phone::protocol::FromPhone::ListFiles { root: root.clone(), dir },
                cx,
            );
        }
    }

    /// What the linked Mac said about this root: a folder listed, or files changed there.
    pub fn heard(&mut self, news: &crate::machines::RootNews, cx: &mut Context<Self>) {
        let Some((_, root)) = self.linked.clone() else { return };
        let root = PathBuf::from(root);
        match news {
            crate::machines::RootNews::Listed { dir, entries } => {
                let folder = if dir.is_empty() { root.clone() } else { root.join(dir) };
                for entry in entries {
                    let path = folder.join(&entry.name);
                    // A folder with changes inside is marked as this Mac's are, by a change under it.
                    let marked =
                        if entry.kind == akyba_core::phone::repo_files::Kind::Dir { path.join("…") } else { path };
                    match entry.state.as_deref() {
                        Some(state) => {
                            self.changes.insert(marked, linked_state(state));
                        }
                        None => {
                            self.changes.remove(&marked);
                        }
                    }
                }
                let listed = entries
                    .iter()
                    .map(|entry| {
                        (entry.name.clone(), entry.kind == akyba_core::phone::repo_files::Kind::Dir, entry.ignored)
                    })
                    .collect();
                self.tree.feed(&folder, listed);
                self.reflow(cx);
                cx.notify();
            }
            crate::machines::RootNews::Changed(paths) => {
                let changed: Vec<PathBuf> = paths.iter().map(|path| root.join(path)).collect();
                self.files_changed(&changed, cx);
            }
            _ => {}
        }
    }

    /// Re-reads the folders whose entries changed, and git's view of everything. `changed` holds
    /// only paths git doesn't ignore: the ignored ones builds write by the thousand (`target/`,
    /// `node_modules/`) change nothing the tree shows or git reports.
    #[profiling::function]
    fn files_changed(&mut self, changed: &[PathBuf], cx: &mut Context<Self>) {
        cx.emit(FilesEvent::Changed(changed.to_vec()));
        let folders: HashSet<PathBuf> = changed
            .iter()
            .filter(|path| !path.components().any(|part| part.as_os_str() == ".git"))
            .filter_map(|path| path.parent().map(Path::to_owned))
            .collect();
        if !folders.is_empty() {
            self.tree.invalidate(Some(&folders.into_iter().collect::<Vec<_>>()));
            self.reflow(cx);
            let order = self.order();
            self.picked.retain_in(&order);
        }
        self.refresh_git(changed.to_vec(), cx);
        cx.notify();
    }

    /// Reads which files are changed; `touched` are the ones just written, so an open review of one
    /// follows though it was changed already.
    fn refresh_git(&mut self, touched: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.read_git(touched, true, cx);
    }

    /// Reads which files are changed, and says so when they moved (`tell`). The first read, as the
    /// view opens, tells no one: the Changes list, the branch and the status bar beside it read git
    /// as they open too, and would only read it all again.
    #[profiling::function]
    fn read_git(&mut self, touched: Vec<PathBuf>, tell: bool, cx: &mut Context<Self>) {
        // A linked tree hears git's word with its listings.
        if self.linked.is_some() {
            return;
        }
        let root = self.tree.root().to_owned();
        cx.spawn(async move |this, cx| {
            let changes = cx.background_spawn(async move { git::status(&root) }).await;
            let _ = this.update(cx, |this, cx| {
                let moved = git::changes_moved(&this.changes, &changes, &touched);
                this.changes = changes;
                if moved && tell {
                    cx.emit(FilesEvent::GitChanged);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Picks `paths` as ⌘-clicks would, opening folders on the way, and the right click's menu
    /// at `menu` (for spikes: `AKYBA_PICK`).
    pub fn pick_paths(&mut self, paths: &[PathBuf], menu: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        for path in paths {
            let root = self.tree.root().to_owned();
            let mut folders: Vec<PathBuf> =
                path.ancestors().skip(1).take_while(|folder| *folder != root).map(Path::to_owned).collect();
            // Outermost first, so each folder's row is there to open.
            folders.reverse();
            for folder in folders {
                if !self.rows.iter().any(|row| row.path == folder && row.expanded) {
                    self.tree.toggle(&folder);
                    self.reflow(cx);
                }
            }
            self.picked.toggle(path.clone());
        }
        if let Some(at) = menu {
            let targets = self.picked.in_order(&self.order());
            let entry = self.rows.iter().find(|row| paths.first() == Some(&row.path)).cloned();
            self.menu = Some((entry, targets, at));
        }
        cx.notify();
    }

    /// The entries as the tree shows them, for picking a range.
    fn order(&self) -> Vec<PathBuf> {
        self.rows.iter().map(|row| row.path.clone()).collect()
    }

    fn click(&mut self, row: &Row, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.selected = Some(row.path.clone());
        // ⌘ and ⇧ pick, as in Finder, without opening anything.
        if modifiers.platform {
            self.picked.toggle(row.path.clone());
            cx.notify();
            return;
        }
        if modifiers.shift {
            let order = self.order();
            self.picked.extend(row.path.clone(), &order);
            cx.notify();
            return;
        }
        self.picked.pick(row.path.clone());
        if row.is_dir {
            self.tree.toggle(&row.path);
            self.reflow(cx);
        } else {
            cx.emit(FilesEvent::Open(row.path.clone()));
        }
        cx.notify();
    }

    /// The folder something new goes in: the entry's own, when it's a folder, else the one it's in;
    /// with no entry, the selected one's, else the root.
    fn folder_for(&self, entry: Option<&Row>) -> PathBuf {
        let root = self.tree.root().to_owned();
        let at = entry.map(|row| (row.path.clone(), row.is_dir)).or_else(|| {
            self.selected.clone().map(|path| {
                let is_dir =
                    self.rows.iter().find(|row| row.path == path).map_or_else(|| path.is_dir(), |row| row.is_dir);
                (path, is_dir)
            })
        });
        match at {
            Some((path, true)) => path,
            Some((path, false)) => path.parent().map_or(root, Path::to_owned),
            None => root,
        }
    }

    /// Asks for the name of a new file (or folder) in `folder`, makes it, and opens a new file.
    pub fn ask_new(&mut self, folder: Option<PathBuf>, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        let folder = folder.unwrap_or_else(|| self.folder_for(None));
        let shown = folder.strip_prefix(self.tree.root()).unwrap_or(&folder).display().to_string();
        let place = if shown.is_empty() { "the repository's top".to_owned() } else { shown };
        let (title, button) = if is_dir { ("New folder", "Create folder") } else { ("New file", "Create file") };
        let files = cx.weak_entity();
        let linked = self.linked.clone();
        ask_name(title, format!("In {place}"), String::new(), button, window, cx, move |name, _, cx| {
            let path = files::new_entry(&folder, &name)?;
            let files = files.clone();
            // Another Mac's: made there, then opened like one made here.
            if let Some((machine, root)) = &linked {
                let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().into_owned();
                let op = if is_dir { Op::NewFolder } else { Op::NewFile };
                crate::machines::tell(
                    *machine,
                    &FromPhone::FileOp { root: root.clone(), op, path: relative, to: None },
                    cx,
                );
                if !is_dir {
                    let _ = files.update(cx, |_, cx| cx.emit(FilesEvent::Open(path)));
                }
                return Ok(());
            }
            cx.spawn(async move |cx| {
                let made = path.clone();
                let done = cx
                    .background_spawn(async move {
                        if is_dir {
                            std::fs::create_dir_all(&made)
                        } else {
                            made.parent()
                                .map_or(Ok(()), std::fs::create_dir_all)
                                .and_then(|()| std::fs::write(&made, ""))
                        }
                    })
                    .await;
                if done.is_ok() {
                    let _ = files.update(cx, |this, cx| {
                        this.did(vec![Change::Made { path: path.clone(), folder: is_dir, trashed: None }], cx);
                        if !is_dir {
                            cx.emit(FilesEvent::Open(path));
                        }
                    });
                }
            })
            .detach();
            Ok(())
        });
    }

    /// Notes what was just done to the files, so ⌘Z undoes it.
    fn did(&mut self, step: Step, cx: &mut Context<Self>) {
        self.history.record(step);
        self.problem = None;
        cx.notify();
    }

    /// Undoes the last thing done to the files from the tree (`redo`: does it again), off the main
    /// thread. When the files have changed since, so it can't be, the tree says why under it.
    pub fn undo_or_redo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let step = if redo { self.history.take_redo() } else { self.history.take_undo() };
        let Some(step) = step else { return };
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(
                    async move { if redo { undo::redo(&step, &trash) } else { undo::undo(&step, &trash) } },
                )
                .await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(step) if redo => this.history.redid(step),
                    Ok(step) => this.history.undid(step),
                    Err(why) => {
                        let what = if redo { "redo" } else { "undo" };
                        this.problem = Some(format!("Couldn't {what} it: {why}."));
                        cx.notify();
                        return;
                    }
                }
                this.problem = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_rename(from: PathBuf, linked: Option<(u64, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let name = from.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let files = cx.weak_entity();
        ask_name("Rename", name.clone(), name, "Rename", window, cx, move |name, _, cx| {
            let to = files::renamed(&from, &name)?;
            if let Some((machine, root)) = &linked {
                let path = from.strip_prefix(root).unwrap_or(&from).to_string_lossy().into_owned();
                let op =
                    FromPhone::FileOp { root: root.clone(), op: Op::Rename, path, to: Some(name.trim().to_owned()) };
                crate::machines::tell(*machine, &op, cx);
                return Ok(());
            }
            let (from, files) = (from.clone(), files.clone());
            cx.spawn(async move |cx| {
                let step = vec![Change::Moved { from: from.clone(), to: to.clone() }];
                if cx.background_spawn(async move { std::fs::rename(from, to) }).await.is_ok() {
                    let _ = files.update(cx, |this, cx| this.did(step, cx));
                }
            })
            .detach();
            Ok(())
        });
    }

    /// Moves `paths` to the Trash once asked, one question for them all, so they can come back
    /// from there.
    fn ask_trash(
        paths: Vec<PathBuf>,
        folders: usize,
        linked: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = paths.first() else { return };
        let title = match (paths.len(), folders) {
            (1, _) => {
                let name = first.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                format!("Move “{name}” to the Trash?")
            }
            (count, 0) => format!("Move {count} files to the Trash?"),
            (count, folders) if folders == count => format!("Move {count} folders to the Trash?"),
            (count, _) => format!("Move {count} items to the Trash?"),
        };
        let cost = if folders > 0 {
            "Folders go with everything in them. You can put it all back from the Trash."
        } else if paths.len() == 1 {
            "You can put it back from the Trash."
        } else {
            "You can put them back from the Trash."
        };
        let files = cx.weak_entity();
        chrome::confirm(
            title,
            cost,
            "Move to Trash",
            move |_, cx| {
                let paths = paths.clone();
                // Another Mac's go to its own Trash.
                if let Some((machine, root)) = &linked {
                    for path in &paths {
                        let path = path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned();
                        crate::machines::tell(
                            *machine,
                            &FromPhone::FileOp { root: root.clone(), op: Op::Delete, path, to: None },
                            cx,
                        );
                    }
                    return;
                }
                let files = files.clone();
                cx.spawn(async move |cx| {
                    // Each one's place in the Trash, so ⌘Z puts it back from there.
                    let step: Step = cx
                        .background_spawn(async move {
                            paths
                                .into_iter()
                                .filter_map(|path| trash(&path).ok().map(|at| Change::Trashed { path, at }))
                                .collect()
                        })
                        .await;
                    let _ = files.update(cx, |this, cx| this.did(step, cx));
                })
                .detach();
            },
            window,
            cx,
        );
    }

    /// Puts `paths` on the clipboard, one a line, as Finder's Copy as Pathname does.
    fn copy_paths(paths: &[PathBuf], cx: &mut App) {
        let text = paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    /// Moves each of `paths` into `folder`, those that may go there, off the main thread: one step
    /// for ⌘Z to undo.
    fn move_all_into(paths: &[PathBuf], folder: &Path, cx: &mut Context<Self>) {
        let moves: Vec<(PathBuf, PathBuf)> =
            paths.iter().filter_map(|from| files::moved_into(from, folder).ok().map(|to| (from.clone(), to))).collect();
        if moves.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let step: Step = cx
                .background_spawn(async move {
                    moves
                        .into_iter()
                        .filter(|(from, to)| std::fs::rename(from, to).is_ok())
                        .map(|(from, to)| Change::Moved { from, to })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |this, cx| this.did(step, cx));
        })
        .detach();
    }

    fn open_menu(&mut self, entry: Option<Row>, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let targets = match &entry {
            Some(row) => {
                self.selected = Some(row.path.clone());
                let order = self.order();
                self.picked.for_menu(row.path.clone(), &order)
            }
            None => Vec::new(),
        };
        self.menu = Some((entry, targets, event.position));
        cx.notify();
    }

    fn pick(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some((entry, targets, _)) = self.menu.take() else { return };
        let folder = Some(self.folder_for(entry.as_ref()));
        let any = action.as_any();
        if any.is::<NewFile>() {
            self.ask_new(folder, false, window, cx);
        } else if any.is::<NewFolder>() {
            self.ask_new(folder, true, window, cx);
        } else if any.is::<TrashEntry>() {
            let folders =
                targets.iter().filter(|path| self.rows.iter().any(|row| row.path == **path && row.is_dir)).count();
            Self::ask_trash(targets, folders, self.linked.clone(), window, cx);
        } else if any.is::<ShowInFinder>() {
            show_in_finder(targets, cx);
        } else if any.is::<CopyPaths>() {
            Self::copy_paths(&targets, cx);
        } else if let Some(row) = entry
            && any.is::<RenameEntry>()
        {
            Self::ask_rename(row.path, self.linked.clone(), window, cx);
        }
        cx.notify();
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (entry, targets, position) = self.menu.as_ref()?;
        let mut items: Vec<crate::shell::menu::Item> = vec![
            Some(("file-plus", "New file", Box::new(NewFile))),
            Some(("folder-plus", "New folder", Box::new(NewFolder))),
        ];
        if entry.is_some() {
            items.push(None);
            // Another Mac's files aren't in this one's Finder.
            if self.linked.is_none() {
                items.push(Some(show_in_finder_item()));
            }
        }
        if entry.is_some() && targets.len() > 1 {
            // Several picked: what's done to them all (the question before trashing says how many).
            items.extend([
                Some(("files", "Copy paths", Box::new(CopyPaths) as Box<dyn Action>)),
                Some(("trash", "Move to Trash", Box::new(TrashEntry) as Box<dyn Action>)),
            ]);
        } else if entry.is_some() {
            items.extend([
                Some(("pencil", "Rename", Box::new(RenameEntry) as Box<dyn Action>)),
                Some(("files", "Copy path", Box::new(CopyPaths) as Box<dyn Action>)),
                Some(("trash", "Move to Trash", Box::new(TrashEntry) as Box<dyn Action>)),
            ]);
        }
        let files = cx.weak_entity();
        let pick = move |action: Box<dyn Action>, window: &mut Window, cx: &mut App| {
            let _ = files.update(cx, |this, cx| this.pick(action.as_ref(), window, cx));
        };
        let files = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut App| {
            let _ = files.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        };
        Some(crate::shell::menu::render_at("file-menu", items, *position, pick, dismiss, cx))
    }

    #[profiling::function]
    fn render_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = self.rows[index].clone();
        let selected = self.picked.contains(&row.path);
        let state = self.changes.get(&row.path).copied();
        // Dragging a picked entry carries every picked one; any other, itself alone.
        let dragged = if selected && self.picked.len() > 1 {
            DraggedEntry { paths: self.picked.in_order(&self.order()), name: format!("{} items", self.picked.len()) }
        } else {
            DraggedEntry { paths: vec![row.path.clone()], name: row.name.clone() }
        };
        // A closed folder with changes beneath it gets a quiet dot, so nothing hides in it.
        let changed_inside = row.is_dir && !row.expanded && git::has_changes_under(&self.changes, &row.path);
        // What git ignores (build output, node_modules, local env files) is listed, but its name,
        // icon and chevron step back, so it reads as scenery.
        let quiet = row.ignored && !selected;
        let name_color = match state {
            _ if quiet => chrome::row_quiet(),
            Some(FileState::Deleted) if !selected => theme::color(color::INK_FAINT),
            _ => chrome::row_name(),
        };
        let icon = match (row.is_dir, row.expanded) {
            (true, true) => FileIcon::Icon("folder-open"),
            (true, false) => FileIcon::Icon("folder"),
            (false, _) => file_icon(&row.name),
        };
        let entry = div()
            .id(("file", index))
            .w_full()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(px(ROW_HEIGHT))
            .pl(px(f32::from(u16::try_from(row.depth).unwrap_or(u16::MAX)) * INDENT + 6.) + chrome::card_bleed())
            .pr(chrome::card_row_inset(space::SPACE_3))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .text_color(name_color)
            .when(selected, |row| row.bg(theme::fill_pressed()))
            .when(!selected, |row| {
                row.hover(move |s| {
                    let s = s.bg(theme::fill_hover());
                    if quiet { s.text_color(chrome::row_quiet_lit()) } else { s }
                })
            })
            .child(div().w(px(12.)).flex_none().when(row.is_dir, |slot| {
                slot.child(chrome::icon(
                    if row.expanded { "chevron-down" } else { "chevron-right" },
                    icon::SM,
                    if quiet { chrome::row_quiet() } else { theme::color(color::INK_FAINT) },
                ))
            }))
            .child(render_icon(icon, if quiet { chrome::row_quiet() } else { theme::color(color::INK_MUTED) }))
            .child(chrome::row_words(div().flex_1().min_w_0().truncate()).child(row.name.clone()))
            .children(state.map(|state| {
                div()
                    .flex_none()
                    .font_family(akyba_design::font::MONO)
                    .text_scale(text::MICRO)
                    .text_color(theme::color(badge_color(state)))
                    .child(state.badge())
            }))
            .when(changed_inside, |row| {
                row.child(
                    div()
                        .flex_none()
                        .size(px(akyba_design::size::DOT))
                        .map(crate::chrome::pill)
                        .bg(theme::color(color::AMBER_TEXT)),
                )
            })
            .on_mouse_down(MouseButton::Right, {
                let row = row.clone();
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_menu(Some(row.clone()), event, cx);
                })
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            // A folder takes what's dropped on it; a file, the folder it's in.
            .drag_over::<DraggedEntry>(|style, _, _, _| style.bg(theme::fill_pressed()))
            .on_drop({
                let folder = if row.is_dir {
                    row.path.clone()
                } else {
                    row.path.parent().map(Path::to_owned).unwrap_or_default()
                };
                cx.listener(move |this, dragged: &DraggedEntry, _, cx| {
                    // Moving across folders is this Mac's: another Mac's tree renames in place only.
                    if this.linked.is_none() {
                        Self::move_all_into(&dragged.paths, &folder, cx);
                    }
                })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click(&row, event.modifiers(), window, cx);
            }));
        entry.into_any_element()
    }
}

/// A file's mark: a Lucide icon, or a language's letters in a small square (filled for code,
/// outlined for configuration formats), the icon's size and colour either way.
fn render_icon(icon: FileIcon, tint: gpui_kit::Hsla) -> AnyElement {
    let letters = |text: &'static str, filled: bool| {
        div()
            .flex_none()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::corner(3.))
            .font_family(akyba_design::font::MONO)
            .font_weight(gpui_kit::FontWeight::BOLD)
            .text_size(px(if text.len() > 1 { 7. } else { 9. }))
            .line_height(px(14.)) // off-scale: a letter inside a 14px icon
            .map(|square| {
                if filled {
                    square.bg(tint).text_color(theme::color(color::SURFACE))
                } else {
                    square.border_1().border_color(tint).text_color(tint)
                }
            })
            .child(text)
            .into_any_element()
    };
    match icon {
        FileIcon::Icon(name) => chrome::icon(name, icon::MD, tint).into_any_element(),
        FileIcon::Language(text) => letters(text, true),
        FileIcon::Format(text) => letters(text, false),
    }
}

fn badge_color(state: FileState) -> akyba_design::Token {
    match state {
        FileState::Modified | FileState::Renamed => color::AMBER_TEXT,
        FileState::Added | FileState::Untracked => color::TERM_GREEN,
        FileState::Deleted | FileState::Conflicted => color::RED,
    }
}

/// Files or folders being dragged to another folder: the one under the pointer, or every picked
/// one when it's among them.
#[derive(Clone)]
struct DraggedEntry {
    paths: Vec<PathBuf>,
    name: String,
}

impl Render for DraggedEntry {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        chrome::floating(div())
            .px(len(space::SPACE_3))
            .py(len(space::SPACE_1))
            .rounded(theme::corner(radius::RADIUS_SM))
            .text_scale(text::LABEL)
            .text_color(theme::color(color::INK))
            .child(self.name.clone())
    }
}

/// Asks for a name in a dialog: `done` gets it, and the dialog stays open with what's wrong when
/// it says no.
pub fn ask_name(
    title: &'static str,
    note: String,
    initial: String,
    button: &'static str,
    window: &mut Window,
    cx: &mut App,
    done: impl Fn(String, &mut Window, &mut App) -> Result<(), String> + 'static,
) {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
    let problem: std::rc::Rc<std::cell::RefCell<Option<String>>> = std::rc::Rc::default();
    let done = std::rc::Rc::new(done);
    let field = input.clone();
    chrome::open_dialog_at(&field, window, cx, move |dialog, _, _| {
        let submit = {
            let (input, problem, done) = (input.clone(), problem.clone(), done.clone());
            move |window: &mut Window, cx: &mut App| {
                let name = input.read(cx).value().to_string();
                match done(name, window, cx) {
                    Ok(()) => window.close_dialog(cx),
                    Err(why) => {
                        *problem.borrow_mut() = Some(why);
                        window.refresh();
                    }
                }
            }
        };
        let on_ok = submit.clone();
        let wrong = problem.borrow().clone();
        let field = div()
            .flex()
            .flex_col()
            // Without a sentence the field sits right under the title.
            .when(!note.is_empty(), |field| {
                field.child(
                    div()
                        .pb(len(space::SPACE_2))
                        .text_scale(text::LABEL)
                        .text_color(theme::color(color::INK_MUTED))
                        .child(note.clone()),
                )
            })
            .child(crate::chrome::input(&input))
            .children(wrong.map(|why| chrome::problem(why).pt(len(space::SPACE_2)).text_scale(text::LABEL)));
        let content = chrome::over_buttons_near(
            field,
            chrome::Above::Edge,
            // Cancel beside the way on, as every question's buttons are.
            div()
                .flex()
                .justify_end()
                .gap(len(space::SPACE_2))
                .child(
                    chrome::button(("ask-name-cancel", 0usize), "Cancel", false)
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    chrome::button(("ask-name", 0usize), button, true)
                        .on_click(move |_, window, cx| submit(window, cx)),
                ),
        );
        chrome::dialog(dialog, title, akyba_design::size::DIALOG_SMALL, content).on_ok(move |_, window, cx| {
            on_ok(window, cx);
            false
        })
    });
}

/// Moves `path` to the Trash, as Finder does, and answers where in the Trash it went (a name may
/// change there, when the Trash has one already), so it can be put back.
pub fn trash(path: &Path) -> Result<PathBuf, String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let mut went = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut went))
        .map_err(|error| error.localizedDescription().to_string())?;
    went.and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .ok_or_else(|| "the Trash didn't say where it went".to_owned())
}

impl Render for FilesView {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.tree.root().to_owned();
        div()
            .id("file-tree-area")
            .key_context("Files")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| {
                this.picked.clear();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UndoFileChange, _, cx| this.undo_or_redo(false, cx)))
            .on_action(cx.listener(|this, _: &RedoFileChange, _, cx| this.undo_or_redo(true, cx)))
            .size_full()
            .flex()
            .flex_col()
            // A right click below the entries makes something at the top, and a drop there moves
            // what's dragged to the top.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.open_menu(None, event, cx)),
            )
            .on_drop(cx.listener(move |this, dragged: &DraggedEntry, _, cx| {
                if this.linked.is_none() {
                    Self::move_all_into(&dragged.paths, &root, cx);
                }
            }))
            .child(
                uniform_list(
                    "file-tree",
                    self.rows.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|index| this.render_row(index, cx)).collect::<Vec<_>>()
                    }),
                )
                // To the card's inner edges, so a row's fill is; its rows' padding keeps them lined
                // up with the tabs.
                .flex_1()
                .map(chrome::card_list)
                // Up to the tabs' line, with that much room before the first row, which stays the
                // list's: every row is a row high with its words in its middle, the first too, as in
                // the groups. Down to the line or edge under the files.
                .mt(px(0.) - len(space::SPACE_1))
                .pt(len(space::SPACE_1))
                .mb(px(0.) - len(space::SPACE_1)),
            )
            .children(self.problem.clone().map(|problem| {
                chrome::problem(problem)
                    .flex_none()
                    .pt(len(space::SPACE_2))
                    .px(len(space::SPACE_2))
                    .text_scale(text::META)
            }))
            .children(self.render_menu(cx))
    }
}
