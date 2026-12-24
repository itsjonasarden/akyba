//! The Review page: a branch's changes read in order, in the middle of the window where the agents'
//! grid is, until ← or Esc goes back to them. Its sidebar is the guide (`nav`), its side panel what
//! goes to the agent (`send`), its middle the overview or the diff of what's picked, with what a
//! second agent found and your comments under their lines (`diff`). It keeps its place while the
//! agents are in front, so coming back finds it where it was.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use akyba_core::agents::Agent;
use akyba_core::agents::state::AgentState;
use akyba_core::assistants::wire::Stop;
use akyba_core::grid::layout::TabId;
use akyba_core::review::{
    Anchor, AskState, Author, Comment, Delivery, FileKind, Finding, FindingState, Guide, ReviewFile, Scope, Shown,
    Subject, Target, delivery, pathway::CodeAt,
};
use gpui_kit::component::diff::{DiffFile, DiffLinePosition, DiffLineRange, DiffMode, DiffSide, DiffState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Window};

use super::source::{self, Loaded, MergeMethod};

/// What the sidebar lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Guide,
    Files,
    Turns,
}

/// What the middle shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Picked {
    Overview,
    /// A chapter of the guide, by its place in it.
    Chapter(usize),
    File(String),
    Turn(u32),
    /// A commit on the branch, by its hash: what the Turns list shows where no turns were kept.
    Commit(String),
}

impl Picked {
    /// Whether it's one turn or commit, read on its own rather than at the scope.
    pub fn is_one_step(&self) -> bool {
        matches!(self, Self::Turn(_) | Self::Commit(_))
    }
}

/// A guide being made, or one that wasn't.
pub enum GuideRun {
    Running {
        agent: Agent,
        /// When it started, in seconds since 1970.
        started: i64,
        /// Asked when the person stops it.
        stop: Stop,
    },
    Failed {
        agent: Agent,
        reason: String,
    },
}

/// A menu of the top row that's open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    Ask,
    Merge,
    /// Which agent makes the guide.
    Guide,
}

/// An agent working in the review's checkout: where To send can send.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SendTarget {
    pub tab: TabId,
    pub agent: Agent,
    /// The pane's name.
    pub name: String,
    pub state: AgentState,
}

impl SendTarget {
    /// How the target dropdown names it: "Claude in fix-login-redirect".
    #[must_use]
    pub fn words(&self) -> String {
        format!("{} in {}", source::short_name(self.agent), self.name)
    }
}

/// What the page asks of the window around it.
pub enum ReviewEvent {
    /// Back to the agents.
    Back,
    /// Start an agent in the checkout with `message`: none works there to send it to.
    StartAgent { message: String },
    /// Bring the pane `tab` to the front.
    GoToPane(TabId),
    /// Files were ticked or unticked, and the ticks saved: the panes' Review chips count again.
    Ticked,
    /// The top row's To send chip: To send, hidden for room, opens over the middle or closes.
    ToggleToSend,
}

/// The comment being written under a line, or one being changed.
pub struct Writing {
    pub position: DiffLinePosition,
    pub editing: Option<String>,
    pub input: Entity<InputState>,
    _events: Subscription,
}

#[expect(clippy::struct_excessive_bools, reason = "the page's own switches, each read in one place")]
pub struct ReviewPage {
    pub subject: Subject,
    focus: FocusHandle,
    /// What was read for the scope or turn shown; none until it's been read.
    pub(super) loaded: Option<Loaded>,
    /// Its changes, parsed for the diff.
    pub(super) files: Vec<DiffFile>,
    /// The diff in the middle: the files of what's picked.
    pub(super) diff: Entity<DiffState>,
    pub(super) tab: Tab,
    pub(super) picked: Picked,
    pub(super) scope: Scope,
    /// The files ticked as reviewed, by path.
    pub(super) reviewed: HashSet<String>,
    /// Tests and generated files unfolded in the guide.
    pub(super) hidden_open: bool,
    pub(super) menu: Option<Menu>,
    /// What the last action did, on the title row for a while ("Approved #42").
    pub(super) said: Option<String>,
    /// What went wrong, in words.
    pub(super) problem: Option<String>,
    pub(super) approved: bool,
    pub(super) merged: Option<MergeMethod>,
    pub(super) comments: Vec<Comment>,
    pub(super) findings: Vec<Finding>,
    pub(super) ask: Option<AskState>,
    /// The guide being made, or why it wasn't.
    pub(super) guide_run: Option<GuideRun>,
    /// Guides started so far, so a stopped one's late answer isn't taken for the next one's.
    guide_tries: u64,
    pub(super) writing: Option<Writing>,
    /// The finding being dismissed, with the reason being typed.
    pub(super) dismissing: Option<(String, Entity<InputState>)>,
    /// The note on the whole review being written.
    pub(super) noting: Option<(Entity<InputState>, Subscription)>,
    /// Agents in the checkout, as the window last said, and the one To send goes to.
    pub(super) targets: Vec<SendTarget>,
    pub(super) target: Option<TabId>,
    /// Set when what's kept is read again: the next reading replaces the page's comments and ticks.
    reread: bool,
    /// Whether the scope was chosen here (or by a spike) rather than left as kept for the review.
    scope_chosen: bool,
    /// Whether the sidebar's tab was chosen before the first reading: it stays, guide or not.
    tab_chosen: bool,
    /// The phone's changes seen so far (`source::changes_elsewhere`).
    pub seen_changes: u64,
    /// How wide To send's target dropdown is, as last drawn.
    pub(super) send_width: gpui_kit::Pixels,
    /// The line under the pointer, for ⌘E.
    pub(super) hovered: Option<DiffLinePosition>,
    /// Files shown whole, their unchanged lines unfolded.
    pub(super) expanded: HashSet<String>,
    /// How wide the overview's path may be, as last drawn.
    pub(super) path_room: Rc<Cell<f32>>,
    /// How wide the top row and its parts that never give way were, as last drawn.
    pub(super) top_room: Rc<TopRoom>,
    /// Which side panels the window has room for, as the workspace last decided: the top row starts
    /// with the way back when the sidebar is hidden, and ends with To send's chip when it is.
    pub(super) fit: akyba_core::review::room::Fit,
    /// The code each box of the guide's path names, before then after: where a click on it goes.
    pub(super) path_code: Vec<Option<CodeAt>>,
    next_id: u64,
    /// Whether the comments and findings have been taken from a first reading.
    taken: bool,
    _redraw: Subscription,
}

