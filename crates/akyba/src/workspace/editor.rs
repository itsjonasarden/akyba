//! The editor beside the grid: opening and saving files, and the pages it shows.

use super::*;
use crate::editor::editor_view::{
    CloseAllFiles, CloseFilesToTheLeft, CloseFilesToTheRight, CloseOtherFiles, CloseSavedFiles,
};
use akyba_core::editor::tabs::Close;

impl Workspace {
    /// Shows the editor panel. A maximised pane covers it, so the pane is restored first.
    pub(super) fn show_editor(&mut self) {
        self.panels.editor = true;
        self.uncover();
    }

    /// The editor's button and shortcut (⌘E), the same way as the sidebar's.
    pub(super) fn toggle_editor(&mut self, cx: &mut Context<Self>) {
        self.panels.editor = self.uncover() || !self.panels.editor;
        self.remember_panels(cx);
        cx.notify();
    }

    /// Opens `path` in the editor, showing the editor if it was hidden.
    pub fn open_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.open(path, window, cx));
        self.show_editor();
        cx.notify();
    }

    /// The files with unsaved changes in every editor of the window, those out of sight too.
    pub fn unsaved_files(&self, cx: &gpui_kit::App) -> Vec<Unsaved> {
        let here = std::iter::once((&self.editor, self.root.clone()))
            .chain(self.editors.iter().map(|(group, editor)| (editor, self.repo_of_group(group))));
        let there =
            self.linked.iter().chain(&self.linked_aside).map(|linked| (&linked.editor, PathBuf::from(&linked.root)));
        here.chain(there).flat_map(|(editor, root)| Self::unsaved_in(editor, &root, cx)).collect()
    }

    pub(super) fn unsaved_in(editor: &Entity<EditorView>, root: &Path, cx: &gpui_kit::App) -> Vec<Unsaved> {
        let unsaved = editor.read(cx).unsaved(cx).into_iter();
        unsaved.map(|(file, name)| Unsaved { editor: editor.clone(), file, name, root: root.to_owned() }).collect()
    }

    /// Keeps count of them, for macOS asking whether Akyba may quit.
    pub(super) fn count_unsaved(&self, window: &Window, cx: &gpui_kit::App) {
        unsaved::count(window, self.unsaved_files(cx).len());
    }

    /// Closes files open in `editor`, asking once first about those among them with unsaved
    /// changes. Cancel closes none of them.
    pub(super) fn close_files(
        &mut self,
        editor: &Entity<EditorView>,
        files: Vec<gpui_kit::EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() {
            return;
        }
        let asked: Vec<Unsaved> = self
            .unsaved_files(cx)
            .into_iter()
            .filter(|open| open.editor == *editor && files.contains(&open.file))
            .collect();
        let editor = editor.clone();
        let close = move |window: &mut Window, cx: &mut gpui_kit::App| {
            editor.update(cx, |editor, cx| editor.close(&files, window, cx));
        };
        if asked.is_empty() {
            close(window, cx);
        } else {
            unsaved::ask(asked, self.settings.format_on_save, close, window, cx);
        }
    }

    /// Closes the files `close` closes, on the file in front of the editor showing: its shortcut,
    /// its line in the menu bar or the palette.
    fn close_files_by(&mut self, close: Close, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor().clone();
        let files = editor.read(cx).to_close(close, None, cx);
        self.close_files(&editor, files, window, cx);
    }

    /// The editor's ways to close several files at once, wherever the keyboard is.
    pub(super) fn on_close_files_actions<E: gpui_kit::InteractiveElement>(
        root: E,
        linked: bool,
        cx: &mut Context<Self>,
    ) -> E {
        root.offer(
            linked,
            cx.listener(|this, _: &CloseOtherFiles, window, cx| this.close_files_by(Close::Others, window, cx)),
        )
        .offer(
            linked,
            cx.listener(|this, _: &CloseFilesToTheRight, window, cx| {
                this.close_files_by(Close::ToTheRight, window, cx);
            }),
        )
        .offer(
            linked,
            cx.listener(|this, _: &CloseFilesToTheLeft, window, cx| this.close_files_by(Close::ToTheLeft, window, cx)),
        )
        .offer(
            linked,
            cx.listener(|this, _: &CloseSavedFiles, window, cx| this.close_files_by(Close::Saved, window, cx)),
        )
        .offer(linked, cx.listener(|this, _: &CloseAllFiles, window, cx| this.close_files_by(Close::All, window, cx)))
    }

    /// Closes the file being typed in, if one is; ⌘W is a pane's otherwise.
    pub(super) fn close_typed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.editor().clone();
        let Some(file) = editor.read(cx).typed_in(window, cx) else { return false };
        self.close_files(&editor, vec![file], window, cx);
        true
    }

    /// An editor panel, for a repo's open files. The panel can take the grid's room; the workbench
    /// follows its changes.
    pub(super) fn new_editor(window: &mut Window, cx: &mut Context<Self>) -> Entity<EditorView> {
        let editor = cx.new(|_| EditorView::default());
        cx.observe_in(&editor, window, |this, _, window, cx| {
            this.count_unsaved(window, cx);
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&editor, window, |this, editor, event: &CloseFiles, window, cx| {
            this.close_files(editor, event.0.clone(), window, cx);
        })
        .detach();
        // Review comments go to the agent working where the changes are.
        cx.subscribe_in(&editor, window, |this, _, event: &SendToAgent, window, cx| {
            this.send_to_agent(&event.repo, &event.message, window, cx);
        })
        .detach();
        // A change staged or reverted from the review: the list of changes reads again.
        cx.subscribe(&editor, |this, _, event: &Touched, cx| {
            if let Some(views) = this.roots.get(&event.repo) {
                views.changes.update(cx, ChangesView::reload);
            }
        })
        .detach();
        editor
    }

    /// Puts the grid showing aside and shows `project`'s, empty if it has none yet.
    pub(super) fn show_page(&mut self, project: &Path) {
        if self.page == project {
            return;
        }
        let grid = self.pages.remove(project).unwrap_or_default();
        let hidden = std::mem::replace(&mut self.layout, grid);
        if !hidden.is_empty() {
            self.pages.insert(self.page.clone(), hidden);
        }
        project.clone_into(&mut self.page);
        // Cells are numbered per grid: a menu or a drop meant for one isn't the other's.
        self.open_menu = None;
        self.drop_target = None;
    }

    /// Every tab of the window: the grid showing's, then the other repos'.
    pub(super) fn all_tabs(&self) -> Vec<TabId> {
        self.layout.tabs().chain(self.pages.values().flat_map(Layout::tabs)).collect()
    }

    /// Saves the file in front, formatting it if the setting is on.
    pub fn save_file(&mut self, cx: &mut Context<Self>) {
        let (root, format) = (self.root.clone(), self.settings.format_on_save);
        self.editor().clone().update(cx, |editor, cx| editor.save(&root, format, cx));
    }

    /// Shows the Changes tab and reviews its first file once the changes are read (spikes).
    /// Opens the database diagram for the folder the sidebar shows.
    pub fn show_schema(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.editor.update(cx, |editor, cx| {
            editor.show_schema(&root, cx);
            if std::env::var_os("AKYBA_SCHEMA").is_some() {
                editor.maximize(cx);
            }
        });
        self.show_editor();
        cx.notify();
    }

    /// Opens the lineage graph of the dbt project in the folder the sidebar shows, if it has one.
    pub fn show_lineage(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.roots.get(&self.root).and_then(|views| views.dbt_project.clone()) else { return };
        self.editor.update(cx, |editor, cx| {
            editor.show_lineage(&project, cx);
            if std::env::var_os("AKYBA_LINEAGE").is_some() {
                editor.maximize(cx);
            }
        });
        self.show_editor();
        cx.notify();
    }

    /// How many terminal tabs the window has (spikes).
    pub fn tab_count(&self) -> usize {
        self.layout.tabs().count()
    }

    /// Makes the editor panel take the grid's room (spikes).
    pub fn maximize_editor(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, EditorView::maximize);
    }

    /// Lists the language servers' errors and warnings.
    pub fn show_problems(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, EditorView::show_problems);
    }

    /// Asks the open file's language server about `line`:`character` (spikes).
    pub fn probe_language(&mut self, line: u32, character: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.probe_language(line, character, window, cx));
    }

    /// Opens the History tab for the folder the sidebar shows.
    pub fn show_history(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.editor.update(cx, |editor, cx| {
            editor.show_history(&root, cx);
            if std::env::var_os("AKYBA_HISTORY").is_some() {
                editor.maximize(cx);
            }
        });
        self.show_editor();
        cx.notify();
    }

    /// The editor panel, for spikes.
    /// The editor showing: a linked Mac's repo's own while one shows, else this Mac's.
    pub fn editor(&self) -> &Entity<EditorView> {
        self.linked.as_ref().map_or(&self.editor, |linked| &linked.editor)
    }

    pub fn review_first_change(&mut self, cx: &mut Context<Self>) {
        self.sidebar_tab = SidebarTab::Changes;
        let changes =
            self.linked.as_ref().map_or_else(|| self.current_root().changes.clone(), |linked| linked.changes.clone());
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            changes.update(cx, |changes, cx| changes.open(0, cx));
        })
        .detach();
        cx.notify();
    }

    /// Shows Changes in the sidebar, for spikes.
    pub fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.sidebar_tab = SidebarTab::Changes;
        cx.notify();
    }

    /// Picks files by their paths from the repo's top, in Files or Changes (whichever shows), for
    /// spikes (`AKYBA_PICK`); `menu` opens the right click's menu on the first.
    pub fn pick_files(&mut self, paths: &[String], menu: bool, cx: &mut Context<Self>) {
        let Some(views) = self.roots.get(&self.root) else { return };
        let root = self.root.clone();
        let at = gpui_kit::point(gpui_kit::px(160.), gpui_kit::px(330.));
        if self.sidebar_tab == SidebarTab::Changes {
            views.changes.update(cx, |changes, cx| changes.pick_paths(paths, menu.then_some(at), cx));
        } else {
            let paths: Vec<PathBuf> = paths.iter().map(|path| root.join(path)).collect();
            views.files.update(cx, |files, cx| files.pick_paths(&paths, menu.then_some(at), cx));
        }
    }

    /// Pictures of the focused pane's running app, kept for its repository, all worktrees together.
    pub fn show_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let repo = git::main_worktree(&checkout).unwrap_or_else(|| checkout.clone());
        let folder: String =
            repo.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let Some(root) = settings::data_dir().map(|dir| dir.join("pictures").join(folder)) else { return };
        let tab = self.layout.focused_tab();
        let branch =
            tab.and_then(|tab| self.checkouts.get(&tab)).map(|checkout| checkout.branch.clone()).unwrap_or_default();
        let servers = self.focused_servers(cx);
        crate::editor::pictures_view::open(root, branch, servers, window, cx);
    }
}
