//! The editor panel: open files as tabs in its strip, the active one in its well, with syntax
//! highlighting from gpui-component's tree-sitter editor. A Changes tab, when open, reviews the
//! repository's diff with gpui-component's diff view.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use akyba_core::editor::tabs::{self, Close};
use akyba_core::format;
use akyba_core::git::{self, Scope};
use akyba_design::{color, radius, space};
use gpui_kit::component::diff::{Diff, DiffFile, DiffLinePosition, DiffLineRange, DiffMode, DiffState};
use gpui_kit::component::input::{Editor, EditorState, InputEvent, InputState};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EntityId, EventEmitter, InteractiveElement as _, IntoElement,
    MouseButton, ObjectFit, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Subscription, Task, Window, div, img, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::editor::lineage_view::LineageView;
use crate::editor::lsp::{self, Provider, Servers, Status};
use crate::editor::preview_view::PreviewView;
use crate::editor::problems_view::{self, ProblemsView};
use crate::editor::references_view::ReferencesView;
use crate::editor::schema_view::SchemaView;
use crate::git::history_view::{HistoryEvent, HistoryView};
use crate::git::review_comments::{self, ReviewComments, SendToAgent, Touched};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_core::grid::image_zoom::Zoom;
use akyba_design::icon;
use akyba_design::text;

/// Files larger than this open read-only elsewhere; the editor keeps the whole text in memory.
const MAX_SIZE: u64 = 4 * 1024 * 1024;

struct OpenFile {
    path: PathBuf,
    state: Entity<EditorState>,
    /// The text as it is on disk, to tell whether there are unsaved changes.
    saved: String,
    /// The file changed on disk while it had unsaved changes here; the user picks which to keep.
    changed_on_disk: bool,
    /// How its language server answers for it, when Akyba knows one for its language.
    language: Option<Status>,
    /// Asking its server for its problems, a moment after the last change.
    pull: Option<Task<()>>,
    /// A picture (a screenshot an agent took, say), shown rather than edited; its text stays empty.
    image: bool,
    /// How the picture is zoomed and where it's moved to, when it's one.
    picture: Picture,
    /// Where the file lives when it's another Mac's (Machines): read and saved through the link.
    linked: Option<LinkedFile>,
    _changes: Subscription,
}

/// A file of another Mac's: its root and path there, the version read, and a save on its way.
struct LinkedFile {
    machine: u64,
    root: String,
    relative: String,
    version: String,
    /// The text a save sent, until the other Mac says it's written.
    saving: Option<String>,
    /// The person chose to take the other Mac's copy: the next read replaces the text.
    reloading: bool,
}

/// A picture's view: its own size, the panel it's shown in (as last drawn), the zoom, and a drag
/// in progress.
#[derive(Default)]
struct Picture {
    size: (f32, f32),
    panel: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    zoom: Zoom,
    dragged_from: Option<gpui_kit::Point<gpui_kit::Pixels>>,
}

impl Picture {
    fn panel_size(&self) -> (f32, f32) {
        let bounds = self.panel.get();
        (f32::from(bounds.size.width), f32::from(bounds.size.height))
    }

    /// Where `position` (in the window) is in the panel.
    fn in_panel(&self, position: gpui_kit::Point<gpui_kit::Pixels>) -> (f32, f32) {
        let origin = self.panel.get().origin;
        (f32::from(position.x - origin.x), f32::from(position.y - origin.y))
    }

    fn middle(&self) -> (f32, f32) {
        let (width, height) = self.panel_size();
        (width / 2., height / 2.)
    }
}

impl OpenFile {
    fn document(&self) -> Option<&Arc<akyba_core::editor::lsp::Document>> {
        match &self.language {
            Some(Status::Running(document)) => Some(document),
            _ => None,
        }
    }
}