/// How wide the top row was, as last drawn, and the parts of it that keep their size whatever the
/// room: its marks (the pull request, its checks, the author) and its actions (the scope, Approve,
/// Merge). What's left decides whether the review's control shows its words or only its mark.
#[derive(Default)]
pub(super) struct TopRoom {
    pub row: Cell<f32>,
    pub marks: Cell<f32>,
    pub actions: Cell<f32>,
}

impl EventEmitter<ReviewEvent> for ReviewPage {}

impl Focusable for ReviewPage {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ReviewPage {
    pub fn new(subject: Subject, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffState::new(Vec::new(), cx));
        // Syntax colours arrive from the background after the files do.
        let redraw = cx.observe(&diff, |_, _, cx| cx.notify());
        let mut page = Self {
            subject,
            focus: cx.focus_handle(),
            loaded: None,
            files: Vec::new(),
            diff,
            tab: Tab::Guide,
            picked: Picked::Overview,
            scope: Scope::WholeBranch,
            reviewed: HashSet::new(),
            hidden_open: false,
            menu: None,
            said: None,
            problem: None,
            approved: false,
            merged: None,
            comments: Vec::new(),
            findings: Vec::new(),
            ask: None,
            guide_run: None,
            guide_tries: 0,
            writing: None,
            dismissing: None,
            noting: None,
            targets: Vec::new(),
            target: None,
            send_width: gpui_kit::px(260.),
            reread: false,
            scope_chosen: false,
            tab_chosen: false,
            seen_changes: source::changes_elsewhere(),
            hovered: None,
            expanded: HashSet::new(),
            path_room: Rc::default(),
            top_room: Rc::default(),
            fit: akyba_core::review::room::Fit::default(),
            path_code: Vec::new(),
            next_id: 0,
            taken: false,
            _redraw: redraw,
        };
        page.reload(cx);
        page
    }

    /// Whether this page reviews `checkout`'s branch.
    #[must_use]
    pub fn reviews(&self, checkout: &std::path::Path) -> bool {
        self.subject.checkout == checkout
    }

    /// What the diff is of: the turn picked, else the scope.
    pub(super) fn shown(&self) -> Shown {
        match &self.picked {
            Picked::Turn(number) => Shown::Turn(*number),
            Picked::Commit(hash) => Shown::Commit(hash.clone()),
            _ => Shown::Scope(self.scope),
        }
    }

    /// Reads the review again for what's shown, off the main thread. Until the first reading is in,
    /// a scope nobody chose here is the one kept for the review.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let kept_scope = !self.taken && !self.scope_chosen && !self.picked.is_one_step();
        let (subject, shown) = (self.subject.clone(), (!kept_scope).then(|| self.shown()));
        let expanded: Vec<String> = self.expanded.iter().cloned().collect();
        cx.spawn(async move |this, cx| {
            let (loaded, files) = cx
                .background_spawn(async move {
                    let mut loaded = source::load(&subject, shown.as_ref());
                    let shown = shown.unwrap_or(Shown::Scope(loaded.scope));
                    for path in &expanded {
                        source::expand(&subject, &shown, path, &mut loaded);
                    }
                    let files = DiffFile::parse(&loaded.patch).unwrap_or_default();
                    (loaded, files)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.take(loaded, files, cx));
        })
        .detach();
    }

    fn take(&mut self, loaded: Loaded, files: Vec<DiffFile>, cx: &mut Context<Self>) {
        // What you write and decide is the page's from then on; a new reading only brings the code.
        let first = !std::mem::replace(&mut self.taken, true);
        if std::mem::take(&mut self.reread) && !first {
            self.comments.clone_from(&loaded.comments);
            self.findings.clone_from(&loaded.findings);
            self.ask.clone_from(&loaded.ask);
            self.next_id = self.next_id.max(loaded.counter);
            self.reviewed = loaded.files.iter().filter(|file| file.reviewed).map(|file| file.path.clone()).collect();
        }
        if first {
            if !self.scope_chosen && !self.picked.is_one_step() {
                self.scope = loaded.scope;
            }
            self.comments.clone_from(&loaded.comments);
            self.findings.clone_from(&loaded.findings);
            self.ask.clone_from(&loaded.ask);
            self.next_id = loaded.counter.max(self.comments.len() as u64);
            for file in loaded.files.iter().filter(|file| file.reviewed) {
                self.reviewed.insert(file.path.clone());
            }
            // A review opens where it reads best: the guide's overview, or its files without one.
            if loaded.guide.is_none() && !self.tab_chosen {
                self.tab = Tab::Files;
                if self.picked == Picked::Overview
                    && let Some(first) = sidebar_order(&loaded.files).first()
                {
                    self.picked = Picked::File(first.path.clone());
                }
            }
        }
        // A file the new scope doesn't touch would leave the middle saying it has no changes.
        let picked = std::mem::replace(&mut self.picked, Picked::Overview);
        self.picked = still_shown(picked, &loaded.files, loaded.guide.as_ref(), self.tab);
        // A guide for an older head, or none: one is made as the review opens, when the settings say so.
        let make_guide = first
            && loaded.make_guide
            && !loaded.files.is_empty()
            && loaded.guide.as_ref().is_none_or(|guide| guide.head != loaded.head);
        self.loaded = Some(loaded);
        self.files = files;
        self.find_path_code(cx);
        self.show_picked(cx);
        if make_guide && self.guide_run.is_none() {
            self.make_guide(self.guide_agent(cx), cx);
        }
        if first && crate::spike::is_automated() && std::env::var_os("AKYBA_REVIEW_DO").is_some() {
            // Once the window has drawn the page again and said which agents are in the checkout.
            cx.spawn(async move |this, cx| {
                for _ in 0..30 {
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    let known = this.update(cx, |this, cx| {
                        cx.notify();
                        !this.targets.is_empty()
                    });
                    if known.unwrap_or(true) {
                        break;
                    }
                }
                let _ = this.update(cx, Self::spike_do);
            })
            .detach();
        }
    }