impl OpenFile {
    fn name(&self) -> String {
        self.path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    fn dirty(&self, cx: &gpui_kit::App) -> bool {
        self.state.read(cx).value().as_ref() != self.saved
    }
}

/// A review of changes in the Changes tab: a scope's (kept current as agents work), or one
/// commit's (`scope` is `None`).
struct Review {
    state: Entity<DiffState>,
    scope: Option<Scope>,
    label: String,
    /// The branch reviewed and the one it's measured against, when they're known: "abc-244 → main".
    branch: Option<String>,
    base: Option<String>,
    /// The ⋯ menu is open.
    menu: bool,
    /// The file the keys last moved to, for the next and previous file.
    file: usize,
    /// The line under the pointer, which C comments on.
    hovered: Option<DiffLinePosition>,
    /// Draws the review again when its diff changes on its own: its syntax colours arrive from the
    /// background after the files do.
    _redraw: Subscription,
    /// Comments for the agent, on a review of changes still being made (not on an old commit).
    comments: Option<(Entity<ReviewComments>, [Subscription; 2])>,
}

impl Review {
    /// Takes a newer reading of the same changes: what's at the top stays there, and the comments and
    /// the line under the pointer follow their lines.
    fn take(&mut self, files: Vec<DiffFile>, cx: &mut Context<EditorView>) {
        let before = self.state.read(cx).files().to_vec();
        if let Some((comments, _)) = &self.comments {
            comments.update(cx, |comments, cx| comments.follow(&before, &files, cx));
        }
        self.hovered = self.hovered.take().map(|line| {
            let (path, side, number) = (line.path().clone(), line.side(), line.line());
            let range = DiffLineRange::new(path.clone(), side, number, number);
            let now = review_comments::moved(&range, &before, &files).map_or(number, |range| range.start());
            DiffLinePosition::new(path, side, now)
        });
        // The next and the previous file are the ones beside the file last gone to.
        let at = before.get(self.file).and_then(|old| files.iter().position(|file| file.path() == old.path()));
        self.file = at.unwrap_or(self.file).min(files.len().saturating_sub(1));
        self.state.update(cx, |state, cx| state.update_files(files, cx));
    }
}

/// File tabs were closed: by a tab's ✕, its middle click or its right-click menu. The workspace
/// closes them, asking first, once, about those with unsaved changes: it knows the repository each
/// file is saved in.
pub struct CloseFiles(pub Vec<EntityId>);

gpui_kit::actions!(
    akyba,
    [
        /// Closes every file but the one in front, or the one whose tab was right-clicked.
        CloseOtherFiles,
        CloseFilesToTheRight,
        CloseFilesToTheLeft,
        /// Closes every file without unsaved changes.
        CloseSavedFiles,
        CloseAllFiles
    ]
);

/// A tab's right-click menu, in its order: each way to close, its words, and the action whose
/// shortcut it shows. Close shows ⌘W, which closes the file in front.
fn close_lines() -> [(Close, &'static str, Box<dyn gpui_kit::Action>); 6] {
    [
        (Close::This, "Close", Box::new(crate::workspace::CloseTab)),
        (Close::Others, "Close others", Box::new(CloseOtherFiles)),
        (Close::ToTheRight, "Close to the right", Box::new(CloseFilesToTheRight)),
        (Close::ToTheLeft, "Close to the left", Box::new(CloseFilesToTheLeft)),
        (Close::Saved, "Close saved", Box::new(CloseSavedFiles)),
        (Close::All, "Close all", Box::new(CloseAllFiles)),
    ]
}

/// How saving a file went.
pub enum Saving {
    Done,
    /// A linked Mac has yet to say.
    Waiting,
    Failed(String),
}

/// What the editor panel tells the status bar.
#[derive(Default)]
pub struct EditorStatus {
    pub errors: usize,
    pub warnings: usize,
    /// The cursor in the file in front, 1-based: line and column.
    pub cursor: Option<(u32, u32)>,
    /// The file in front's language, as people call it.
    pub language: Option<String>,
    /// Its language server: the server's name and how it's doing.
    pub server: Option<(String, ServerState)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServerState {
    Starting,
    Ready,
    /// Not installed, being installed, or stopped: the strip says which.
    Absent,
}

/// Renaming a symbol: the field in the strip, and where the symbol is.
struct Rename {
    input: Entity<InputState>,
    path: PathBuf,
    position: lsp_types::Position,
    _events: Subscription,
}

/// Which of the panel's tabs is in front.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Front {
    #[default]
    File,
    Review,
    History,
    Schema,
    Lineage,
    References,
    Problems,
    Preview,
}

#[derive(Default)]
pub struct EditorView {
    files: Vec<OpenFile>,
    /// Where the strip's tabs are scrolled to, when there are more than fit.
    tabs_scroll: gpui_kit::ScrollHandle,
    /// The tab brought into view last, how many there were and the room they had.
    tab_in_view: std::cell::Cell<(Option<usize>, usize, gpui_kit::Pixels)>,
    /// The editor settings the open files were last given; the files follow a change on the next frame.
    applied: Option<crate::settings::EditorSettings>,
    active: usize,
    review: Option<Review>,
    front: Front,
    /// Every branch's commits as a graph, once opened.
    history: Option<Entity<HistoryView>>,
    /// Keeps History's clicks reaching this panel while it's open.
    history_events: Option<Subscription>,
    /// The database diagram, once opened.
    schema: Option<Entity<SchemaView>>,
    /// The running app's page, once opened.
    preview: Option<Entity<PreviewView>>,
    /// The dbt project's lineage graph, once opened.
    lineage: Option<Entity<LineageView>>,
    /// Where a symbol is used, once asked.
    references: Option<Entity<ReferencesView>>,
    /// The rename in progress, if any.
    rename: Option<Rename>,
    /// Every problem the language servers report, by file.
    problems: BTreeMap<PathBuf, Vec<lsp_types::Diagnostic>>,
    /// The list of them, once opened.
    problems_view: Option<Entity<ProblemsView>>,
    /// The language servers, started with the first file that has one.
    servers: Option<Servers>,
    /// Applies what the servers report while the panel lives.
    server_events: Option<Task<()>>,
    /// Whether the panel takes the grid's room too, for a diagram or the history.
    maximized: bool,
    /// Why the last file could not be opened or saved, shown in the strip until the next action.
    problem: Option<String>,
    /// The linked Mac and root whose files and changes this editor shows (Machines).
    linked_root: Option<(u64, String)>,
    /// The right-click menu of a file's tab, while it's open: the file and where the click was.
    tab_menu: Option<(EntityId, gpui_kit::Point<gpui_kit::Pixels>)>,
}

impl EditorView {
    /// Opens `path` in a tab, or brings its tab forward if it is already open.
    #[profiling::function]
    pub fn open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        self.front = Front::File;
        if let Some(index) = self.files.iter().position(|file| file.path == path) {
            self.active = index;
            cx.notify();
            return;
        }
        let image = is_image(path);
        let text = match std::fs::metadata(path) {
            // A picture is drawn, not read as text, however large.
            Ok(_) if image => Ok(String::new()),
            Ok(meta) if meta.len() > MAX_SIZE => Err(format!("{} is too large to edit here", display_name(path))),
            Ok(_) => std::fs::read_to_string(path).map_err(|_| format!("{} is not a text file", display_name(path))),
            Err(error) => Err(format!("{}: {error}", display_name(path))),
        };
        let text = match text {
            Ok(text) => text,
            Err(problem) => {
                self.problem = Some(problem);
                cx.notify();
                return;
            }
        };
        let language = language_for(path);
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).language(language).searchable(true);
            let settings = cx.try_global::<crate::settings::EditorSettings>().cloned().unwrap_or_default();
            apply_settings(&mut state, &settings, window, cx);
            state.set_value(text.clone(), window, cx);
            state
        });
        let changes = Self::follow_typing(&state, cx);
        let language = if image { None } else { self.start_language(path, &text, &state, cx) };
        self.files.push(OpenFile {
            path: path.to_owned(),
            state,
            saved: text,
            changed_on_disk: false,
            language,
            pull: None,
            image,
            picture: Picture { size: picture_size(path), ..Picture::default() },
            linked: None,
            _changes: changes,
        });
        self.active = self.files.len() - 1;
        self.pull_diagnostics(self.active, Duration::ZERO, cx);
        cx.notify();
    }

    /// Keeps a file's language server, and what shows of it, up with what's typed in it.
    fn follow_typing(state: &Entity<EditorState>, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe(state, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(index) = this.files.iter().position(|file| file.state == state)
                    && let Some(document) = this.files[index].document()
                {
                    document.sync(state.read(cx).value().as_ref());
                    this.pull_diagnostics(index, Duration::from_millis(400), cx);
                }
                cx.notify();
            }
        })
    }

    /// Asks a server that reports problems only when asked (TypeScript 7) for the file's, after
    /// `delay`; a newer change cancels the question.
    #[profiling::function]
    fn pull_diagnostics(&mut self, index: usize, delay: Duration, cx: &mut Context<Self>) {
        let Some(file) = self.files.get_mut(index) else { return };
        let Some(document) = file
            .document()
            .filter(|document| !document.server.is_ready() || document.server.can("diagnosticProvider"))
            .cloned()
        else {
            return;
        };
        file.pull = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let params = serde_json::json!({ "textDocument": { "uri": document.uri } });
            let Ok(answer) = document.server.request("textDocument/diagnostic", params).await else { return };
            // "unchanged" keeps what's shown.
            if answer.get("kind").and_then(serde_json::Value::as_str) != Some("full") {
                return;
            }
            let items = answer.get("items").cloned().unwrap_or_default();
            let diagnostics = serde_json::from_value(items).unwrap_or_default();
            let uri = document.uri.clone();
            let _ = this.update(cx, |this, cx| this.server_event(lsp::Event::Diagnostics { uri, diagnostics }, cx));
        }));
    }

    /// The text of the file in front, when a file is.
    pub fn front_state(&self) -> Option<Entity<EditorState>> {
        self.files.get(self.active).filter(|_| self.front == Front::File).map(|file| file.state.clone())
    }

    /// What the status bar shows about the panel.
    pub fn status(&self, cx: &gpui_kit::App) -> EditorStatus {
        let (errors, warnings) = problems_view::counts(&self.problems);
        let mut status = EditorStatus { errors, warnings, ..EditorStatus::default() };
        let Some(file) = self.files.get(self.active).filter(|_| self.front == Front::File) else { return status };
        if file.image {
            return status;
        }
        let position = file.state.read(cx).cursor_position();
        status.cursor = Some((position.line + 1, position.character + 1));
        status.language = Some(language_name(language_for(&file.path)));
        status.server = file.language.as_ref().map(|language| match language {
            Status::Running(document) => {
                let state = if document.server.is_ready() { ServerState::Ready } else { ServerState::Starting };
                (document.server.name.to_owned(), state)
            }
            Status::Missing(spec) | Status::Installing(spec) => (spec.name.to_owned(), ServerState::Absent),
            Status::Failed(_) => (String::new(), ServerState::Absent),
        });
        status
    }

    /// Opens `path` with the cursor at `position` (go to definition, a reference).
    pub fn open_at(&mut self, path: &Path, position: lsp_types::Position, window: &mut Window, cx: &mut Context<Self>) {
        self.open(path, window, cx);
        if let Some(file) = self.files.iter().find(|file| file.path == path) {
            let state = file.state.clone();
            state.update(cx, |state, cx| {
                state.set_cursor_position(position, window, cx);
                state.focus(window, cx);
            });
        }
    }

    /// Asks the active file's server everything at `line`:`character` and prints the answers, then
    /// shows its references (spikes: hover, completion and definition need a person otherwise).
    pub fn probe_language(&mut self, line: u32, character: u32, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::RopeExt as _;
        let Some(file) = self.files.get(self.active) else { return };
        let state = file.state.clone();
        let (editor, path) = (cx.weak_entity(), file.path.clone());
        let (text, providers) = {
            let state = state.read(cx);
            let lsp = state.lsp();
            let providers = (
                lsp.hover_provider.clone(),
                lsp.definition_provider.clone(),
                lsp.completion_provider.clone(),
                lsp.code_action_providers.first().cloned(),
            );
            (state.text().clone(), providers)
        };
        let offset = text.position_to_offset(&lsp_types::Position::new(line, character));
        let (hover, definition, completion, actions) = providers;
        let hover = hover.map(|provider| provider.hover(&text, offset, window, cx));
        let definition = definition.map(|provider| provider.definitions(&text, offset, window, cx));
        let context = lsp_types::CompletionContext {
            trigger_kind: lsp_types::CompletionTriggerKind::INVOKED,
            trigger_character: None,
        };
        let completion = completion.map(|provider| provider.completions(&text, offset, context, window, cx));
        let actions_task =
            actions.as_ref().map(|provider| provider.code_actions(state.clone(), offset..offset, window, cx));
        cx.spawn_in(window, async move |_, cx| {
            if let Some(Ok(Some(hover))) = match hover {
                Some(task) => Some(task.await),
                None => None,
            } {
                eprintln!(
                    "probe hover: {}",
                    serde_json::to_string(&hover.contents).unwrap_or_default().chars().take(160).collect::<String>()
                );
            }
            if let Some(Ok(links)) = match definition {
                Some(task) => Some(task.await),
                None => None,
            } {
                for link in links {
                    eprintln!(
                        "probe definition: {} line {}",
                        link.target_uri.as_str(),
                        link.target_range.start.line + 1
                    );
                }
            }
            if let Some(Ok(answer)) = match completion {
                Some(task) => Some(task.await),
                None => None,
            } {
                let items = match answer {
                    lsp_types::CompletionResponse::Array(items) => items,
                    lsp_types::CompletionResponse::List(list) => list.items,
                };
                let labels: Vec<String> = items.iter().take(6).map(|item| item.label.clone()).collect();
                eprintln!("probe completion: {} items, first {labels:?}", items.len());
            }
            if let Ok(name) = std::env::var("AKYBA_LSP_RENAME") {
                let _ = cx.update(|window, cx| {
                    let _ = editor.update(cx, |editor, cx| {
                        let at = lsp_types::Position::new(line, character);
                        // "?" shows the rename field instead, for screenshots.
                        if name == "?" {
                            editor.start_rename(&path, at, "format", window, cx);
                        } else {
                            editor.rename_symbol(&path, at, &name, window, cx);
                        }
                    });
                });
            }
            if let (Some(provider), Some(Ok(actions))) = (
                actions,
                match actions_task {
                    Some(task) => Some(task.await),
                    None => None,
                },
            ) {
                eprintln!("probe actions: {:?}", actions.iter().map(|action| action.title.clone()).collect::<Vec<_>>());
                if let Some(references) = actions.into_iter().find(|action| action.title == "Find references") {
                    let task =
                        cx.update(|window, cx| provider.perform_code_action(state, references, false, window, cx));
                    if let Ok(task) = task {
                        eprintln!("probe references: {:?}", task.await.map(|()| "shown"));
                    }
                }
            }
        })
        .detach();
    }

    /// Opens `path` in its language's server and gives its editor the server's features.
    fn start_language(
        &mut self,
        path: &Path,
        text: &str,
        state: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<Status> {
        if self.servers.is_none() {
            let (servers, events) = Servers::new();
            self.servers = Some(servers);
            self.server_events = Some(cx.spawn(async move |this, cx| {
                while let Ok(event) = events.recv().await {
                    if this.update(cx, |this, cx| this.server_event(event, cx)).is_err() {
                        break;
                    }
                }
            }));
        }
        let status = self.servers.as_mut()?.open(path, text)?;
        if std::env::var_os("AKYBA_LSP_DEBUG").is_some() {
            let state = match &status {
                Status::Running(_) => "running".to_owned(),
                Status::Missing(spec) => format!("missing {}", spec.name),
                Status::Installing(spec) => format!("installing {}", spec.name),
                Status::Failed(problem) => problem.clone(),
            };
            eprintln!("lsp: {} → {state}", path.display());
        }
        if let Status::Running(document) = &status {
            Provider::attach(document.clone(), path, cx.weak_entity(), state, cx);
        }
        Some(status)
    }

    #[profiling::function]
    fn server_event(&mut self, event: lsp::Event, cx: &mut Context<Self>) {
        if std::env::var_os("AKYBA_LSP_DEBUG").is_some() {
            match &event {
                lsp::Event::Diagnostics { uri, diagnostics } => {
                    eprintln!("lsp: {} problems in {uri}", diagnostics.len());
                }
                lsp::Event::Stopped { name, reason, .. } => {
                    eprintln!("lsp: {name} stopped: {reason:?}");
                }
            }
        }
        match event {
            lsp::Event::Diagnostics { uri, diagnostics } => {
                if let Some(path) = akyba_core::editor::lsp::path(&uri) {
                    if diagnostics.is_empty() {
                        self.problems.remove(&path);
                    } else {
                        self.problems.insert(path, diagnostics.clone());
                    }
                    if let Some(view) = &self.problems_view {
                        let problems = self.problems.clone();
                        view.update(cx, |view, cx| view.set(problems, cx));
                    }
                    cx.notify();
                }
                // Matched ignoring case: on a case-insensitive disk a server may lowercase paths.
                let Some(file) =
                    self.files.iter().find(|file| file.document().is_some_and(|d| d.uri.eq_ignore_ascii_case(&uri)))
                else {
                    return;
                };
                // Least severe first, so where an error and a hint cover the same words, the
                // error's underline is the one drawn on top.
                let mut diagnostics = diagnostics;
                diagnostics.sort_by_key(|diagnostic| {
                    std::cmp::Reverse(diagnostic.severity.unwrap_or(lsp_types::DiagnosticSeverity::ERROR))
                });
                file.state.update(cx, |state, cx| {
                    let text = state.text().clone();
                    if let Some(set) = state.diagnostics_mut() {
                        set.reset(&text);
                        set.extend(diagnostics);
                    }
                    cx.notify();
                });
            }
            lsp::Event::Stopped { name, root, reason } => {
                if let Some(servers) = self.servers.as_mut() {
                    servers.forget(name, &root);
                }
                for file in &mut self.files {
                    if file
                        .document()
                        .is_some_and(|document| document.server.name == name && document.server.root == root)
                    {
                        let problem = reason.as_deref().map_or_else(|| format!("{name} stopped"), first_sentence);
                        file.language = Some(Status::Failed(problem));
                    }
                }
                cx.notify();
            }
        }
    }

    /// Installs the language server the active file is missing, then starts it for every open
    /// file of that language.
    fn install_language(&mut self, cx: &mut Context<Self>) {
        let Some(Status::Missing(spec)) = self.files.get(self.active).and_then(|file| file.language.clone()) else {
            return;
        };
        let missing = |file: &OpenFile| matches!(file.language, Some(Status::Missing(s)) if s.name == spec.name);
        for file in self.files.iter_mut().filter(|file| missing(file)) {
            file.language = Some(Status::Installing(spec));
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_spawn(async move { lsp::install(spec) }).await;
            let _ = this.update(cx, |this, cx| {
                let installing =
                    |file: &OpenFile| matches!(file.language, Some(Status::Installing(s)) if s.name == spec.name);
                for index in 0..this.files.len() {
                    if !installing(&this.files[index]) {
                        continue;
                    }
                    let (path, state) = (this.files[index].path.clone(), this.files[index].state.clone());
                    let language = match &outcome {
                        Ok(()) => this.start_language(&path, &state.read(cx).value(), &state, cx),
                        Err(problem) => Some(Status::Failed(format!("Couldn't install {}: {problem}", spec.name))),
                    };
                    this.files[index].language = language;
                    this.pull_diagnostics(index, Duration::ZERO, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a symbol's new name, in a field in the strip.
    pub fn start_rename(
        &mut self,
        path: &Path,
        position: lsp_types::Position,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.finish_rename(window, cx),
            InputEvent::Blur => {
                this.rename = None;
                cx.notify();
            }
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.rename = Some(Rename { input, path: path.to_owned(), position, _events: events });
        cx.notify();
    }

    /// Renames the symbol everywhere the server finds it.
    fn finish_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        cx.notify();
        let name = rename.input.read(cx).value().trim().to_owned();
        self.rename_symbol(&rename.path, rename.position, &name, window, cx);
    }

    /// Asks the server to rename the symbol at `position` in `path` to `name`, and makes its edit.
    pub fn rename_symbol(
        &mut self,
        path: &Path,
        position: lsp_types::Position,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let document = self.files.iter().find(|file| file.path == path).and_then(OpenFile::document).cloned();
        let Some(document) = document.filter(|_| !name.is_empty()) else { return };
        let mut params = document.at(position.line, position.character);
        params["newName"] = serde_json::json!(name);
        cx.spawn_in(window, async move |this, cx| {
            let answer = document.server.request("textDocument/rename", params).await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(answer) => {
                    if let Ok(Some(edit)) = serde_json::from_value::<Option<lsp_types::WorkspaceEdit>>(answer) {
                        this.apply_workspace_edit(&edit, window, cx);
                    }
                }
                Err(problem) => {
                    this.problem = Some(format!("Couldn't rename: {problem}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Makes a language server's edit: open files change in place (and are saved if they had no
    /// unsaved changes), the rest change on disk.
    pub fn apply_workspace_edit(
        &mut self,
        edit: &lsp_types::WorkspaceEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (path, edits) in lsp::all_edits(edit) {
            if let Some(index) = self.files.iter().position(|file| file.path == path) {
                let clean = !self.files[index].dirty(cx);
                let state = self.files[index].state.clone();
                state.update(cx, |state, cx| state.apply_lsp_edits(&edits, window, cx));
                if clean {
                    let text = state.read(cx).value().to_string();
                    if std::fs::write(&path, &text).is_ok() {
                        if let Some(document) = self.files[index].document() {
                            document.sync(&text);
                            document.saved();
                        }
                        self.files[index].saved = text;
                    }
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let _ = std::fs::write(&path, lsp::apply_to_text(&text, &edits));
            }
        }
        cx.notify();
    }

    /// The rename field, while renaming.
    fn render_rename(&self) -> Option<AnyElement> {
        let rename = self.rename.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_2))
                .child(div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child("Rename to"))
                .child(div().w(px(200.)).child(crate::chrome::input(&rename.input)))
                .into_any_element(),
        )
    }

    /// Shows every error and warning the servers report.
    pub fn show_problems(&mut self, cx: &mut Context<Self>) {
        let problems = self.problems.clone();
        if let Some(view) = &self.problems_view {
            view.update(cx, |view, cx| view.set(problems, cx));
        } else {
            let editor = cx.weak_entity();
            self.problems_view = Some(cx.new(|_| ProblemsView::new(problems, editor)));
        }
        self.front = Front::Problems;
        cx.notify();
    }

    /// The count of errors and warnings, in the strip; clicking lists them.
    fn render_problems_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (errors, warnings) = problems_view::counts(&self.problems);
        if errors + warnings == 0 {
            return None;
        }
        let count = |severity, count: usize| {
            let (icon, colour) = problems_view::mark(severity);
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_1))
                .child(chrome::icon(icon, icon::SM, theme::color(colour)))
                .child(count.to_string())
        };
        Some(
            chrome::track_item("problems-button", false)
                .px(len(space::SPACE_2))
                .text_scale(text::META)
                .children((errors > 0).then(|| count(lsp_types::DiagnosticSeverity::ERROR, errors)))
                .children((warnings > 0).then(|| count(lsp_types::DiagnosticSeverity::WARNING, warnings)))
                .tooltip(chrome::tip("Errors and warnings the language servers found"))
                .on_click(cx.listener(|this, _, _, cx| this.show_problems(cx)))
                .into_any_element(),
        )
    }

    fn render_problems_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.problems_view.as_ref()?;
        let in_front = self.front == Front::Problems;
        Some(
            chrome::tab("problems-tab", in_front)
                .group("problems-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("circle-x", icon::SM, theme::color(color::INK_MUTED)))
                .child("Problems")
                .child(
                    div()
                        .id("problems-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("problems-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.problems_view = None;
                            this.front = Front::File;
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::Problems;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// Shows where a symbol is used.
    pub fn show_references(&mut self, from: &Path, locations: Vec<lsp_types::Location>, cx: &mut Context<Self>) {
        let editor = cx.weak_entity();
        let from = from.to_owned();
        match &self.references {
            Some(references) => references.update(cx, |view, cx| view.set(&from, locations, cx)),
            None => self.references = Some(cx.new(|cx| ReferencesView::new(&from, locations, editor, cx))),
        }
        self.front = Front::References;
        cx.notify();
    }

    /// The active file's language server, when it needs a word: missing, installing, or stopped.
    fn render_language_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.files.get(self.active).filter(|_| self.front == Front::File)?;
        let note = |text: String, colour| {
            div().px(len(space::SPACE_2)).text_scale(text::META).text_color(theme::color(colour)).child(text)
        };
        let notice = match file.language.as_ref()? {
            Status::Running(_) => return None,
            Status::Missing(spec) if !spec.npm.is_empty() => div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_1))
                .child(note(format!("No {} language server", spec.name), color::INK_FAINT))
                .child(
                    chrome::button("install-language", "Install", false)
                        .tooltip(crate::chrome::tip_saying("Installs it with npm into Akyba's own folder"))
                        .on_click(cx.listener(|this, _, _, cx| this.install_language(cx))),
                ),
            Status::Missing(spec) => {
                note(format!("Install {} for completions and errors", spec.servers[0].0), color::INK_FAINT)
            }
            Status::Installing(spec) => {
                note(format!("Installing the {} language server…", spec.name), color::INK_FAINT)
            }
            Status::Failed(problem) => note(problem.clone(), color::INK_MUTED),
        };
        Some(notice.into_any_element())
    }

    /// Shows another Mac's files and changes (Machines): what it opens and reviews is read there.
    pub fn link_to(&mut self, machine: u64, root: &str) {
        self.linked_root = Some((machine, root.to_owned()));
    }

    /// Opens a file of another Mac's (Machines), as it came through the link, or takes a new copy of
    /// one already open: as a change on disk would, it replaces the text unless there are unsaved
    /// changes, and then asks. Its language server is that Mac's, so none runs here.
    #[expect(clippy::too_many_arguments, reason = "where the file lives, and what came")]
    pub fn open_linked(
        &mut self,
        machine: u64,
        root: &str,
        relative: &str,
        text: String,
        version: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = PathBuf::from(root).join(relative);
        if let Some(index) = self.files.iter().position(|file| file.path == path) {
            let file = &mut self.files[index];
            let reloading = file.linked.as_ref().is_some_and(|linked| linked.reloading);
            if let Some(linked) = file.linked.as_mut() {
                linked.version = version;
                linked.reloading = false;
            }
            if text != file.saved {
                if reloading || file.state.read(cx).value().as_ref() == file.saved {
                    file.state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                    file.saved = text;
                    file.changed_on_disk = false;
                } else {
                    file.changed_on_disk = true;
                }
            }
            cx.notify();
            return;
        }
        self.problem = None;
        self.front = Front::File;
        let language = language_for(&path);
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).language(language).searchable(true);
            let settings = cx.try_global::<crate::settings::EditorSettings>().cloned().unwrap_or_default();
            apply_settings(&mut state, &settings, window, cx);
            state.set_value(text.clone(), window, cx);
            state
        });
        let changes = cx.subscribe(&state, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.files.push(OpenFile {
            path,
            state,
            saved: text,
            changed_on_disk: false,
            language: None,
            pull: None,
            image: false,
            picture: Picture::default(),
            linked: Some(LinkedFile {
                machine,
                root: root.to_owned(),
                relative: relative.to_owned(),
                version,
                saving: None,
                reloading: false,
            }),
            _changes: changes,
        });
        self.active = self.files.len() - 1;
        cx.notify();
    }

    /// The other Mac saved a file: what was sent is what's saved now, or the formatter's text.
    pub fn written_linked(
        &mut self,
        root: &str,
        relative: &str,
        version: String,
        formatted: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = PathBuf::from(root).join(relative);
        let Some(file) = self.files.iter_mut().find(|file| file.path == path) else { return };
        let Some(linked) = file.linked.as_mut() else { return };
        linked.version = version;
        let sent = linked.saving.take();
        match formatted {
            Some(text) => {
                file.state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                file.saved = text;
            }
            None => {
                if let Some(sent) = sent {
                    file.saved = sent;
                }
            }
        }
        file.changed_on_disk = false;
        self.problem = None;
        cx.notify();
    }

    /// Another Mac's git state: an open review picks its changes from it and shows what was asked.
    pub fn linked_git(&mut self, state: &akyba_core::phone::repo_files::GitState, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some((comments, _)) = &review.comments else { return };
        let patch = match review.scope {
            Some(Scope::Branch) => state.branch_patch.as_deref(),
            _ => Some(state.patch.as_str()),
        };
        if let Some(patch) = patch {
            comments.update(cx, |comments, cx| comments.take_linked(patch, &state.asked, cx));
        }
    }

    /// Something asked of another Mac failed: a save or a change of a review waiting on it shows why.
    pub fn linked_failed(&mut self, message: &str, cx: &mut Context<Self>) {
        if let Some((comments, _)) = self.review.as_ref().and_then(|review| review.comments.as_ref()) {
            comments.update(cx, |comments, cx| comments.linked_failed(message, cx));
        }
        let waiting =
            self.files.iter_mut().filter_map(|file| file.linked.as_mut()).any(|linked| linked.saving.take().is_some());
        if waiting {
            self.problem = Some(message.to_owned());
            cx.notify();
        }
    }

    /// Files changed on disk: an open copy without unsaved changes reloads; one with them asks.
    /// Another Mac's open files among them are read again through the link.
    #[profiling::function]
    pub fn files_changed(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        for file in &self.files {
            if let Some(linked) = file.linked.as_ref().filter(|_| paths.contains(&file.path)) {
                let ask = akyba_core::phone::protocol::FromPhone::ReadFile {
                    root: linked.root.clone(),
                    path: linked.relative.clone(),
                };
                crate::machines::tell(linked.machine, &ask, cx);
            }
        }
        for file in &mut self.files {
            if file.linked.is_some() {
                continue;
            }
            // A picture is drawn from disk, so it's always the newest.
            if file.image || !paths.contains(&file.path) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file.path) else { continue };
            if text == file.saved {
                continue;
            }
            if file.state.read(cx).value().as_ref() == file.saved {
                file.state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                file.saved = text;
            } else {
                file.changed_on_disk = true;
            }
        }
        cx.notify();
    }

    /// Takes the disk's version of the active file, dropping the unsaved changes.
    fn reload_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.files.get_mut(self.active) else { return };
        if let Some(linked) = file.linked.as_mut() {
            linked.reloading = true;
            let ask = akyba_core::phone::protocol::FromPhone::ReadFile {
                root: linked.root.clone(),
                path: linked.relative.clone(),
            };
            crate::machines::tell(linked.machine, &ask, cx);
            return;
        }
        if let Ok(text) = std::fs::read_to_string(&file.path) {
            file.state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
            file.saved = text;
        }
        file.changed_on_disk = false;
        cx.notify();
    }

    /// Keeps the unsaved changes; saving will replace what is on disk.
    fn keep_active(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get_mut(self.active) {
            file.changed_on_disk = false;
        }
        cx.notify();
    }

    /// The question when the active file changed on disk under unsaved changes.
    fn render_disk_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self.files.get(self.active).filter(|file| file.changed_on_disk && self.front == Front::File)?;
        Some(
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_1))
                .child(
                    div()
                        .px(len(space::SPACE_2))
                        .text_scale(text::META)
                        .text_color(theme::color(color::AMBER_TEXT))
                        .child(format!("{} changed on disk", file.name())),
                )
                .child(
                    chrome::button("disk-reload", "Reload", false)
                        .on_click(cx.listener(|this, _, window, cx| this.reload_active(window, cx))),
                )
                .child(
                    chrome::button("disk-keep", "Keep mine", false)
                        .on_click(cx.listener(|this, _, _, cx| this.keep_active(cx))),
                )
                .into_any_element(),
        )
    }

    /// Shows the changes in `repo` as a review, scrolled to `path`, which takes comments for the agent
    /// working there.
    pub fn review(&mut self, files: Vec<DiffFile>, scope: Scope, path: &str, repo: &Path, cx: &mut Context<Self>) {
        let label = match scope {
            Scope::Uncommitted => "Uncommitted changes".to_owned(),
            Scope::Branch => "Branch changes".to_owned(),
        };
        self.show_review(files, Some(scope), label, path, cx);
        // The branch and what it's measured against, for the header, read off the main thread.
        let at = repo.to_owned();
        cx.spawn(async move |this, cx| {
            let (branch, base) = cx
                .background_spawn(async move {
                    let base =
                        (scope == Scope::Branch).then(|| akyba_core::git::worktrees::default_branch(&at)).flatten();
                    (git::branch(&at), base)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(review) = &mut this.review {
                    (review.branch, review.base) = (branch, base);
                    cx.notify();
                }
            });
        })
        .detach();
        let Some(review) = &mut self.review else { return };
        let same = review.comments.as_ref().is_some_and(|(comments, _)| comments.read(cx).is_for(repo, scope));
        if !same {
            let linked = self.linked_root.clone();
            let comments = cx.new(|_| {
                let comments = ReviewComments::new(repo.to_owned(), scope);
                match linked {
                    Some((machine, root)) => comments.linked(machine, root),
                    None => comments,
                }
            });
            let sent = cx.subscribe(&comments, |_, _, event: &SendToAgent, cx| {
                cx.emit(SendToAgent { repo: event.repo.clone(), message: event.message.clone() });
            });
            let touched = cx.subscribe(&comments, |this, _, event: &Touched, cx| {
                this.reread_review(&event.repo, cx);
                cx.emit(Touched { repo: event.repo.clone() });
            });
            review.comments = Some((comments, [sent, touched]));
        }
        if let Some((comments, _)) = &review.comments {
            comments.update(cx, |comments, cx| {
                comments.read_prompts(cx);
                comments.read_staged(cx);
            });
        }
    }

    fn show_review(
        &mut self,
        files: Vec<DiffFile>,
        scope: Option<Scope>,
        label: String,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let state = if let Some(review) = &mut self.review {
            // The same changes, at another file: what was unfolded stays so.
            let same = scope.is_some() && review.scope == scope;
            review.scope = scope;
            review.label = label;
            if same {
                review.take(files, cx);
            } else {
                review.state.update(cx, |state, cx| state.set_files(files, cx));
            }
            review.state.clone()
        } else {
            let state = cx.new(|cx| DiffState::new(files, cx));
            let redraw = cx.observe(&state, |_, _, cx| cx.notify());
            self.review = Some(Review {
                state: state.clone(),
                scope,
                label,
                branch: None,
                base: None,
                menu: false,
                file: 0,
                hovered: None,
                _redraw: redraw,
                comments: None,
            });
            state
        };
        state.update(cx, |state, cx| state.scroll_to_file(path, cx));
        self.front = Front::Review;
        cx.notify();
    }

    pub fn maximized(&self) -> bool {
        self.maximized
    }

    /// Makes the panel take the grid's room (for spikes and screenshots).
    pub fn maximize(&mut self, cx: &mut Context<Self>) {
        self.maximized = true;
        cx.notify();
    }

    /// Opens the Database tab for `repo`, reading its schema afresh.
    /// Opens the Preview tab on a pane's servers, or points the open one at them.
    pub fn show_preview(
        &mut self,
        servers: Vec<akyba_core::machines::servers::Server>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.preview {
            Some(preview) => preview.update(cx, |preview, cx| preview.set_servers(servers, cx)),
            None => self.preview = Some(cx.new(|cx| PreviewView::new(servers, window, cx))),
        }
        self.front = Front::Preview;
        cx.notify();
    }

    fn render_preview_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.preview.as_ref()?;
        let in_front = self.front == Front::Preview;
        Some(
            chrome::tab("preview-tab", in_front)
                .group("preview-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("globe", icon::SM, theme::color(color::INK_MUTED)))
                .child("Preview")
                .child(
                    div()
                        .id("preview-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("preview-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            // Closing it stops it drawing the page again.
                            this.preview = None;
                            this.front = if this.review.is_some() { Front::Review } else { Front::File };
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::Preview;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    pub fn show_schema(&mut self, repo: &Path, cx: &mut Context<Self>) {
        match &self.schema {
            Some(schema) if schema.read(cx).repo() == repo => schema.update(cx, SchemaView::reload),
            _ => self.schema = Some(cx.new(|cx| SchemaView::new(repo, cx))),
        }
        self.front = Front::Schema;
        cx.notify();
    }

    /// Opens the Lineage tab for the dbt project in `project`, reading it afresh, focused on the
    /// model in front in the editor if there is one.
    pub fn show_lineage(&mut self, project: &Path, cx: &mut Context<Self>) {
        match &self.lineage {
            Some(lineage) if lineage.read(cx).project() == project => lineage.update(cx, LineageView::reload),
            _ => {
                let editor = cx.weak_entity();
                self.lineage = Some(cx.new(|cx| LineageView::new(project, editor, cx)));
            }
        }
        if let (Some(lineage), Some(file)) = (&self.lineage, self.files.get(self.active).map(|file| file.path.clone()))
        {
            lineage.update(cx, |lineage, cx| lineage.focus_file(&file, cx));
        }
        self.front = Front::Lineage;
        cx.notify();
    }

    /// Opens the History tab for `repo`, reading it afresh.
    pub fn show_history(&mut self, repo: &Path, cx: &mut Context<Self>) {
        match &self.history {
            Some(history) if history.read(cx).repo() == repo => history.update(cx, HistoryView::reload),
            _ => {
                let history = cx.new(|cx| HistoryView::new(repo, cx));
                self.history_events = Some(cx.subscribe(&history, |_, history, event: &HistoryEvent, cx| {
                    let HistoryEvent::Open { hash } = event;
                    let (repo, hash) = (history.read(cx).repo().to_owned(), hash.clone());
                    cx.spawn(async move |this, cx| {
                        let files = cx
                            .background_spawn({
                                let hash = hash.clone();
                                async move { DiffFile::parse(&git::commit_patch(&repo, &hash)).unwrap_or_default() }
                            })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            let path = files.first().map(|file| file.path().to_string()).unwrap_or_default();
                            let label = format!("Commit {}", &hash[..hash.len().min(7)]);
                            this.show_review(files, None, label, &path, cx);
                        });
                    })
                    .detach();
                }));
                self.history = Some(history);
            }
        }
        self.front = Front::History;
        cx.notify();
    }

    /// Reads the review's changes again, after Akyba itself changed files under it.
    fn reread_review(&mut self, repo: &Path, cx: &mut Context<Self>) {
        let Some(scope) = self.review.as_ref().and_then(|review| review.scope) else { return };
        let repo = repo.to_owned();
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_spawn({
                    let scope = scope;
                    async move { DiffFile::parse(&git::patch(&repo, scope)).unwrap_or_default() }
                })
                .await;
            let _ = this.update(cx, |this, cx| this.refresh_review(files, scope, cx));
        })
        .detach();
    }

    /// Keeps an open review current while agents keep working, without moving what's being read.
    pub fn refresh_review(&mut self, files: Vec<DiffFile>, scope: Scope, cx: &mut Context<Self>) {
        if let Some(review) = self.review.as_mut().filter(|review| review.scope == Some(scope)) {
            review.take(files, cx);
            // An agent at work: what it was asked may have grown too.
            if let Some((comments, _)) = &review.comments {
                comments.update(cx, |comments, cx| {
                    comments.read_prompts(cx);
                    comments.read_staged(cx);
                });
            }
        }
    }

    /// Writes the active file to disk and, if `format` is on, runs the project's formatter on it.
    /// The formatted text comes back through the file watcher, like any change on disk.
    pub fn save(&mut self, root: &Path, format: bool, cx: &mut Context<Self>) {
        if self.front == Front::File {
            self.save_at(self.active, root, format, cx);
        }
    }

    /// Saves `file` as `save` does, whether or not it's in front; `saving` says how that went.
    pub fn save_file(&mut self, file: EntityId, root: &Path, format: bool, cx: &mut Context<Self>) {
        if let Some(index) = self.position(file) {
            self.save_at(index, root, format, cx);
        }
    }

    /// How the last save of `file` went. One that's closed has nothing left to save.
    pub fn saving(&self, file: EntityId, cx: &gpui_kit::App) -> Saving {
        let Some(file) = self.position(file).map(|index| &self.files[index]) else { return Saving::Done };
        if file.linked.as_ref().is_some_and(|linked| linked.saving.is_some()) {
            Saving::Waiting
        } else if file.dirty(cx) {
            Saving::Failed(self.problem.clone().unwrap_or_else(|| format!("Couldn't save {}.", file.name())))
        } else {
            Saving::Done
        }
    }

    /// The open files with unsaved changes, and their names.
    pub fn unsaved(&self, cx: &gpui_kit::App) -> Vec<(EntityId, String)> {
        let unsaved = self.files.iter().filter(|file| file.dirty(cx));
        unsaved.map(|file| (file.state.entity_id(), file.name())).collect()
    }

    /// The file being typed in, when one has the keyboard (its find field counts).
    pub fn typed_in(&self, window: &Window, cx: &gpui_kit::App) -> Option<EntityId> {
        let file = self.files.get(self.active).filter(|_| self.front == Front::File)?;
        let focus = gpui_kit::Focusable::focus_handle(file.state.read(cx), cx);
        focus.contains_focused(window, cx).then(|| file.state.entity_id())
    }

    /// Takes the files with unsaved changes out of this panel, for another to `adopt`.
    pub fn take_unsaved(&mut self, cx: &mut Context<Self>) -> Vec<(PathBuf, Entity<EditorState>, String)> {
        let files = std::mem::take(&mut self.files);
        let (unsaved, kept) = files.into_iter().partition(|file| file.dirty(cx));
        self.files = kept;
        self.active = 0;
        cx.notify();
        let unsaved: Vec<OpenFile> = unsaved;
        unsaved.into_iter().map(|file| (file.path, file.state, file.saved)).collect()
    }

    /// Opens files another panel had, their unsaved changes with them, behind the one in front. One
    /// open here already stays as it is, beside it, unless it has nothing unsaved.
    pub fn adopt(&mut self, files: Vec<(PathBuf, Entity<EditorState>, String)>, cx: &mut Context<Self>) {
        for (path, state, saved) in files {
            let text = state.read(cx).value().to_string();
            let language = self.start_language(&path, &text, &state, cx);
            let changes = Self::follow_typing(&state, cx);
            let here = self.files.iter().position(|file| file.path == path && !file.dirty(cx));
            let file = OpenFile {
                path,
                state,
                saved,
                changed_on_disk: false,
                language,
                pull: None,
                image: false,
                picture: Picture::default(),
                linked: None,
                _changes: changes,
            };
            match here {
                Some(index) => self.files[index] = file,
                None => self.files.push(file),
            }
        }
        cx.notify();
    }

    fn position(&self, file: EntityId) -> Option<usize> {
        self.files.iter().position(|open| open.state.entity_id() == file)
    }

    fn save_at(&mut self, index: usize, root: &Path, format: bool, cx: &mut Context<Self>) {
        // A picture is never written: its text is empty.
        let Some(file) = self.files.get_mut(index).filter(|file| !file.image) else { return };
        let text = file.state.read(cx).value().to_string();
        // Another Mac's file is saved there, unless it changed there since it was read; its
        // formatter runs there too.
        if let Some(linked) = file.linked.as_mut() {
            let ask = akyba_core::phone::protocol::FromPhone::WriteFile {
                root: linked.root.clone(),
                path: linked.relative.clone(),
                text: text.clone(),
                version: Some(linked.version.clone()),
                format,
            };
            linked.saving = Some(text);
            crate::machines::tell(linked.machine, &ask, cx);
            return;
        }
        let mut server = None;
        match std::fs::write(&file.path, &text) {
            Ok(()) => {
                server = file.document().map(|document| {
                    document.sync(&text);
                    document.saved();
                    document.server.clone()
                });
                file.saved = text;
                file.changed_on_disk = false;
                self.problem = None;
                if let Some(formatter) = format.then(|| format::formatter_for(&file.path, root)).flatten() {
                    Self::run_formatter(formatter, cx);
                }
            }
            Err(error) => {
                self.problem =
                    Some(format!("Couldn't save {}: {}.", file.name(), akyba_core::files::unsaved::reason(&error)));
            }
        }
        // A save can fix or break the files that use this one.
        let ours = |file: &OpenFile| {
            file.document().is_some_and(|document| server.as_ref().is_some_and(|s| Arc::ptr_eq(s, &document.server)))
        };
        let indices: Vec<usize> = (0..self.files.len()).filter(|&index| ours(&self.files[index])).collect();
        for index in indices {
            self.pull_diagnostics(index, Duration::from_millis(200), cx);
        }
        cx.notify();
    }

    /// Runs a formatter off the main thread; a failure shows in the strip with its first line.
    fn run_formatter(formatter: format::Formatter, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let name = formatter.name;
            let outcome = cx
                .background_spawn(async move {
                    let mut command = std::process::Command::new(&formatter.program);
                    command.args(&formatter.args).current_dir(&formatter.dir);
                    // Started from Finder, Akyba's own PATH lacks node and rustfmt; the login
                    // shell's has them.
                    if let Some(path) = crate::known_login_path() {
                        command.env("PATH", path);
                    }
                    command.output()
                })
                .await;
            let problem = match outcome {
                Ok(output) if output.status.success() => None,
                Ok(output) => {
                    let errors = String::from_utf8_lossy(&output.stderr);
                    let first =
                        errors.lines().find(|line| !line.trim().is_empty()).unwrap_or("it exited with an error");
                    Some(format!("{name}: {}", first.trim()))
                }
                Err(error) => Some(format!("{name} could not run: {error}")),
            };
            if problem.is_some() {
                let _ = this.update(cx, |this, cx| {
                    this.problem = problem;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Closes `files`, whatever they hold: who asks has asked about unsaved changes. When the one
    /// typed in is among them, the keyboard goes to the file that shows in its place.
    pub fn close(&mut self, files: &[EntityId], window: &mut Window, cx: &mut Context<Self>) {
        let mut closed: Vec<usize> = files.iter().filter_map(|&file| self.position(file)).collect();
        if closed.is_empty() {
            return;
        }
        closed.sort_unstable();
        closed.dedup();
        let typed_in = self.typed_in(window, cx).is_some_and(|file| files.contains(&file));
        let front = tabs::front_after(self.active, &closed, self.files.len());
        for &place in closed.iter().rev() {
            self.files.remove(place);
        }
        self.active = front.unwrap_or(0);
        if self.tab_menu.is_some_and(|(file, _)| files.contains(&file)) {
            self.tab_menu = None;
        }
        if typed_in && let Some(next) = self.files.get(self.active) {
            next.state.update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    /// The files `close` closes when it's asked on `on`'s tab (its right-click menu), or on the
    /// file in front's (a shortcut, the menu bar, the palette).
    pub fn to_close(&self, close: Close, on: Option<EntityId>, cx: &gpui_kit::App) -> Vec<EntityId> {
        // A tab gone meanwhile is nowhere: only the ways that need no tab still close anything.
        let at = on.map_or(Some(self.active), |file| self.position(file)).unwrap_or(usize::MAX);
        let unsaved: Vec<bool> = self.files.iter().map(|file| file.dirty(cx)).collect();
        tabs::closed(close, at, &unsaved).into_iter().map(|place| self.files[place].state.entity_id()).collect()
    }

    /// The right-click menu of a file's tab: every way to close, those with nothing to close off.
    fn render_tab_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (file, position) = self.tab_menu?;
        let (mut items, mut off) = (Vec::new(), Vec::new());
        for (close, words, action) in close_lines() {
            // Three groups: this tab, the tabs beside it, and all of them.
            if matches!(close, Close::Others | Close::Saved) {
                items.push(None);
            }
            if self.to_close(close, Some(file), cx).is_empty() {
                off.push(items.len());
            }
            items.push(Some(("", words, action)));
        }
        let editor = cx.weak_entity();
        let pick = move |action: Box<dyn gpui_kit::Action>, _: &mut Window, cx: &mut gpui_kit::App| {
            let _ = editor.update(cx, |this, cx| this.pick_from_tab_menu(action.as_ref(), cx));
        };
        let editor = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = editor.update(cx, |this, cx| {
                this.tab_menu = None;
                cx.notify();
            });
        };
        Some(crate::shell::menu::render_at_off("tab-menu", items, &off, position, pick, dismiss, cx))
    }

    /// Closes what the line picked from a tab's menu closes, through the workspace, which asks
    /// about unsaved changes first.
    fn pick_from_tab_menu(&mut self, action: &dyn gpui_kit::Action, cx: &mut Context<Self>) {
        let Some((file, _)) = self.tab_menu.take() else { return };
        let close = close_lines().into_iter().find(|(_, _, line)| line.partial_eq(action)).map(|(close, ..)| close);
        if let Some(close) = close {
            let files = self.to_close(close, Some(file), cx);
            if !files.is_empty() {
                cx.emit(CloseFiles(files));
            }
        }
        cx.notify();
    }

    /// Opens the right-click menu of the file tab at `place`, at `position` (spikes:
    /// `AKYBA_TAB_MENU`).
    pub fn open_tab_menu(&mut self, place: usize, position: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get(place) {
            self.tab_menu = Some((file.state.entity_id(), position));
            cx.notify();
        }
    }

    /// Adds a line at the top of every open file, so each has unsaved changes (spikes:
    /// `AKYBA_EDIT_FILES`).
    pub fn edit_every_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for file in &self.files {
            file.state.update(cx, |state, cx| {
                let text = format!("// edited\n{}", state.value());
                state.set_value(text, window, cx);
            });
        }
        cx.notify();
    }

    fn render_review_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let review = self.review.as_ref()?;
        let label = review.label.clone();
        let in_front = self.front == Front::Review;
        Some(
            chrome::tab("review-tab", in_front)
                .group("review-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("git-compare", icon::SM, theme::color(color::INK_MUTED)))
                .child(label)
                .child(
                    div()
                        .id("review-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("review-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.review = None;
                            this.front = Front::File;
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::Review;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_schema_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.schema.as_ref()?;
        let in_front = self.front == Front::Schema;
        Some(
            chrome::tab("schema-tab", in_front)
                .group("schema-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("database", icon::SM, theme::color(color::INK_MUTED)))
                .child("Database")
                .child(
                    div()
                        .id("schema-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("schema-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.schema = None;
                            this.front = if this.review.is_some() { Front::Review } else { Front::File };
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::Schema;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_lineage_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.lineage.as_ref()?;
        let in_front = self.front == Front::Lineage;
        Some(
            chrome::tab("lineage-tab", in_front)
                .group("lineage-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("workflow", icon::SM, theme::color(color::INK_MUTED)))
                .child("Lineage")
                .child(
                    div()
                        .id("lineage-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("lineage-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lineage = None;
                            this.front = if this.review.is_some() { Front::Review } else { Front::File };
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::Lineage;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_references_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.references.as_ref()?;
        let in_front = self.front == Front::References;
        Some(
            chrome::tab("references-tab", in_front)
                .group("references-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("search", icon::SM, theme::color(color::INK_MUTED)))
                .child("References")
                .child(
                    div()
                        .id("references-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| {
                            slot.invisible().group_hover("references-tab", gpui_kit::Styled::visible)
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.references = None;
                            this.front = Front::File;
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::References;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_history_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.history.as_ref()?;
        let in_front = self.front == Front::History;
        Some(
            chrome::tab("history-tab", in_front)
                .group("history-tab")
                .pl(len(space::SPACE_3))
                .pr(len(space::SPACE_1))
                .child(chrome::icon("git-branch", icon::SM, theme::color(color::INK_MUTED)))
                .child("History")
                .child(
                    div()
                        .id("history-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(akyba_design::size::CONTROL_SMALL))
                        .rounded(theme::corner(radius::RADIUS_XS))
                        .hover(|s| s.bg(theme::fill_control()))
                        .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                        .tooltip(chrome::tip("Close"))
                        .when(!in_front, |slot| slot.invisible().group_hover("history-tab", gpui_kit::Styled::visible))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.history = None;
                            this.history_events = None;
                            this.front = if this.review.is_some() { Front::Review } else { Front::File };
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.front = Front::History;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_tab(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let file = &self.files[index];
        let selected = index == self.active && self.front == Front::File;
        let (dirty, id) = (file.dirty(cx), file.state.entity_id());
        chrome::tab(("editor-tab", index), selected)
            .group("editor-tab")
            .pl(len(space::SPACE_3))
            .pr(len(space::SPACE_1))
            .child(chrome::icon("file", icon::SM, theme::color(color::INK_MUTED)))
            .child(file.name())
            .child(
                div()
                    .id(("editor-close", index))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(akyba_design::size::CONTROL_SMALL))
                    .rounded(theme::corner(radius::RADIUS_XS))
                    .hover(|s| s.bg(theme::fill_control()))
                    .map(|slot| {
                        let close = chrome::icon("x", icon::XS, theme::color(color::INK_MUTED));
                        // An unsaved file shows a dot where its close button is, until the pointer is
                        // on the tab.
                        if dirty {
                            slot.child(
                                div()
                                    .size(px(akyba_design::size::DOT))
                                    .map(crate::chrome::pill)
                                    .bg(theme::color(color::INK))
                                    .group_hover("editor-tab", gpui_kit::Styled::invisible),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("editor-tab", gpui_kit::Styled::visible)
                                    .child(close),
                            )
                        } else {
                            slot.child(close).when(!selected, |slot| {
                                slot.invisible().group_hover("editor-tab", gpui_kit::Styled::visible)
                            })
                        }
                    })
                    .tooltip(chrome::tip("Close"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(CloseFiles(vec![id])))),
            )
            // A middle click closes the tab, as in browsers and editors.
            .on_mouse_down(MouseButton::Middle, cx.listener(move |_, _, _, cx| cx.emit(CloseFiles(vec![id]))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.tab_menu = Some((id, event.position));
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active = index;
                this.front = Front::File;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// Gives a file's editor the user's editor settings.
fn apply_settings(
    state: &mut EditorState,
    settings: &crate::settings::EditorSettings,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    state.set_soft_wrap(settings.soft_wrap, window, cx);
    state.set_line_number(settings.line_numbers, window, cx);
    state.set_indent_guides(settings.indent_guides, window, cx);
    state.set_show_whitespaces(settings.show_whitespace, window, cx);
    state.set_tab_size(
        gpui_kit::component::input::TabSize { tab_size: usize::from(settings.tab_size), hard_tabs: false },
        cx,
    );
}

impl EventEmitter<SendToAgent> for EditorView {}
impl EventEmitter<Touched> for EditorView {}
impl EventEmitter<CloseFiles> for EditorView {}

impl EditorView {
    /// Clicks line `line` of the review's first file, or presses one of the picked change's buttons:
    /// for spikes (`AKYBA_REVIEW_PICK`, `AKYBA_REVIEW_ACT`).
    pub fn pick_in_review(&mut self, line: Option<usize>, press: Option<&str>, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some((comments, _)) = &review.comments else { return };
        let Some(path) = review.state.read(cx).files().first().map(|file| file.path().clone()) else { return };
        comments.update(cx, |comments, cx| {
            if let Some(line) = line {
                comments.pick(
                    &gpui_kit::component::diff::DiffLinePosition::new(
                        path,
                        gpui_kit::component::diff::DiffSide::Modified,
                        line,
                    ),
                    cx,
                );
            }
            if let Some(name) = press {
                comments.press(name, cx);
            }
        });
    }

    /// Comments on line `line` of the review's first file, then sends the comments when `send`: for
    /// spikes (`AKYBA_REVIEW_COMMENT`, `AKYBA_REVIEW_SEND`).
    pub fn comment_on_review(&mut self, line: usize, text: &str, send: bool, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some((comments, _)) = &review.comments else { return };
        let Some(path) = review.state.read(cx).files().first().map(|file| file.path().clone()) else { return };
        let range = gpui_kit::component::diff::DiffLineRange::new(
            path,
            gpui_kit::component::diff::DiffSide::Modified,
            line,
            line,
        );
        comments.update(cx, |comments, cx| {
            comments.comment(range, text, cx);
            if send {
                comments.send(cx);
            }
        });
    }
}

gpui_kit::actions!(
    review,
    [
        /// Unified or side by side.
        ToggleDiffLayout,
        /// Folds every file, or unfolds them all when they're folded.
        FoldAllFiles,
        /// The editor panel takes the window, or gives it back.
        FillWindow,
        NextChange,
        PreviousChange,
        NextFile,
        PreviousFile,
        /// Opens a comment for the agent on the line under the pointer.
        CommentOnLine,
        CloseReview
    ]
);

/// A review's keys: while the diff has the keyboard, bound after its own so its arrows step
/// through the changes and files instead of scrolling.
pub fn bind_keys(cx: &mut gpui_kit::App) {
    use gpui_kit::KeyBinding;
    cx.bind_keys([
        KeyBinding::new("alt-cmd-u", ToggleDiffLayout, Some("Review")),
        KeyBinding::new("alt-cmd-[", FoldAllFiles, Some("Review")),
        KeyBinding::new("shift-cmd-enter", FillWindow, Some("Review")),
        KeyBinding::new("down", NextChange, Some("Review > Diff")),
        KeyBinding::new("up", PreviousChange, Some("Review > Diff")),
        KeyBinding::new("shift-down", NextFile, Some("Review > Diff")),
        KeyBinding::new("shift-up", PreviousFile, Some("Review > Diff")),
        KeyBinding::new("c", CommentOnLine, Some("Review > Diff")),
        KeyBinding::new("escape", CloseReview, Some("Review > Diff")),
    ]);
}

impl EditorView {
    /// The review: one line saying what it is, then the diff, with the comments for the agent when
    /// it takes them.
    fn render_review(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(review) = &self.review else { return div().into_any_element() };
        let comments = review.comments.as_ref().map(|(comments, _)| comments.clone());
        // The header at the top lies over the lines, on the card's own surface.
        let surface = theme::color(color::SURFACE);
        let mut diff = Diff::new(&review.state).size_full().pinned_header_background(surface).render_header({
            let comments = comments.clone();
            let editor = cx.weak_entity();
            move |file, _, cx| render_file_header(file, comments.as_ref(), editor.clone(), cx)
        });
        if let Some(comments) = &comments {
            let annotations = comments.read(cx).annotations();
            let (on_add, on_render, on_revert) = (comments.clone(), comments.clone(), comments.clone());
            let editor = cx.weak_entity();
            diff = diff
                .on_add_annotation(move |range, window, cx| {
                    on_add.update(cx, |comments, cx| comments.start(range.clone(), window, cx));
                })
                .on_line_hover(move |position, _, cx| {
                    let _ = editor.update(cx, |this, _| {
                        if let Some(review) = &mut this.review {
                            review.hovered = position.cloned();
                        }
                    });
                })
                .render_hunk_suffix(move |file, _, label, _, cx| {
                    on_revert.update(cx, |_, cx| ReviewComments::render_revert(file.path(), label, cx))
                })
                .annotations(annotations)
                .render_annotation(move |annotation, _, cx| {
                    on_render.update(cx, |comments, cx| comments.render_annotation(annotation, cx))
                });
        }
        div()
            .id("review")
            .key_context("Review")
            .flex()
            .flex_col()
            .size_full()
            .on_action(cx.listener(|this, _: &ToggleDiffLayout, _, cx| this.toggle_diff_layout(cx)))
            .on_action(cx.listener(|this, _: &FoldAllFiles, _, cx| this.fold_all_files(cx)))
            .on_action(cx.listener(|this, _: &FillWindow, _, cx| {
                this.maximized = !this.maximized;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NextChange, _, cx| this.step_change(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousChange, _, cx| this.step_change(false, cx)))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step_file(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, _, cx| this.step_file(false, cx)))
            .on_action(cx.listener(|this, _: &CommentOnLine, window, cx| this.comment_on_line(window, cx)))
            .on_action(cx.listener(|this, _: &CloseReview, _, cx| {
                this.review = None;
                this.front = Front::File;
                cx.notify();
            }))
            .child(Self::render_review_header(review, comments.as_ref(), cx))
            .child(div().flex_1().min_h_0().child(diff))
            .into_any_element()
    }

    /// What the review is, where it's from and how big, on one line; sending the comments and the
    /// review's ⋯ at its end.
    fn render_review_header(
        review: &Review,
        comments: Option<&Entity<ReviewComments>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = review.state.read(cx).files();
        let (count, added, removed) = files.iter().fold((0, 0, 0), |(count, added, removed), file| {
            (count + 1, added + file.additions(), removed + file.deletions())
        });
        let place = match (&review.branch, &review.base) {
            (Some(branch), Some(base)) => Some(format!("{branch} → {base}")),
            (Some(branch), None) => Some(branch.clone()),
            _ => None,
        };
        let waiting = comments.map_or(0, |comments| comments.read(cx).count());
        let notice = comments.and_then(|comments| comments.update(cx, |comments, cx| comments.render_notice(cx)));
        let meta =
            |words: String, ink: gpui_kit::Hsla| div().flex_none().text_scale(text::META).text_color(ink).child(words);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            .h(len(chrome::CONTROL_HEIGHT) + len(space::SPACE_2))
            .pl(len(space::SPACE_3))
            .pr(len(space::SPACE_1))
            .border_b_1()
            .border_color(crate::chrome::line::inside())
            .child(
                // Every word on one baseline: the title, then where it's from and how big.
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(len(space::SPACE_3))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .text_scale(text::LABEL)
                            .font_weight(theme::weight(text::LABEL))
                            .text_color(theme::color(color::INK))
                            .child(review.label.clone()),
                    )
                    .children(place.map(|place| meta(place, theme::color(color::INK_MUTED)).min_w_0().truncate()))
                    .child(meta(
                        if count == 1 { "1 file".to_owned() } else { format!("{count} files") },
                        theme::color(color::INK_FAINT),
                    ))
                    .child(meta(format!("+{added}"), theme::color(color::TERM_GREEN)))
                    .child(meta(format!("−{removed}"), theme::color(color::RED))),
            )
            .children(notice)
            .children(comments.filter(|_| waiting > 0).map(|comments| {
                let comments = comments.clone();
                let words = if waiting == 1 {
                    "Send 1 comment to the agent".to_owned()
                } else {
                    format!("Send {waiting} comments to the agent")
                };
                chrome::button("review-send", words, true)
                    .on_click(move |_, _, cx| comments.update(cx, ReviewComments::send))
            }))
            .child(
                div()
                    .relative()
                    .child(
                        chrome::icon_button("review-menu", "ellipsis", true)
                            .tooltip(chrome::tip("Layout, folding, moving around"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(review) = &mut this.review {
                                    review.menu = !review.menu;
                                }
                                cx.notify();
                            })),
                    )
                    .children(review.menu.then(|| Self::render_review_menu(review, cx))),
            )
            .into_any_element()
    }

    /// The review's ⋯: its layout, then folding and the window, then moving around, each with its keys.
    fn render_review_menu(review: &Review, cx: &mut Context<Self>) -> AnyElement {
        let unified = review.state.read(cx).mode() == DiffMode::Unified;
        let focus = gpui_kit::Focusable::focus_handle(review.state.read(cx), cx);
        let items: Vec<crate::shell::menu::Item> = vec![
            Some((if unified { crate::shell::menu::CHECK } else { "" }, "Unified", Box::new(ToggleDiffLayout))),
            Some((if unified { "" } else { crate::shell::menu::CHECK }, "Side by side", Box::new(ToggleDiffLayout))),
            None,
            // Only the layout picked has a mark; the rest line up with it.
            Some(("", "Fold all files", Box::new(FoldAllFiles))),
            Some(("", "Fill the window", Box::new(FillWindow))),
            None,
            Some(("", "Next change", Box::new(NextChange))),
            Some(("", "Next file", Box::new(NextFile))),
            Some(("", "Comment on the line", Box::new(CommentOnLine))),
            None,
            Some(("", "Close the review", Box::new(CloseReview))),
        ];
        let (picked, dismissed) = (cx.weak_entity(), cx.weak_entity());
        crate::shell::menu::render(
            "review-menu-lines",
            None,
            Vec::new(),
            items,
            move |action, window, cx| {
                let _ = picked.update(cx, |this, cx| {
                    if let Some(review) = &mut this.review {
                        review.menu = false;
                    }
                    cx.notify();
                });
                // From the diff, so the review's handlers get it.
                window.focus(&focus, cx);
                window.dispatch_action(action, cx);
            },
            move |_, cx| {
                let _ = dismissed.update(cx, |this, cx| {
                    if let Some(review) = &mut this.review {
                        review.menu = false;
                    }
                    cx.notify();
                });
            },
            cx,
        )
    }

    fn toggle_diff_layout(&mut self, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        review.state.update(cx, |state, cx| {
            let mode = if state.mode() == DiffMode::Unified { DiffMode::Split } else { DiffMode::Unified };
            state.set_mode(mode, cx);
        });
    }

    fn fold_all_files(&mut self, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        review.state.update(cx, |state, cx| {
            let paths: Vec<String> = state.files().iter().map(|file| file.path().to_string()).collect();
            let fold = !paths.iter().all(|path| state.is_file_collapsed(path));
            for path in paths {
                state.set_file_collapsed(&path, fold, cx);
            }
        });
    }

    fn step_change(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        review.state.update(cx, |state, cx| if next { state.next_change(cx) } else { state.previous_change(cx) });
    }

    fn step_file(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(review) = &mut self.review else { return };
        let paths: Vec<String> = review.state.read(cx).files().iter().map(|file| file.path().to_string()).collect();
        if paths.is_empty() {
            return;
        }
        review.file = if next { (review.file + 1).min(paths.len() - 1) } else { review.file.saturating_sub(1) };
        let path = paths[review.file].clone();
        review.state.update(cx, |state, cx| state.scroll_to_file(&path, cx));
    }

    /// Opens a comment on the line under the pointer, or the lines picked, when there's one.
    fn comment_on_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some((comments, _)) = &review.comments else { return };
        // Typing in a comment's box, C is a letter.
        if comments.read(cx).writing() {
            cx.propagate();
            return;
        }
        let range = review.state.read(cx).selected_lines().or_else(|| {
            review
                .hovered
                .as_ref()
                .map(|line| DiffLineRange::new(line.path().clone(), line.side(), line.line(), line.line()))
        });
        let Some(range) = range else { return };
        comments.update(cx, |comments, cx| comments.start(range, window, cx));
    }

    /// Where the reviewed files are, for a review that takes comments.
    fn review_root(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        let (comments, _) = self.review.as_ref()?.comments.as_ref()?;
        Some(comments.read(cx).repo().to_owned())
    }

    /// Opens the review's ⋯ (for spikes: `AKYBA_REVIEW_MENU`).
    pub fn open_review_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(review) = &mut self.review {
            review.menu = true;
            cx.notify();
        }
    }

    /// Picks line `line` of the review's first file, which shows its + (for spikes: `AKYBA_REVIEW_SELECT`).
    pub fn select_in_review(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some(path) = review.state.read(cx).files().first().map(|file| file.path().clone()) else { return };
        let range = DiffLineRange::new(path, gpui_kit::component::diff::DiffSide::Modified, line, line);
        review.state.update(cx, |state, cx| state.set_selected_lines(Some(range), cx));
    }

    /// Opens a comment's box on line `line` of the review's first file (for spikes: `AKYBA_REVIEW_WRITE`).
    pub fn write_on_review(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some((comments, _)) = &review.comments else { return };
        let Some(path) = review.state.read(cx).files().first().map(|file| file.path().clone()) else { return };
        let range = DiffLineRange::new(path, gpui_kit::component::diff::DiffSide::Modified, line, line);
        comments.update(cx, |comments, cx| comments.start(range, window, cx));
    }
}

/// A file's header in a review: its folder quiet and its name in ink, what changed, and its own
/// actions at the end, Stage or Unstage (for work not committed yet) and Open.
fn render_file_header(
    file: &DiffFile,
    comments: Option<&Entity<ReviewComments>>,
    editor: gpui_kit::WeakEntity<EditorView>,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let path = file.path().to_string();
    let (folder, name) = match path.rsplit_once('/') {
        Some((folder, name)) => (format!("{folder}/"), name.to_owned()),
        None => (String::new(), path.clone()),
    };
    let quiet = |id: &'static str, words: &'static str| {
        div()
            .id(gpui_kit::SharedString::from(format!("{id}-{path}")))
            .flex_none()
            .cursor_pointer()
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.text_color(theme::color(color::INK)))
            .child(words)
    };
    // A file staged whole offers Unstage; one staged in part offers Stage, for the rest.
    let stage = comments.filter(|comments| comments.read(cx).stages()).map(|comments| {
        let on = !comments.read(cx).all_staged(&path);
        let (comments, staged) = (comments.clone(), path.clone());
        quiet(if on { "review-stage" } else { "review-unstage" }, if on { "Stage" } else { "Unstage" })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| comments.update(cx, |comments, cx| comments.stage_file(&staged, on, cx)))
    });
    let asked = comments.and_then(|comments| comments.read(cx).render_asked(&path));
    let opened = path.clone();
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_baseline()
        .gap(len(space::SPACE_3))
        .child(
            div().flex_none().text_scale(text::LABEL).child(
                div()
                    .flex()
                    .child(div().text_color(theme::color(color::INK_MUTED)).child(folder))
                    .child(div().text_color(theme::color(color::INK)).font_weight(theme::name_weight()).child(name)),
            ),
        )
        .child(
            div()
                .flex_none()
                .text_scale(text::META)
                .text_color(theme::color(color::TERM_GREEN))
                .child(format!("+{}", file.additions())),
        )
        .child(
            div()
                .flex_none()
                .text_scale(text::META)
                .text_color(theme::color(color::RED))
                .child(format!("−{}", file.deletions())),
        )
        .children(asked)
        .child(div().flex_1())
        .children(stage)
        .child(
            quiet("review-open", "Open").on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(
                move |_, window, cx| {
                    let _ = editor.update(cx, |this, cx| {
                        // Another Mac's file is read there and opens when it comes.
                        if let Some((machine, root)) = this.linked_root.clone() {
                            let read = akyba_core::phone::protocol::FromPhone::ReadFile { root, path: opened.clone() };
                            crate::machines::tell(machine, &read, cx);
                            return;
                        }
                        let Some(root) = this.review_root(cx) else { return };
                        this.open(&root.join(&opened), window, cx);
                    });
                },
            ),
        )
        .into_any_element()
}

/// A view of the panel, when it's open.
fn shown<V: Render>(view: Option<&Entity<V>>) -> Option<AnyElement> {
    view.cloned().map(gpui_kit::IntoElement::into_any_element)
}

impl EditorView {
    /// What the tab in front shows: a file, a review, a diagram, the history, the preview…
    fn render_front(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.front {
            Front::Review => self.review.is_some().then(|| self.render_review(cx)),
            Front::History => shown(self.history.as_ref()),
            Front::Schema => shown(self.schema.as_ref()),
            Front::Preview => shown(self.preview.as_ref()),
            Front::Lineage => shown(self.lineage.as_ref()),
            Front::References => shown(self.references.as_ref()),
            Front::Problems => shown(self.problems_view.as_ref()),
            Front::File => self.files.get(self.active).map(|file| {
                if file.image {
                    return Self::render_picture(file, cx);
                }
                Editor::new(&file.state).appearance(false).bordered(false).size_full().into_any_element()
            }),
        }
    }
}

impl EditorView {
    /// The open picture at `path`, to change how it's shown.
    fn picture_at(&mut self, path: &Path) -> Option<&mut Picture> {
        self.files.iter_mut().find(|file| file.image && file.path == path).map(|file| &mut file.picture)
    }

    fn change_picture(&mut self, path: &Path, cx: &mut Context<Self>, change: impl FnOnce(&mut Picture)) {
        if let Some(picture) = self.picture_at(path) {
            change(picture);
            cx.notify();
        }
    }

    /// Zooms the picture at `path` by `by`, about `at` in its panel (its middle when `None`).
    pub fn zoom_picture(&mut self, path: &Path, by: f32, at: Option<(f32, f32)>, cx: &mut Context<Self>) {
        self.change_picture(path, cx, |picture| {
            let at = at.unwrap_or_else(|| picture.middle());
            picture.zoom = picture.zoom.by(by, at, picture.size, picture.panel_size());
        });
    }

    /// A picture fitted to the panel at first: pinch, Command and scroll, or double-click to zoom
    /// in where the pointer is; drag or scroll to move around; the buttons in the corner too.
    fn render_picture(file: &OpenFile, cx: &mut Context<Self>) -> AnyElement {
        let picture = &file.picture;
        let panel = picture.panel.clone();
        let placed = picture.zoom.place(picture.size, picture.panel_size());
        let zoomed = picture.zoom.scale.is_some();
        let percent = (picture.zoom.current(picture.size, picture.panel_size()) * 100.).round();
        let path = file.path.clone();
        let listen = |path: PathBuf| path;
        let (pinch, scroll, down, moved, up) = (
            listen(path.clone()),
            listen(path.clone()),
            listen(path.clone()),
            listen(path.clone()),
            listen(path.clone()),
        );
        let controls = Self::render_picture_controls(&path, zoomed, percent, cx);
        div()
            .id("picture")
            .relative()
            .size_full()
            .overflow_hidden()
            .when(zoomed, |view| {
                view.cursor(if picture.dragged_from.is_some() {
                    gpui_kit::CursorStyle::ClosedHand
                } else {
                    gpui_kit::CursorStyle::OpenHand
                })
            })
            .child(
                // The panel's size, for the next frame; a new size draws that frame now.
                gpui_kit::canvas(
                    move |bounds, window, _| {
                        if panel.get() != bounds {
                            panel.set(bounds);
                            window.refresh();
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                img(path)
                    .absolute()
                    .left(px(placed.left))
                    .top(px(placed.top))
                    .w(px(placed.width))
                    .h(px(placed.height))
                    .object_fit(ObjectFit::Fill),
            )
            .child(div().absolute().bottom(len(space::SPACE_3)).right(len(space::SPACE_3)).child(controls))
            .on_pinch(cx.listener(move |this, event: &gpui_kit::PinchEvent, _, cx| {
                let at = this.picture_at(&pinch).map(|picture| picture.in_panel(event.position));
                this.zoom_picture(&pinch, 1. + event.delta, at, cx);
            }))
            .on_scroll(cx.listener(move |this, event: &gpui_kit::ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                if event.modifiers.platform {
                    // Command and scroll zooms, as in a browser: up enlarges.
                    let at = this.picture_at(&scroll).map(|picture| picture.in_panel(event.position));
                    let by = (1. + f32::from(delta.y) / 200.).clamp(0.5, 2.);
                    this.zoom_picture(&scroll, by, at, cx);
                } else {
                    this.change_picture(&scroll, cx, |picture| {
                        let by = (f32::from(delta.x), f32::from(delta.y));
                        picture.zoom = picture.zoom.moved(by, picture.size, picture.panel_size());
                    });
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.change_picture(&down, cx, |picture| {
                        if event.click_count == 2 {
                            let at = picture.in_panel(event.position);
                            picture.zoom = picture.zoom.toggled(at, picture.size, picture.panel_size());
                        } else {
                            picture.dragged_from = Some(event.position);
                        }
                    });
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                let Some(picture) = this.picture_at(&moved) else { return };
                let Some(from) = picture.dragged_from else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    picture.dragged_from = None;
                    cx.notify();
                    return;
                }
                let by = (f32::from(event.position.x - from.x), f32::from(event.position.y - from.y));
                picture.zoom = picture.zoom.moved(by, picture.size, picture.panel_size());
                picture.dragged_from = Some(event.position);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.change_picture(&up, cx, |picture| picture.dragged_from = None)),
            )
            .into_any_element()
    }

    /// The zoom's controls in a picture's corner: out, how large it is now, in, and Fit while zoomed.
    fn render_picture_controls(path: &Path, zoomed: bool, percent: f32, cx: &mut Context<Self>) -> gpui_kit::Div {
        let (smaller, bigger, fit) = (path.to_owned(), path.to_owned(), path.to_owned());
        let step = |id: &'static str, label: &'static str, tip: &'static str| {
            chrome::button(id, label, false)
                .w(len(chrome::CONTROL_HEIGHT))
                .px_0()
                .justify_center()
                .tooltip(chrome::tip(tip))
        };
        let controls = chrome::track()
            .child(step("picture-smaller", "−", "Zoom out").on_click(cx.listener(move |this, _, _, cx| {
                this.zoom_picture(&smaller, 1. / ZOOM_STEP, None, cx);
            })))
            .child(
                div()
                    .w(px(44.))
                    .text_center()
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(format!("{percent}%")),
            )
            .child(step("picture-bigger", "+", "Zoom in").on_click(cx.listener(move |this, _, _, cx| {
                this.zoom_picture(&bigger, ZOOM_STEP, None, cx);
            })))
            .when(zoomed, |track| {
                track.child(chrome::button("picture-fit", "Fit", false).on_click(cx.listener(move |this, _, _, cx| {
                    this.change_picture(&fit, cx, |picture| picture.zoom = Zoom::default());
                })))
            });
        // On a ground of its own, since the picture under it may be any colour.
        div().rounded(theme::corner(radius::RADIUS_MD)).bg(theme::color(color::SURFACE)).child(controls)
    }
}

/// How much each press of Zoom in or Zoom out changes a picture's size.
const ZOOM_STEP: f32 = 1.5;

impl EditorView {
    /// The strip's tabs: the tools' and the review's, then the files'. Those that don't fit scroll, the
    /// one in front in view, and what's at the strip's end stays.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = [
            (self.render_preview_tab(cx), Front::Preview),
            (self.render_schema_tab(cx), Front::Schema),
            (self.render_lineage_tab(cx), Front::Lineage),
            (self.render_history_tab(cx), Front::History),
            (self.render_references_tab(cx), Front::References),
            (self.render_problems_tab(cx), Front::Problems),
            (self.render_review_tab(cx), Front::Review),
        ];
        let mut tabs = Vec::new();
        let mut front = None;
        for (tab, of) in tools {
            if let Some(tab) = tab {
                if of == self.front {
                    front = Some(tabs.len());
                }
                tabs.push(tab);
            }
        }
        if self.front == Front::File && self.active < self.files.len() {
            front = Some(tabs.len() + self.active);
        }
        tabs.extend((0..self.files.len()).map(|index| self.render_tab(index, cx)));
        // Once for each change of tab, or of how many there are or their room: never against a scroll.
        let now = (front, tabs.len(), self.tabs_scroll.bounds().size.width);
        if self.tab_in_view.replace(now) != now
            && let Some(front) = front
        {
            self.tabs_scroll.scroll_to_item(front);
        }
        div()
            .id("editor-tabs")
            .flex()
            .items_center()
            .gap(len(space::SPACE_0))
            .flex_shrink(1.)
            .min_w(px(120.)) // off-scale: the tab in front, whatever the strip's end says
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children(tabs)
    }
}

impl Render for EditorView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = cx.try_global::<crate::settings::EditorSettings>().cloned().unwrap_or_default();
        if self.applied.as_ref() != Some(&wanted) {
            for file in &self.files {
                file.state.update(cx, |state, cx| apply_settings(state, &wanted, window, cx));
            }
            self.applied = Some(wanted);
        }
        let body = self.render_front(cx);
        let Some(body) = body else {
            return chrome::card()
                .child(
                    div().relative().flex_1().min_h_0().flex().items_center().justify_center().child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(len(space::SPACE_2))
                            .child(
                                div()
                                    .text_scale(text::SUBTITLE)
                                    .font_weight(theme::name_weight())
                                    .text_color(theme::color(color::INK))
                                    .child("No file open"),
                            )
                            .child(
                                div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(
                                    self.problem.clone().unwrap_or_else(|| {
                                        "Pick a file in the sidebar. ⌘E hides this panel.".to_owned()
                                    }),
                                ),
                            ),
                    ),
                )
                .into_any_element();
        };
        chrome::panel()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_0))
                    .h(len(chrome::CONTROL_HEIGHT))
                    .child(self.render_tabs(cx))
                    .child(div().flex_1())
                    .children(self.render_disk_notice(cx))
                    .children(self.render_rename())
                    .children(self.render_language_notice(cx))
                    .children(self.problem.clone().map(|problem| {
                        div()
                            .id("editor-problem")
                            .min_w_0()
                            .px(len(space::SPACE_3))
                            .tooltip(chrome::tip_saying(problem.clone()))
                            .child(chrome::problem_line(problem).text_scale(text::META))
                    }))
                    .children(self.render_problems_button(cx))
                    .child(
                        chrome::corner_button(
                            "maximize-panel",
                            if self.maximized { "minimize-2" } else { "maximize-2" },
                            false,
                        )
                        .tooltip(chrome::tip("Make the editor bigger, or back"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.maximized = !this.maximized;
                            cx.notify();
                        })),
                    ),
            )
            .child(chrome::well().child(body))
            .children(self.render_tab_menu(cx))
            .into_any_element()
    }
}

/// A server's reason, short enough for the strip: its first sentence, without the server's own
/// "Request initialize failed with message:" preamble.
fn first_sentence(reason: &str) -> String {
    // rustup's stand-in for a component that isn't installed.
    if reason.contains("Unknown binary 'rust-analyzer'") {
        return "rust-analyzer isn't installed: rustup component add rust-analyzer".to_owned();
    }
    let reason = reason.rsplit("message: ").next().unwrap_or(reason);
    let end = reason.find(". ").map_or(reason.len(), |end| end + 1);
    reason[..end].to_owned()
}

/// A grammar's name as people say it: `typescript` is TypeScript, `tsx` TypeScript JSX.
fn language_name(grammar: &str) -> String {
    let known = match grammar {
        "typescript" => "TypeScript",
        "tsx" => "TypeScript JSX",
        "javascript" => "JavaScript",
        "json" => "JSON",
        "yaml" => "YAML",
        "toml" => "TOML",
        "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "sql" => "SQL",
        "bash" => "Shell",
        "cpp" => "C++",
        "csharp" => "C#",
        "objc" => "Objective-C",
        "graphql" => "GraphQL",
        "xml" => "XML",
        "text" | "" => "Plain text",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let mut chars = grammar.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Pictures the panel shows instead of editing, by their extension.
fn is_image(path: &Path) -> bool {
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
    matches!(
        extension.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "ico" | "svg")
    )
}

/// A picture's own size in pixels, read from its header; an SVG (which has none to read) counts as
/// a square that fits most panels.
#[expect(clippy::cast_precision_loss, reason = "a picture's pixel size")]
fn picture_size(path: &Path) -> (f32, f32) {
    imagesize::size(path).map_or((1000., 1000.), |size| (size.width as f32, size.height as f32))
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The tree-sitter grammar for a file: by its whole name first (`Dockerfile`, `.gitignore`), then
/// by its extension. Files without a grammar of their own get the closest one that colours their
/// comments and strings: shell for `.env`, ignore files and Dockerfiles.
fn language_for(path: &Path) -> &'static str {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.starts_with(".env") {
        return "bash";
    }
    match name.as_str() {
        "dockerfile" | "containerfile" | ".gitignore" | ".gitattributes" | ".dockerignore" | ".prettierignore"
        | ".npmignore" | ".zshrc" | ".bashrc" | ".zprofile" | ".bash_profile" | ".profile" => return "bash",
        "makefile" | "gnumakefile" => return "make",
        "gemfile" | "rakefile" | "podfile" | "brewfile" | "fastfile" | "appfile" | "matchfile" | "pluginfile"
        | "dangerfile" => return "ruby",
        ".editorconfig" | ".npmrc" | ".gitconfig" | ".gitmodules" => return "ini",
        "cargo.lock" | "poetry.lock" | "uv.lock" => return "toml",
        "cmakelists.txt" => return "cmake",
        "build.gradle" | "settings.gradle" | "jenkinsfile" => return "java",
        ".vimrc" | "_vimrc" => return "vim",
        "config.fish" => return "fish",
        _ if name.starts_with("dockerfile.") => return "bash",
        _ => {}
    }
    let extension = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        // Web
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "json" | "jsonc" | "json5" | "jsonl" | "webmanifest" => "json",
        "css" | "less" => "css",
        "scss" => "scss",
        "html" | "htm" | "vue" => "html",
        "svelte" => "svelte",
        "astro" => "astro",
        "ejs" => "ejs",
        "erb" => "erb",
        "graphql" | "gql" => "graphql",
        "prisma" => "prisma",
        // Data and config
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "cfg" | "conf" | "properties" => "ini",
        "xml" | "svg" | "plist" | "storyboard" | "xib" | "entitlements" | "xcprivacy" | "csproj" | "xaml" => "xml",
        "sql" => "sql",
        "md" | "mdx" | "markdown" => "markdown",
        "diff" | "patch" => "diff",
        "proto" => "proto",
        // Shells and build files
        "sh" | "bash" | "zsh" | "env" | "dockerfile" => "bash",
        "fish" => "fish",
        "ps1" | "psm1" | "psd1" => "powershell",
        "mk" => "make",
        "cmake" => "cmake",
        "nix" => "nix",
        "vim" => "vim",
        // Apple
        "swift" => "swift",
        "m" | "mm" => "objc",
        // Other languages
        "rs" => "rust",
        "py" | "pyi" => "python",
        "go" => "go",
        "rb" | "rake" | "gemspec" => "ruby",
        "php" => "php",
        "java" | "gradle" | "groovy" => "java",
        "kt" | "kts" => "kotlin",
        "scala" | "sc" => "scala",
        "dart" => "dart",
        "c" | "h" | "strings" | "xcconfig" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "ex" | "exs" | "heex" => "elixir",
        "erl" | "hrl" => "erlang",
        "gleam" => "gleam",
        "hs" | "lhs" => "haskell",
        "elm" => "elm",
        "r" => "r",
        "lua" => "lua",
        "zig" => "zig",
        "glsl" | "vert" | "frag" | "geom" | "comp" => "glsl",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_follow_the_file_name() {
        assert_eq!(language_for(Path::new("/p/.env")), "bash");
        assert_eq!(language_for(Path::new("/p/.env.local")), "bash");
        assert_eq!(language_for(Path::new("/p/apps/api/orders.ts")), "typescript");
        assert_eq!(language_for(Path::new("/p/App.tsx")), "tsx");
        assert_eq!(language_for(Path::new("/p/Cargo.toml")), "toml");
        assert_eq!(language_for(Path::new("/p/README.MD")), "markdown");
        assert_eq!(language_for(Path::new("/p/.github/workflows/ci.yml")), "yaml");
        assert_eq!(language_for(Path::new("/p/Dockerfile")), "bash");
        assert_eq!(language_for(Path::new("/p/Dockerfile.dev")), "bash");
        assert_eq!(language_for(Path::new("/p/.gitignore")), "bash");
        assert_eq!(language_for(Path::new("/p/Makefile")), "make");
        assert_eq!(language_for(Path::new("/p/Cargo.lock")), "toml");
        assert_eq!(language_for(Path::new("/p/.editorconfig")), "ini");
        assert_eq!(language_for(Path::new("/p/ios/App/AppDelegate.swift")), "swift");
        assert_eq!(language_for(Path::new("/p/ios/App/Info.plist")), "xml");
        assert_eq!(language_for(Path::new("/p/ios/App/Bridge.m")), "objc");
        assert_eq!(language_for(Path::new("/p/app/lib/main.dart")), "dart");
        assert_eq!(language_for(Path::new("/p/android/build.gradle")), "java");
        assert_eq!(language_for(Path::new("/p/db/schema.prisma")), "prisma");
        assert_eq!(language_for(Path::new("/p/db/seed.sql")), "sql");
        assert_eq!(language_for(Path::new("/p/ios/fastlane/Fastfile")), "ruby");
        assert_eq!(language_for(Path::new("/p/LICENSE")), "text");
    }
}