    /// For a spike (`AKYBA_REVIEW_DO=tick,note,send`): ticks the first file, writes a note, sends
    /// To send, once the review has been read.
    fn spike_do(&mut self, cx: &mut Context<Self>) {
        let Ok(actions) = std::env::var("AKYBA_REVIEW_DO") else { return };
        for action in actions.split(',') {
            match action {
                "tick" => {
                    let first = self.review_files().into_iter().find(|file| file.kind.counted() && !file.reviewed);
                    if let Some(file) = first {
                        self.toggle_reviewed(&file.path, cx);
                    }
                }
                "note" => {
                    let id = self.next_id();
                    self.comments.push(Comment {
                        id: id.clone(),
                        author: Author::You,
                        anchor: Anchor::Note,
                        code: Vec::new(),
                        text: "Keep the old path working too.".to_owned(),
                        delivery: Delivery::Queued,
                        written: now(),
                    });
                    let change = self.comments_now(&[id]);
                    self.keep(vec![change], cx);
                }
                "send" => self.send(cx),
                "guide" => self.make_guide(self.guide_agent(cx), cx),
                _ => {}
            }
        }
    }

    /// Puts the files of what's picked in the diff.
    fn show_picked(&mut self, cx: &mut Context<Self>) {
        let files = self.files_for(&self.picked);
        self.diff.update(cx, |diff, cx| diff.set_files(files, cx));
        cx.notify();
    }

    /// The parsed files of what `picked` shows, in reading order.
    pub(super) fn files_for(&self, picked: &Picked) -> Vec<DiffFile> {
        let find = |path: &str| self.files.iter().find(|file| file.path().as_ref() == path).cloned();
        match picked {
            Picked::Overview => Vec::new(),
            Picked::Chapter(index) => self.chapter_files(*index).iter().filter_map(|file| find(&file.path)).collect(),
            Picked::File(path) => find(path).into_iter().collect(),
            // A turn's or commit's own changes, the counted files first.
            Picked::Turn(_) | Picked::Commit(_) => {
                let (counted, rest): (Vec<_>, Vec<_>) =
                    self.review_files().into_iter().partition(|file| file.kind.counted());
                counted.iter().chain(&rest).filter_map(|file| find(&file.path)).collect()
            }
        }
    }

    /// The files of what's shown, with your ticks.
    pub(super) fn review_files(&self) -> Vec<ReviewFile> {
        let Some(loaded) = &self.loaded else { return Vec::new() };
        loaded
            .files
            .iter()
            .map(|file| ReviewFile { reviewed: self.reviewed.contains(&file.path), ..file.clone() })
            .collect()
    }

    /// The chapters with something to read in what's shown: each with its place in the guide.
    pub(super) fn chapters(&self) -> Vec<(usize, akyba_core::review::Chapter)> {
        let Some(guide) = self.loaded.as_ref().and_then(|loaded| loaded.guide.as_ref()) else { return Vec::new() };
        let files = self.review_files();
        guide
            .chapters
            .iter()
            .enumerate()
            .filter(|(_, chapter)| chapter.files.iter().any(|path| files.iter().any(|file| file.path == *path)))
            .map(|(index, chapter)| (index, chapter.clone()))
            .collect()
    }

    /// A chapter's files in what's shown, in its order.
    pub(super) fn chapter_files(&self, index: usize) -> Vec<ReviewFile> {
        let Some(chapter) = self.loaded.as_ref().and_then(|loaded| loaded.guide.as_ref()?.chapters.get(index)) else {
            return Vec::new();
        };
        let files = self.review_files();
        chapter.files.iter().filter_map(|path| files.iter().find(|file| file.path == *path).cloned()).collect()
    }

    /// Tests, generated files and lock files in what's shown: left out of the count.
    pub(super) fn hidden_files(&self) -> Vec<ReviewFile> {
        self.review_files().into_iter().filter(|file| !file.kind.counted()).collect()
    }

    /// Lines left to read and lines in all, of what's shown.
    pub(super) fn lines_left(&self) -> (usize, usize) {
        source::lines_left(&self.review_files())
    }

    /// Lines left in a chapter.
    pub(super) fn chapter_left(&self, index: usize) -> usize {
        source::lines_left(&self.chapter_files(index)).0
    }

    pub(super) fn chapter_done(&self, index: usize) -> bool {
        let files = self.chapter_files(index);
        !files.is_empty() && files.iter().all(|file| file.reviewed)
    }

    pub fn pick(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let turn_changed = picked.is_one_step() || self.picked.is_one_step();
        let reload = turn_changed && picked != self.picked;
        self.picked = picked;
        self.writing = None;
        self.menu = None;
        if reload {
            self.reload(cx);
        } else {
            self.show_picked(cx);
        }
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.tab_chosen = true;
        match (tab, &self.picked) {
            (Tab::Turns, Picked::Turn(_) | Picked::Commit(_))
            | (Tab::Guide | Tab::Files, Picked::Overview | Picked::Chapter(_) | Picked::File(_)) => {
                cx.notify();
            }
            // The last turn, or the last commit on a branch without turns.
            (Tab::Turns, _) => {
                let last = self.loaded.as_ref().and_then(|loaded| {
                    let turn = loaded.turns.last().map(|turn| Picked::Turn(turn.number));
                    turn.or_else(|| loaded.log.last().map(|commit| Picked::Commit(commit.hash.clone())))
                });
                match last {
                    Some(picked) => self.pick(picked, cx),
                    None => cx.notify(),
                }
            }
            (_, Picked::Turn(_) | Picked::Commit(_)) => self.pick(Picked::Overview, cx),
        }
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.scope_chosen = true;
        self.keep(vec![source::Change::Scope(scope)], cx);
        if self.picked.is_one_step() {
            self.picked = Picked::Overview;
            self.tab = Tab::Guide;
        }
        self.reload(cx);
    }

    pub fn toggle_split(&mut self, cx: &mut Context<Self>) {
        let mode = if self.diff.read(cx).mode() == DiffMode::Split { DiffMode::Unified } else { DiffMode::Split };
        self.diff.update(cx, |diff, cx| diff.set_mode(mode, cx));
        cx.notify();
    }

    pub fn toggle_reviewed(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.reviewed.remove(path) {
            self.reviewed.insert(path.to_owned());
        }
        let on = self.reviewed.contains(path);
        self.keep(vec![source::Change::Reviewed(vec![(path.to_owned(), on)])], cx);
        cx.notify();
    }

    /// Ticks a chapter's files, and goes on to the next chapter with something to read.
    pub fn mark_chapter(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut ticks = Vec::new();
        for file in self.chapter_files(index) {
            ticks.push((file.path.clone(), true));
            self.reviewed.insert(file.path);
        }
        self.keep(vec![source::Change::Reviewed(ticks)], cx);
        let next = self.chapters().into_iter().map(|(at, _)| at).find(|at| *at > index && !self.chapter_done(*at));
        match next {
            Some(next) => self.pick(Picked::Chapter(next), cx),
            None => cx.notify(),
        }
    }

    /// Finds, off the main thread, the code each box of the guide's path names in what's shown, so a
    /// click on the box opens it. An answer for a reading or guide since replaced is dropped.
    fn find_path_code(&mut self, cx: &mut Context<Self>) {
        self.path_code.clear();
        let Some((guide, patch)) =
            self.loaded.as_ref().and_then(|loaded| Some((loaded.guide.clone()?, loaded.patch.clone())))
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = (guide.clone(), patch.len());
            let codes = cx.background_spawn(async move { akyba_core::review::pathway::codes(&guide, &patch) }).await;
            let _ = this.update(cx, |this, cx| {
                let now = this.loaded.as_ref().map(|loaded| (loaded.guide.as_ref(), loaded.patch.len()));
                if now == Some((Some(&asked.0), asked.1)) {
                    this.path_code = codes;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the chapter that holds a box's code, and scrolls its diff to the line once the
    /// chapter's diff has been laid out, so the line lands clear of the file's pinned header.
    pub(super) fn open_code(&mut self, code: &CodeAt, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Picked::Chapter(code.chapter), cx);
        let side = if code.removed { DiffSide::Original } else { DiffSide::Modified };
        let position = DiffLinePosition::new(code.path.clone(), side, code.line);
        cx.on_next_frame(window, move |this, _, cx| {
            this.diff.update(cx, |diff, cx| diff.scroll_to_line(position, cx));
        });
    }

    /// Shows a file whole: its unchanged lines between changes unfolded.
    pub fn expand(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.expanded.insert(path.to_owned()) {
            self.reload(cx);
        }
    }

    pub fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    /// Keeps `changes`, off the main thread: each is applied to the review as it's saved then. When
    /// it can't be saved, the page says so; saved ticks have the panes' chips count again.
    fn keep(&self, changes: Vec<source::Change>, cx: &mut Context<Self>) {
        let subject = self.subject.clone();
        let ticks = changes.iter().any(|change| matches!(change, source::Change::Reviewed(_)));
        cx.spawn(async move |this, cx| {
            let saved = cx.background_spawn(async move { source::apply(&subject, changes) }).await;
            let _ = this.update(cx, |this, cx| match saved {
                Ok(()) if ticks => cx.emit(ReviewEvent::Ticked),
                Ok(()) => {}
                Err(problem) => {
                    this.problem = Some(problem);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The comments `ids` as they are now: changed when they're there, gone when they aren't.
    fn comments_now(&self, ids: &[String]) -> source::Change {
        let changed: Vec<Comment> = self.comments.iter().filter(|comment| ids.contains(&comment.id)).cloned().collect();
        let gone = ids.iter().filter(|id| !changed.iter().any(|comment| comment.id == **id)).cloned().collect();
        source::Change::Comments { changed, gone }
    }

    /// The findings that `pick` chooses, as they are now.
    fn findings_now(&self, pick: impl Fn(&Finding) -> bool) -> source::Change {
        source::Change::Findings(self.findings.iter().filter(|finding| pick(finding)).cloned().collect())
    }

    /// Reads what's kept again (after the phone changed it, or when the page comes back), keeping
    /// what's being written.
    pub fn reread(&mut self, cx: &mut Context<Self>) {
        self.reread = true;
        self.reload(cx);
    }

    // --- Comments -------------------------------------------------------------------------------

    fn next_id(&mut self) -> String {
        self.next_id += 1;
        format!("c{}", self.next_id)
    }

    /// Opens the box for a comment under `range`'s last line.
    pub fn start_comment(&mut self, range: &DiffLineRange, window: &mut Window, cx: &mut Context<Self>) {
        let position = DiffLinePosition::new(range.path().clone(), range.side(), range.start().max(range.end()));
        self.open_box(position, None, String::new(), window, cx);
    }

    /// Opens a written comment's box again, to change it.
    pub fn edit_comment(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.iter().find(|comment| comment.id == id) else { return };
        let Some(position) = position_of(&comment.anchor) else { return };
        let text = comment.text.clone();
        self.open_box(position, Some(id.to_owned()), text, window, cx);
    }

    fn open_box(
        &mut self,
        position: DiffLinePosition,
        editing: Option<String>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("What should the agent change here?").default_value(text)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_comment(cx);
            }
        });
        self.writing = Some(Writing { position, editing, input, _events: events });
        cx.notify();
    }

    pub fn save_comment(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else { return };
        let text = writing.input.read(cx).value().trim().to_owned();
        let mut touched = Vec::new();
        if let Some(id) = writing.editing {
            touched.push(id.clone());
            if text.is_empty() {
                self.comments.retain(|comment| comment.id != id);
            } else if let Some(comment) = self.comments.iter_mut().find(|comment| comment.id == id) {
                comment.text = text;
            }
        } else if !text.is_empty() {
            let path = writing.position.path().to_string();
            let line = writing.position.line();
            let removed = writing.position.side() == DiffSide::Original;
            let code = self.line_text(&writing.position).into_iter().collect();
            let id = self.next_id();
            touched.push(id.clone());
            self.comments.push(Comment {
                id,
                author: Author::You,
                anchor: Anchor::Lines { path, start: line, end: line, removed },
                code,
                text,
                delivery: Delivery::Queued,
                written: now(),
            });
        }
        let change = self.comments_now(&touched);
        self.keep(vec![change], cx);
        cx.notify();
    }

    pub fn cancel_comment(&mut self, cx: &mut Context<Self>) {
        self.writing = None;
        cx.notify();
    }

    /// The code on a line of the diff, to quote with a comment on it.
    fn line_text(&self, position: &DiffLinePosition) -> Option<String> {
        self.files
            .iter()
            .find(|file| file.path() == position.path())?
            .source_lines()
            .find(|(at, _)| at == position)
            .map(|(_, text)| text.to_string())
    }

    /// Takes a comment off To send (✕, or "Take it off" on a finding): a finding goes back to open.
    pub fn take_off(&mut self, id: &str, cx: &mut Context<Self>) {
        self.comments.retain(|comment| comment.id != id);
        for finding in &mut self.findings {
            if finding.state == (FindingState::Queued { comment: id.to_owned() }) {
                finding.state = FindingState::Open;
            }
        }
        let changes =
            vec![self.comments_now(&[id.to_owned()]), self.findings_now(|finding| finding.state == FindingState::Open)];
        self.keep(changes, cx);
        cx.notify();
    }

    /// The comments waiting in To send, oldest first.
    pub(super) fn queued(&self) -> Vec<&Comment> {
        delivery::groups(&self.comments).queued
    }

    /// Comments sent and waiting for their agent to take them, oldest first.
    pub(super) fn waiting(&self) -> Vec<&Comment> {
        delivery::groups(&self.comments).waiting
    }

    /// Comments the agent was given and hasn't addressed yet, newest first.
    pub(super) fn sent(&self) -> Vec<&Comment> {
        delivery::groups(&self.comments).sent
    }

    // --- Findings -------------------------------------------------------------------------------

    /// Puts a finding in To send.
    pub fn queue_finding(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(finding) = self.findings.iter().find(|finding| finding.id == id).cloned() else { return };
        let comment = self.next_id();
        let position = DiffLinePosition::new(finding.path.clone(), DiffSide::Modified, finding.line);
        let code = self.line_text(&position).into_iter().collect();
        self.comments.push(Comment {
            id: comment.clone(),
            author: Author::Finding { agent: finding.agent, id: finding.id.clone() },
            anchor: Anchor::Lines {
                path: finding.path.clone(),
                start: finding.line,
                end: finding.line,
                removed: false,
            },
            code,
            text: finding.headline.clone(),
            delivery: Delivery::Queued,
            written: now(),
        });
        if let Some(finding) = self.findings.iter_mut().find(|finding| finding.id == id) {
            finding.state = FindingState::Queued { comment: comment.clone() };
        }
        let changes = vec![self.comments_now(&[comment]), self.findings_now(|finding| finding.id == id)];
        self.keep(changes, cx);
        cx.notify();
    }

    /// Asks why a finding is dismissed (the reason may stay empty).
    pub fn start_dismiss(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Why, if you like"));
        input.update(cx, |input, cx| input.focus(window, cx));
        self.dismissing = Some((id.to_owned(), input));
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        let Some((id, input)) = self.dismissing.take() else { return };
        let reason = Some(input.read(cx).value().trim().to_owned()).filter(|reason| !reason.is_empty());
        if let Some(finding) = self.findings.iter_mut().find(|finding| finding.id == id) {
            finding.state = FindingState::Dismissed { reason };
        }
        let change = self.findings_now(|finding| finding.id == id);
        self.keep(vec![change], cx);
        cx.notify();
    }

    pub fn cancel_dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissing = None;
        cx.notify();
    }

    pub fn restore(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(finding) = self.findings.iter_mut().find(|finding| finding.id == id) {
            finding.state = FindingState::Open;
        }
        let change = self.findings_now(|finding| finding.id == id);
        self.keep(vec![change], cx);
        cx.notify();
    }

    /// The findings still to decide or queued, not dismissed.
    pub(super) fn open_findings(&self) -> usize {
        self.findings.iter().filter(|finding| !matches!(finding.state, FindingState::Dismissed { .. })).count()
    }

    /// Has `agent` review the branch, read-only, and shows what it finds.
    pub fn ask_for_review(&mut self, agent: Agent, cx: &mut Context<Self>) {
        self.menu = None;
        self.ask = Some(AskState::Running { agent, started: now() });
        cx.notify();
        let (subject, shown) = (self.subject.clone(), self.shown());
        let dismissed: Vec<String> = self
            .findings
            .iter()
            .filter(|finding| matches!(finding.state, FindingState::Dismissed { .. }))
            .map(|finding| finding.headline.clone())
            .collect();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { source::ask(agent, &subject, &shown, &dismissed) }).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(source::Asked { findings, guide }) => {
                        if let (Some(guide), Some(loaded)) = (guide, this.loaded.as_mut()) {
                            loaded.guide = Some(guide);
                            this.find_path_code(cx);
                        }
                        let count = findings.len();
                        // Ones dismissed before stay dismissed; the rest are new.
                        let dismissed: Vec<String> = this
                            .findings
                            .iter()
                            .filter(|finding| matches!(finding.state, FindingState::Dismissed { .. }))
                            .map(|finding| finding.id.clone())
                            .collect();
                        this.findings.retain(|finding| dismissed.contains(&finding.id));
                        this.findings.extend(findings.into_iter().filter(|finding| !dismissed.contains(&finding.id)));
                        this.ask = Some(AskState::Done { agent, head: String::new(), findings: count });
                    }
                    Err(reason) => this.ask = Some(AskState::Failed { agent, reason }),
                }
                let guide = this.loaded.as_ref().and_then(|loaded| loaded.guide.clone());
                let change = source::Change::Asked { findings: this.findings.clone(), guide, ask: this.ask.clone() };
                this.keep(vec![change], cx);
                cx.notify();
            });
        })
        .detach();
    }

    // --- The guide ------------------------------------------------------------------------------

    /// The agent a guide is made with: the one that last tried, else one of another kind than the
    /// author (which reads code it didn't write more freshly), among the agents ready on this Mac.
    pub(super) fn guide_agent(&self, cx: &gpui_kit::App) -> Agent {
        if let Some(GuideRun::Failed { agent, .. } | GuideRun::Running { agent, .. }) = &self.guide_run {
            return *agent;
        }
        let ready = crate::agents::agent_choice::ready(cx);
        let author = self.loaded.as_ref().and_then(|loaded| loaded.author);
        author
            .and_then(|author| akyba_core::review::ask::default_reviewer(author, &ready))
            .or_else(|| ready.first().copied())
            .unwrap_or(Agent::Claude)
    }

    /// Has `agent` read the whole branch and write its guide, off the main thread: progress shows in
    /// the Guide while Files stays usable, and the chapters replace it when it's done.
    pub fn make_guide(&mut self, agent: Agent, cx: &mut Context<Self>) {
        self.menu = None;
        if matches!(self.guide_run, Some(GuideRun::Running { .. })) {
            return;
        }
        let stop = Stop::default();
        self.guide_tries += 1;
        let (try_number, subject, asked) = (self.guide_tries, self.subject.clone(), stop.clone());
        self.guide_run = Some(GuideRun::Running { agent, started: now(), stop });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move { source::make_guide(agent, &subject, &asked) }).await;
            let _ = this.update(cx, |this, cx| {
                // Stopped, or a later one started: this answer is no one's.
                let running = matches!(this.guide_run, Some(GuideRun::Running { .. }));
                if !running || this.guide_tries != try_number {
                    return;
                }
                match made {
                    Ok(guide) => {
                        this.guide_run = None;
                        if let Some(loaded) = this.loaded.as_mut() {
                            loaded.guide = Some(guide.clone());
                        }
                        this.find_path_code(cx);
                        this.keep(vec![source::Change::Guide(guide)], cx);
                    }
                    Err(reason) => this.guide_run = Some(GuideRun::Failed { agent, reason }),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the guide being made.
    pub fn stop_guide(&mut self, cx: &mut Context<Self>) {
        if let Some(GuideRun::Running { stop, .. }) = self.guide_run.take() {
            stop.ask();
        }
        cx.notify();
    }

    // --- To send --------------------------------------------------------------------------------

    pub fn start_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.note().unwrap_or_default();
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("A note on the whole review").default_value(text));
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_note(cx);
            }
        });
        self.noting = Some((input, events));
        cx.notify();
    }

    /// The note on the whole review, when there is one waiting.
    pub(super) fn note(&self) -> Option<String> {
        self.queued().into_iter().find(|comment| comment.anchor == Anchor::Note).map(|comment| comment.text.clone())
    }

    pub fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some((input, _)) = self.noting.take() else { return };
        let text = input.read(cx).value().trim().to_owned();
        let mut touched = self.waiting_notes();
        self.comments.retain(|comment| !(comment.anchor == Anchor::Note && comment.delivery == Delivery::Queued));
        if !text.is_empty() {
            let id = self.next_id();
            touched.push(id.clone());
            self.comments.push(Comment {
                id,
                author: Author::You,
                anchor: Anchor::Note,
                code: Vec::new(),
                text,
                delivery: Delivery::Queued,
                written: now(),
            });
        }
        let change = self.comments_now(&touched);
        self.keep(vec![change], cx);
        cx.notify();
    }

    /// The ids of notes waiting in To send.
    fn waiting_notes(&self) -> Vec<String> {
        self.comments
            .iter()
            .filter(|comment| comment.anchor == Anchor::Note && comment.delivery == Delivery::Queued)
            .map(|comment| comment.id.clone())
            .collect()
    }

    pub fn cancel_note(&mut self, cx: &mut Context<Self>) {
        self.noting = None;
        cx.notify();
    }

    pub fn clear_note(&mut self, cx: &mut Context<Self>) {
        let touched = self.waiting_notes();
        self.comments.retain(|comment| !(comment.anchor == Anchor::Note && comment.delivery == Delivery::Queued));
        let change = self.comments_now(&touched);
        self.keep(vec![change], cx);
        cx.notify();
    }

    /// The agents in the checkout, as the window sees them; the target stays while it's among them.
    pub fn set_targets(&mut self, targets: Vec<SendTarget>) -> bool {
        if targets == self.targets {
            return false;
        }
        if !targets.iter().any(|target| Some(target.tab) == self.target) {
            self.target = targets.first().map(|target| target.tab);
        }
        self.targets = targets;
        true
    }

    pub fn set_target(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.target = Some(tab);
        cx.notify();
    }

    /// The agent To send goes to.
    pub(super) fn chosen_target(&self) -> Option<&SendTarget> {
        self.targets.iter().find(|target| Some(target.tab) == self.target)
    }

    /// Sends what's in To send to the agent chosen, as one message: it waits until the agent can
    /// take it (not while it works or asks something), the same as a phone's send and through the
    /// same outbox. With no agent in the checkout, one is started with it.
    pub fn send(&mut self, cx: &mut Context<Self>) {
        let queued: Vec<Comment> = self.queued().into_iter().cloned().collect();
        if queued.is_empty() {
            return;
        }
        let ids: Vec<String> = queued.iter().map(|comment| comment.id.clone()).collect();
        let Some(chosen) = self.chosen_target().cloned() else {
            let message = source::message(&queued.iter().collect::<Vec<_>>(), &self.findings);
            self.comments.retain(|comment| !ids.contains(&comment.id));
            self.said = Some(format!("Sent {} to a new agent", queued.len()));
            cx.emit(ReviewEvent::StartAgent { message });
            let change = self.comments_now(&ids);
            self.keep(vec![change], cx);
            cx.notify();
            return;
        };
        let target = Target { agent: chosen.agent, tab: chosen.tab.0, checkout: self.subject.checkout.clone() };
        for comment in self.comments.iter_mut().filter(|comment| ids.contains(&comment.id)) {
            comment.delivery = Delivery::Waiting { target: target.clone() };
        }
        let who = source::short_name(chosen.agent);
        self.said = Some(if akyba_core::phone::review::takes_message(chosen.state) {
            format!("Sent {} to {who}", queued.len())
        } else {
            format!("Waits until {who} finishes")
        });
        let subject = self.subject.clone();
        cx.spawn(async move |this, cx| {
            let waiting = target.clone();
            let saved = cx.background_spawn(async move { source::wait_for(&subject, queued, &waiting) }).await;
            let _ = this.update(cx, |this, cx| match saved {
                Ok(ids) => super::outbox::send(target, ids, None, cx),
                Err(problem) => {
                    this.problem = Some(problem);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // --- GitHub ---------------------------------------------------------------------------------

    pub fn approve(&mut self, cx: &mut Context<Self>) {
        if self.approved {
            return;
        }
        let subject = self.subject.clone();
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { source::approve(&subject) }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.approved = true;
                        this.said = this.subject.pull_request.map(|number| format!("Approved #{number}"));
                        this.problem = None;
                    }
                    Err(problem) => this.problem = Some(problem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks, then merges the pull request the way `method` does.
    pub fn merge(&mut self, method: MergeMethod, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(number) = self.subject.pull_request else { return };
        let base = self.subject.base.clone();
        let cost = match method {
            MergeMethod::Squash => format!("Its changes become one commit on {base}, and #{number} closes."),
            MergeMethod::Merge => format!("Its commits join {base} with a merge commit, and #{number} closes."),
            MergeMethod::Rebase => format!("Its commits are put on top of {base} one by one, and #{number} closes."),
        };
        let page = cx.weak_entity();
        crate::chrome::confirm(
            format!("{} #{number}?", method.label()),
            cost,
            method.label(),
            move |_, cx| {
                let _ = page.update(cx, |this, cx| this.merge_now(method, cx));
            },
            window,
            cx,
        );
    }

    fn merge_now(&mut self, method: MergeMethod, cx: &mut Context<Self>) {
        let subject = self.subject.clone();
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { source::merge(&subject, method) }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.merged = Some(method);
                        this.said = Some(source::merged_words(method, &this.subject.base));
                        this.problem = None;
                    }
                    Err(problem) => this.problem = Some(problem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- The window -----------------------------------------------------------------------------

    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        // What's there now is what you've looked at, for "Since I last looked" next time.
        let subject = self.subject.clone();
        cx.spawn(async move |this, cx| {
            let looked = cx.background_spawn(async move { source::mark_looked(&subject) }).await;
            if let Err(problem) = looked {
                let _ = this.update(cx, |this, cx| {
                    this.problem = Some(problem);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.emit(ReviewEvent::Back);
    }

    /// Which side panels the window has room for, as the workspace decided this frame. Whether it
    /// changed, so the top row is drawn again with its chip and back button as they now are.
    pub fn set_fit(&mut self, fit: akyba_core::review::room::Fit) -> bool {
        std::mem::replace(&mut self.fit, fit) != fit
    }

    /// Esc: closes the open menu or the box being written in, the one thing at a time Esc closes.
    /// Whether there was one.
    pub fn close_open(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.take().is_some()
            | self.writing.take().is_some()
            | self.dismissing.take().is_some()
            | self.noting.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// Whether the keyboard is the review's: the page's, or one of its boxes' (a comment, a
    /// dismissal's reason, the note in To send).
    #[must_use]
    pub fn holds_focus(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        let focused = |input: &Entity<InputState>| input.read(cx).focus_handle(cx).is_focused(window);
        self.focus.contains_focused(window, cx)
            || self.writing.as_ref().is_some_and(|writing| focused(&writing.input))
            || self.dismissing.as_ref().is_some_and(|(_, input)| focused(input))
            || self.noting.as_ref().is_some_and(|(input, _)| focused(input))
    }

    /// The file and line under the pointer, or the first line of what's picked: where ⌘E opens.
    #[must_use]
    pub fn pointed_line(&self, cx: &gpui_kit::App) -> Option<(PathBuf, usize)> {
        let position = self.hovered.clone().or_else(|| self.diff.read(cx).top_visible_line(DiffSide::Modified))?;
        Some((self.subject.checkout.join(position.path().as_ref()), position.line()))
    }

    /// The pane of the agent that wrote the changes, when it's in the window.
    pub(super) fn author_pane(&self) -> Option<&SendTarget> {
        let author = self.loaded.as_ref().and_then(|loaded| loaded.author)?;
        self.targets.iter().find(|target| target.agent == author)
    }

    /// The kind a path is counted as, by the reading.
    pub(super) fn kind_of(&self, path: &str) -> FileKind {
        self.loaded
            .as_ref()
            .and_then(|loaded| loaded.files.iter().find(|file| file.path == path))
            .map_or(FileKind::Code, |file| file.kind)
    }

    /// For a spike: picks what `AKYBA_REVIEW_SHOW` and `AKYBA_REVIEW_TAB` say, and opens
    /// `AKYBA_REVIEW_OPEN_MENU`'s menu.
    pub fn spike(&mut self, cx: &mut Context<Self>) {
        if let Ok(tab) = std::env::var("AKYBA_REVIEW_TAB") {
            self.tab_chosen = true;
            self.tab = match tab.as_str() {
                "files" => Tab::Files,
                "turns" => Tab::Turns,
                _ => Tab::Guide,
            };
        }
        if let Ok(scope) = std::env::var("AKYBA_REVIEW_SCOPE") {
            self.scope_chosen = true;
            self.scope = Scope::ALL
                .into_iter()
                .find(|known| known.label().eq_ignore_ascii_case(&scope.replace('-', " ")))
                .unwrap_or(self.scope);
        }
        if let Ok(show) = std::env::var("AKYBA_REVIEW_SHOW") {
            let (kind, value) = show.split_once(':').unwrap_or((show.as_str(), ""));
            self.picked = match kind {
                "chapter" => Picked::Chapter(value.parse::<usize>().unwrap_or(1).saturating_sub(1)),
                "file" => Picked::File(value.to_owned()),
                "turn" => Picked::Turn(value.parse().unwrap_or(1)),
                "commit" => Picked::Commit(value.to_owned()),
                _ => Picked::Overview,
            };
        }
        if std::env::var_os("AKYBA_REVIEW_HIDDEN").is_some() {
            self.hidden_open = true;
        }
        if std::env::var_os("AKYBA_REVIEW_SPLIT").is_some() {
            self.diff.update(cx, |diff, cx| diff.set_mode(DiffMode::Split, cx));
        }
        self.menu = match std::env::var("AKYBA_REVIEW_OPEN_MENU").as_deref() {
            Ok("ask") => Some(Menu::Ask),
            Ok("merge") => Some(Menu::Merge),
            Ok("guide") => Some(Menu::Guide),
            _ => None,
        };
        if std::env::var("AKYBA_REVIEW_GUIDE").as_deref() == Ok("failed") {
            self.guide_run = Some(GuideRun::Failed {
                agent: Agent::Codex,
                reason: "Codex stopped: its plan's limit is reached until 14:00.".to_owned(),
            });
        }
        self.reload(cx);
    }
}

/// Files in the order the sidebar's Files lists them: by folder, the folders by name and files at
/// the top level last, each folder's files in the patch's order.
pub(super) fn sidebar_order(files: &[ReviewFile]) -> Vec<&ReviewFile> {
    let folder = |file: &ReviewFile| file.path.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
    let mut ordered: Vec<&ReviewFile> = files.iter().collect();
    // A stable sort: within a folder, files keep the patch's order.
    ordered.sort_by(|a, b| {
        let (a, b) = (folder(a), folder(b));
        a.is_empty().cmp(&b.is_empty()).then_with(|| a.cmp(&b))
    });
    ordered
}

/// What stays picked once a new reading is in: a file no longer among `files` (the scope changed
/// under it) gives way to the first one that is, as the sidebar's tab lists them.
pub(super) fn still_shown(picked: Picked, files: &[ReviewFile], guide: Option<&Guide>, tab: Tab) -> Picked {
    let Picked::File(path) = &picked else { return picked };
    let shown = |path: &str| files.iter().any(|file| file.path == path);
    if shown(path) {
        return picked;
    }
    let in_guide = guide
        .filter(|_| tab == Tab::Guide)
        .and_then(|guide| guide.chapters.iter().flat_map(|chapter| &chapter.files).find(|path| shown(path)).cloned());
    in_guide
        .or_else(|| sidebar_order(files).first().map(|file| file.path.clone()))
        .map_or(Picked::Overview, Picked::File)
}

/// Where a comment sits in the diff: under the line it's about.
pub(super) fn position_of(anchor: &Anchor) -> Option<DiffLinePosition> {
    match anchor {
        Anchor::Lines { path, end, removed, .. } => Some(DiffLinePosition::new(
            path.clone(),
            if *removed { DiffSide::Original } else { DiffSide::Modified },
            *end,
        )),
        _ => None,
    }
}

/// Now, in seconds since 1970.
pub(super) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use akyba_core::review::{Chapter, FileStatus};

    use super::*;

    fn file(path: &str) -> ReviewFile {
        ReviewFile {
            path: path.to_owned(),
            moved_from: None,
            kind: FileKind::Code,
            added: 1,
            removed: 0,
            status: FileStatus::Modified,
            reviewed: false,
        }
    }

    #[test]
    fn a_scope_without_the_file_shown_moves_to_its_first_file() {
        let picked = || Picked::File("src/login.ts".to_owned());
        let uncommitted = [file("src/session.ts"), file("README.md"), file("api/routes.ts")];
        assert_eq!(still_shown(picked(), &[file("src/login.ts")], None, Tab::Files), picked());
        // The sidebar lists folders by name, top-level files last.
        assert_eq!(still_shown(picked(), &uncommitted, None, Tab::Files), Picked::File("api/routes.ts".to_owned()));
        let guide = Guide {
            head: "abc".to_owned(),
            title: String::new(),
            summary: String::new(),
            before: Vec::new(),
            after: Vec::new(),
            chapters: vec![Chapter {
                title: "Sessions".to_owned(),
                about: String::new(),
                files: vec!["src/login.ts".to_owned(), "src/session.ts".to_owned()],
            }],
        };
        assert_eq!(
            still_shown(picked(), &uncommitted, Some(&guide), Tab::Guide),
            Picked::File("src/session.ts".to_owned()),
            "the guide's first file there"
        );
        assert_eq!(still_shown(picked(), &[], None, Tab::Files), Picked::Overview);
        assert_eq!(still_shown(Picked::Chapter(0), &[], None, Tab::Guide), Picked::Chapter(0));
    }
}
