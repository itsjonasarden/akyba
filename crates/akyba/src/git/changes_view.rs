//! The Changes tab: what isn't committed yet, as one `git diff` parsed into files, grouped into
//! tracked and untracked files with what's staged for the next commit. The same files feed the
//! list here and the review in the editor panel, so the two never disagree.
//!
//! ⌘-click and ⇧-click pick several files, as in Finder; a right click on one of them stages,
//! unstages, reverts or copies them all. Esc picks none.
//!
//! At the bottom, the branch's whole diff since it left the default branch (what a pull request
//! would show) opens as a review of its own.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use akyba_core::git::{self, Change, Scope, Staged};
use akyba_core::grid::selection::Selection;
use akyba_design::{color, radius, space};
use gpui_kit::component::diff::{DiffFile, DiffFileStatus};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, ElementId, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, Modifiers, MouseButton, MouseDownEvent, ParentElement as _,
    Pixels, Point, Render, StatefulInteractiveElement as _, Styled as _, Window, actions, div,
    prelude::FluentBuilder as _, px, uniform_list,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

const ROW_HEIGHT: f32 = akyba_design::size::ROW;

actions!(changes, [StagePicked, UnstagePicked, RevertPicked, CopyPickedPaths, ClearPicked]);

/// Esc picks no changes, while the list has the keyboard.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ClearPicked, Some("Changes"))]);
}

pub enum ChangesEvent {
    /// Review the changes, starting at `path`.
    Open { files: Vec<DiffFile>, scope: Scope, path: String },
    /// The changes were read again; an open review should show the new ones.
    Updated { files: Vec<DiffFile>, scope: Scope },
    /// Ask the agent working in the checkout to resolve its conflicts, with this message.
    Resolve { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    /// Files a merge, rebase, cherry-pick or revert stopped on: first, as they need you.
    Conflicted,
    Tracked,
    Untracked,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Self::Conflicted => "Conflicts",
            Self::Tracked => "Tracked",
            Self::Untracked => "Untracked",
        }
    }
}

/// A line of the list: a group's header, or a file (an index into `files`).
#[derive(Clone, Copy)]
enum Item {
    Header(Group),
    File(usize),
}

pub struct ChangesView {
    repo: PathBuf,
    files: Vec<DiffFile>,
    /// What git says about each changed file, by path from the repository's top.
    changes: HashMap<String, Change>,
    /// Commits on this branch the default branch hasn't, so there's a branch to review.
    commits_past_base: usize,
    /// The patches last read, uncommitted and for the branch: an open review is only given files
    /// again when they changed, since that starts its highlighting and picked lines over.
    patches: (String, Option<String>),
    collapsed: HashSet<Group>,
    items: Vec<Item>,
    selected: Option<String>,
    /// The files picked, by path, one or several.
    picked: Selection<String>,
    /// The menu a right click opened: the files it acts on, and where.
    menu: Option<(Vec<String>, Point<Pixels>)>,
    focus: FocusHandle,
    loaded: bool,
    /// Whether the branch's review is open, so it's read again along with the list.
    reviewing_branch: bool,
    /// The last staging that failed, until the next one works.
    problem: Option<String>,
    /// Conflicts a merge, rebase, cherry-pick or revert stopped on, while there are any.
    conflicts: Option<akyba_core::git::conflicts::Conflicts>,
    /// Another Mac's root this list shows, by the machine's key and the root's path there
    /// (Machines): git's state comes through the link, and staging and reverting go back there.
    linked: Option<(u64, String)>,
    /// The branch's review was asked for and opens when its patch comes (a linked list).
    opening_branch: bool,
}

impl EventEmitter<ChangesEvent> for ChangesView {}

impl ChangesView {
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    pub fn new(repo: &Path, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_empty(repo, cx);
        view.reload(cx);
        view
    }

    /// The Changes of another Mac's root (Machines): the same list, fed by its git state.
    pub fn linked(machine: u64, root: &str, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new_empty(Path::new(root), cx);
        view.linked = Some((machine, root.to_owned()));
        view.reload(cx);
        view
    }

    fn new_empty(repo: &Path, cx: &mut Context<Self>) -> Self {
        Self {
            repo: repo.to_owned(),
            files: Vec::new(),
            changes: HashMap::new(),
            commits_past_base: 0,
            patches: (String::new(), None),
            collapsed: HashSet::new(),
            items: Vec::new(),
            selected: None,
            picked: Selection::default(),
            menu: None,
            focus: cx.focus_handle(),
            loaded: false,
            reviewing_branch: false,
            problem: None,
            conflicts: None,
            linked: None,
            opening_branch: false,
        }
    }

    /// What the linked Mac said about this root: its git state, read there as this Mac reads its own.
    pub fn heard(&mut self, news: &crate::machines::RootNews, cx: &mut Context<Self>) {
        match news {
            crate::machines::RootNews::Git(state) => {
                let files = DiffFile::parse(&state.patch).unwrap_or_default();
                let changes = state.changes.iter().map(|change| (change.path.clone(), change.clone())).collect();
                let branch = state
                    .branch_patch
                    .as_ref()
                    .map(|patch| (patch.clone(), DiffFile::parse(patch).unwrap_or_default()));
                self.take(
                    state.patch.clone(),
                    files,
                    changes,
                    state.commits_past_base,
                    branch,
                    state.conflicts.clone(),
                    cx,
                );
            }
            crate::machines::RootNews::Failed(message) if self.loaded => {
                self.problem = Some(message.clone());
                cx.notify();
            }
            _ => {}
        }
    }

    /// Reads the changes again, off the main thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some((machine, root)) = self.linked.clone() {
            let ask = akyba_core::phone::protocol::FromPhone::GitState { root, branch: self.reviewing_branch };
            crate::machines::tell(machine, &ask, cx);
            return;
        }
        let repo = self.repo.clone();
        let branch_too = self.reviewing_branch;
        cx.spawn(async move |this, cx| {
            let (patch, files, changes, commits_past_base, branch, conflicts) = cx
                .background_spawn(async move {
                    let patch = git::patch(&repo, Scope::Uncommitted);
                    let files = DiffFile::parse(&patch).unwrap_or_default();
                    let changes: HashMap<String, Change> =
                        git::changes(&repo).into_iter().map(|change| (change.path.clone(), change)).collect();
                    let branch = branch_too.then(|| {
                        let patch = git::patch(&repo, Scope::Branch);
                        let files = DiffFile::parse(&patch).unwrap_or_default();
                        (patch, files)
                    });
                    let conflicts = akyba_core::git::conflicts::read(&repo);
                    (patch, files, changes, git::commits_past_base(&repo), branch, conflicts)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.take(patch, files, changes, commits_past_base, branch, conflicts, cx);
            });
        })
        .detach();
    }

    /// Shows what was read of git, here or on another Mac; an open review is given new files only
    /// when its patch changed.
    #[expect(clippy::too_many_arguments, reason = "what one read of git gives")]
    fn take(
        &mut self,
        patch: String,
        files: Vec<DiffFile>,
        changes: HashMap<String, Change>,
        commits_past_base: usize,
        branch: Option<(String, Vec<DiffFile>)>,
        conflicts: Option<akyba_core::git::conflicts::Conflicts>,
        cx: &mut Context<Self>,
    ) {
        self.files = files;
        self.changes = changes;
        self.commits_past_base = commits_past_base;
        self.conflicts = conflicts;
        self.loaded = true;
        self.rebuild_items();
        if patch != self.patches.0 {
            self.patches.0 = patch;
            cx.emit(ChangesEvent::Updated { files: self.files.clone(), scope: Scope::Uncommitted });
        }
        if let Some((patch, files)) = branch {
            if std::mem::take(&mut self.opening_branch) {
                let first = files.first().map(|file| file.path().to_string()).unwrap_or_default();
                self.patches.1 = Some(patch);
                cx.emit(ChangesEvent::Open { files, scope: Scope::Branch, path: first });
            } else if self.patches.1.as_ref() != Some(&patch) {
                self.patches.1 = Some(patch);
                cx.emit(ChangesEvent::Updated { files, scope: Scope::Branch });
            }
        }
        cx.notify();
    }

    fn group_of(&self, file: &DiffFile) -> Group {
        if self.is_conflicted(file) {
            return Group::Conflicted;
        }
        let untracked = self.changes.get(file.path().as_ref() as &str).is_some_and(|change| change.untracked);
        if untracked { Group::Untracked } else { Group::Tracked }
    }

    fn is_conflicted(&self, file: &DiffFile) -> bool {
        let path = file.path();
        self.conflicts.as_ref().is_some_and(|conflicts| conflicts.files.iter().any(|conflicted| *conflicted == *path))
    }

    fn files_in(&self, group: Group) -> Vec<usize> {
        (0..self.files.len()).filter(|index| self.group_of(&self.files[*index]) == group).collect()
    }

    fn rebuild_items(&mut self) {
        let mut items = Vec::new();
        for group in [Group::Conflicted, Group::Tracked, Group::Untracked] {
            let files = self.files_in(group);
            if files.is_empty() {
                continue;
            }
            items.push(Item::Header(group));
            if !self.collapsed.contains(&group) {
                items.extend(files.into_iter().map(Item::File));
            }
        }
        self.items = items;
        let order = self.order();
        self.picked.retain_in(&order);
    }

    /// A merge, rebase, cherry-pick or revert that stopped on conflicts: how many files, what
    /// stopped, and one action, which asks the agent working here (or a new one) to resolve them.
    /// Orange, as what needs you is; no fill, so the list under it stays the page.
    fn render_conflicts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let conflicts = self.conflicts.clone()?;
        let count = conflicts.files.len();
        let title = if count == 1 { "Conflicts in 1 file".to_owned() } else { format!("Conflicts in {count} files") };
        let orange = theme::color(color::ORANGE);
        let agent = crate::agents::agent_choice::current(cx);
        let message = conflicts.message();
        // The mark sits on the title's line, left of it; the words and the button start where the
        // title does.
        let mark_room = len(space::SPACE_2) + px(icon::SM);
        Some(
            div()
                .flex_none()
                .relative()
                .mx(len(space::SPACE_1))
                .mt(len(space::SPACE_2))
                .mb(len(space::SPACE_1))
                // What you see is SPACE_3 on all four sides, measured: the capitals sit 1.5px into
                // their line box, and the button's box ends 1px short of what it paints.
                .px(len(space::SPACE_3))
                .pt(px(6.5)) // off-scale: SPACE_3 less the capitals' 1.5px inside their line box
                .pb(px(9.)) // off-scale: SPACE_3 and the 1px the button paints past its box
                .flex()
                .flex_col()
                .gap(len(space::SPACE_1))
                .child(chrome::notice_outline(orange))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .flex_none()
                        .text_scale(text::LABEL)
                        .line_height(px(text::LABEL.line_height))
                        .font_weight(theme::name_weight())
                        .text_color(theme::word(color::ORANGE))
                        .child(chrome::icon("git-merge", icon::SM, orange))
                        .child(title),
                )
                .child(
                    div()
                        .flex_none()
                        .pl(mark_room)
                        .text_scale(text::META)
                        .line_height(px(text::META.line_height))
                        .text_color(theme::color(color::INK_MUTED))
                        .child(conflicts.said.clone()),
                )
                // The button spans the card inside its padding, from the mark's left edge to as far
                // from the right; its label cuts short with … when even that's too narrow (the
                // tooltip has it whole), so nothing runs past the card's edge.
                .child(div().flex().flex_none().min_w_0().pt(len(space::SPACE_2)).child({
                    let label = format!("Resolve with {}", agent.name());
                    let tip = label.clone();
                    chrome::button("resolve-conflicts", label, true)
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .tooltip(crate::chrome::tip_saying(tip))
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(ChangesEvent::Resolve { message: message.clone() })),
                        )
                }))
                .into_any_element(),
        )
    }

    /// Picks `paths` as ⌘-clicks would, and the right click's menu at `menu` (for spikes).
    pub fn pick_paths(&mut self, paths: &[String], menu: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        for path in paths {
            self.picked.toggle(path.clone());
        }
        if let Some(at) = menu {
            self.menu = Some((self.picked.in_order(&self.order()), at));
        }
        cx.notify();
    }

    /// The files' paths as the list shows them, for picking a range.
    fn order(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::File(index) => Some(self.files[*index].path().to_string()),
                Item::Header(_) => None,
            })
            .collect()
    }

    /// A click on a file: ⌘ and ⇧ pick, as in Finder; a plain one picks it and reviews it.
    fn click(&mut self, index: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(path) = self.files.get(index).map(|file| file.path().to_string()) else { return };
        if modifiers.platform {
            self.picked.toggle(path);
        } else if modifiers.shift {
            let order = self.order();
            self.picked.extend(path, &order);
        } else {
            self.picked.pick(path);
            self.open(index, cx);
        }
        cx.notify();
    }

    fn open_menu(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(index).map(|file| file.path().to_string()) else { return };
        let order = self.order();
        let targets = self.picked.for_menu(path, &order);
        self.menu = Some((targets, event.position));
        cx.notify();
    }

    fn pick(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some((targets, _)) = self.menu.take() else { return };
        self.act(action, targets, window, cx);
        cx.notify();
    }

    /// Stages, unstages, reverts, shows in Finder or copies `paths`.
    fn act(&mut self, action: &dyn Action, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let any = action.as_any();
        if any.is::<StagePicked>() {
            self.toggle_staged(paths, false, cx);
        } else if any.is::<UnstagePicked>() {
            self.toggle_staged(paths, true, cx);
        } else if any.is::<RevertPicked>() {
            self.ask_revert(paths, window, cx);
        } else if any.is::<crate::editor::files_view::ShowInFinder>() {
            crate::editor::files_view::show_in_finder(paths.iter().map(|path| self.repo.join(path)).collect(), cx);
        } else if any.is::<CopyPickedPaths>() {
            let text = paths.iter().map(|path| self.repo.join(path).display().to_string()).collect::<Vec<_>>();
            cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
        }
    }

    /// Reverts `paths` once asked, one question for them all: tracked files go back to the last
    /// commit, new ones to the Trash.
    fn ask_revert(&mut self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let title = match paths.as_slice() {
            [one] => format!("Revert {}?", one.rsplit('/').next().unwrap_or(one)),
            many => format!("Revert {} files?", many.len()),
        };
        let (untracked, tracked): (Vec<String>, Vec<String>) =
            paths.into_iter().partition(|path| self.changes.get(path.as_str()).is_some_and(|change| change.untracked));
        let cost = if tracked.len() + untracked.len() == 1 {
            if untracked.is_empty() {
                "Its changes are lost: it goes back to the last commit."
            } else {
                "It's new, so it moves to the Trash."
            }
        } else if untracked.is_empty() {
            "Their changes are lost: they go back to the last commit."
        } else {
            "Their changes are lost: tracked files go back to the last commit, new ones move to the Trash."
        };
        let (view, repo) = (cx.weak_entity(), self.repo.clone());
        let linked = self.linked.clone();
        crate::chrome::confirm(
            title,
            cost,
            "Revert",
            move |_, cx| {
                // Another Mac reverts its own, the same way.
                if let Some((machine, root)) = &linked {
                    let paths = tracked.iter().chain(&untracked).cloned().collect();
                    crate::machines::tell(
                        *machine,
                        &akyba_core::phone::protocol::FromPhone::Revert { root: root.clone(), paths },
                        cx,
                    );
                    let _ = view.update(cx, |this, cx| {
                        this.picked.clear();
                        cx.notify();
                    });
                    return;
                }
                let (view, repo, tracked, untracked) = (view.clone(), repo.clone(), tracked.clone(), untracked.clone());
                cx.spawn(async move |cx| {
                    let outcome = cx
                        .background_spawn(async move {
                            for path in &untracked {
                                let _ = crate::editor::files_view::trash(&repo.join(path));
                            }
                            git::discard(&repo, &tracked)
                        })
                        .await;
                    let _ = view.update(cx, |this, cx| {
                        this.problem = outcome.err().map(|problem| format!("Couldn't put the files back: {problem}."));
                        this.picked.clear();
                        this.reload(cx);
                    });
                })
                .detach();
            },
            window,
            cx,
        );
    }

    /// Whether any of `paths` has changes to stage, and whether any has staged ones: which of Stage
    /// and Unstage apply to them.
    fn stage_states(&self, paths: &[String]) -> (bool, bool) {
        paths
            .iter()
            .map(|path| self.changes.get(path.as_str()).map_or(Staged::No, |change| change.staged))
            .fold((false, false), |(no, yes), staged| (no || staged != Staged::Yes, yes || staged != Staged::No))
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (targets, position) = self.menu.as_ref()?;
        let (any_unstaged, any_staged) = self.stage_states(targets);
        let mut items: Vec<crate::shell::menu::Item> = Vec::new();
        if any_unstaged {
            items.push(Some(("square-plus", "Stage", Box::new(StagePicked))));
        }
        if any_staged {
            items.push(Some(("square-minus", "Unstage", Box::new(UnstagePicked))));
        }
        items.extend([Some(("rotate-ccw", "Revert", Box::new(RevertPicked) as Box<dyn Action>)), None]);
        // Another Mac's files aren't in this one's Finder.
        if self.linked.is_none() {
            items.push(Some(crate::editor::files_view::show_in_finder_item()));
        }
        let copy = if targets.len() > 1 { "Copy paths" } else { "Copy path" };
        items.push(Some(("files", copy, Box::new(CopyPickedPaths))));
        let view = cx.weak_entity();
        let pick = move |action: Box<dyn Action>, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.pick(action.as_ref(), window, cx));
        };
        let view = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        };
        Some(crate::shell::menu::render_at("changes-menu", items, *position, pick, dismiss, cx))
    }

    fn staged(&self, file: &DiffFile) -> Staged {
        self.changes.get(file.path().as_ref() as &str).map_or(Staged::No, |change| change.staged)
    }

    /// How much of `group` is staged: all of it, none, or some.
    fn group_staged(&self, group: Group) -> Staged {
        let states: Vec<Staged> = self.files_in(group).iter().map(|index| self.staged(&self.files[*index])).collect();
        if states.iter().all(|staged| *staged == Staged::Yes) {
            Staged::Yes
        } else if states.iter().all(|staged| *staged == Staged::No) {
            Staged::No
        } else {
            Staged::Partly
        }
    }

    /// Stages `paths`, or unstages them when they're all staged already.
    fn toggle_staged(&mut self, paths: Vec<String>, all_staged: bool, cx: &mut Context<Self>) {
        if let Some((machine, root)) = self.linked.clone() {
            let ask = akyba_core::phone::protocol::FromPhone::Stage { root, paths, on: !all_staged };
            crate::machines::tell(machine, &ask, cx);
            return;
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_spawn(async move {
                    if all_staged { git::unstage(&repo, &paths) } else { git::stage(&repo, &paths) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let what = if all_staged { "unstage" } else { "stage" };
                this.problem = outcome.err().map(|problem| format!("Couldn't {what}: {problem}."));
                this.reload(cx);
            });
        })
        .detach();
    }

    pub fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self.files.get(index) else { return };
        let path = file.path().to_string();
        self.selected = Some(path.clone());
        cx.emit(ChangesEvent::Open { files: self.files.clone(), scope: Scope::Uncommitted, path });
        cx.notify();
    }

    /// Opens the branch's whole diff as a review.
    fn review_branch(&mut self, cx: &mut Context<Self>) {
        self.reviewing_branch = true;
        if self.linked.is_some() {
            self.opening_branch = true;
            self.reload(cx);
            return;
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_spawn(async move { DiffFile::parse(&git::patch(&repo, Scope::Branch)).unwrap_or_default() })
                .await;
            let _ = this.update(cx, |_, cx| {
                let path = files.first().map(|file| file.path().to_string()).unwrap_or_default();
                cx.emit(ChangesEvent::Open { files, scope: Scope::Branch, path });
            });
        })
        .detach();
    }

    fn render_item(&self, item: Item, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Header(group) => self.render_header(group, cx),
            Item::File(index) => self.render_row(index, cx),
        }
    }

    fn render_header(&self, group: Group, cx: &mut Context<Self>) -> AnyElement {
        let files = self.files_in(group);
        let paths: Vec<String> = files.iter().map(|index| self.files[*index].path().to_string()).collect();
        let staged = self.group_staged(group);
        let collapsed = self.collapsed.contains(&group);
        div()
            .id(("group", group as usize))
            .w_full()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(px(ROW_HEIGHT))
            .pl(chrome::card_row_inset(space::SPACE_2))
            .pr(chrome::card_row_inset(space::SPACE_3))
            .cursor_pointer()
            .text_scale(text::META)
            .font_weight(theme::name_weight())
            .text_color(theme::color(color::INK_MUTED))
            .child(chrome::icon(
                if collapsed { "chevron-right" } else { "chevron-down" },
                icon::MD,
                theme::color(color::INK_FAINT),
            ))
            .child(div().flex_1().child(group.label()))
            .child(
                div()
                    .px(len(space::SPACE_2))
                    .rounded(theme::corner(radius::RADIUS_XS))
                    .bg(theme::fill_hover())
                    .font_family(akyba_design::font::MONO)
                    .text_scale(text::MICRO)
                    .child(files.len().to_string()),
            )
            .child(checkbox(("stage-group", group as usize), staged).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.toggle_staged(paths.clone(), staged == Staged::Yes, cx);
                },
            )))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.collapsed.remove(&group) {
                    this.collapsed.insert(group);
                }
                this.rebuild_items();
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let file = &self.files[index];
        let path = file.path().to_string();
        let (folder, name) = match path.rsplit_once('/') {
            Some((folder, name)) => (folder.to_owned(), name.to_owned()),
            None => (String::new(), path.clone()),
        };
        let selected = self.picked.contains(&path);
        let (icon, icon_color) = match file.status() {
            _ if self.is_conflicted(file) => ("git-merge", color::ORANGE),
            DiffFileStatus::Added => ("square-plus", color::TERM_GREEN),
            DiffFileStatus::Deleted => ("square-minus", color::RED),
            DiffFileStatus::Renamed | DiffFileStatus::Copied => ("square-arrow-right", color::AMBER_TEXT),
            DiffFileStatus::Conflicted => ("square-x", color::RED),
            _ => ("square-dot", color::AMBER_TEXT),
        };
        let staged = self.staged(file);
        div()
            .id(("change", index))
            .w_full()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(px(ROW_HEIGHT))
            .pl(chrome::card_row_inset(space::SPACE_2))
            .pr(chrome::card_row_inset(space::SPACE_3))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .when(selected, |row| row.bg(theme::fill_pressed()))
            .when(!selected, |row| row.hover(|s| s.bg(theme::fill_hover())))
            .child(chrome::icon(icon, icon::MD, theme::color(icon_color)))
            .child(
                chrome::row_words(div())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(len(space::SPACE_2))
                    .child(div().flex_none().text_color(chrome::row_name(selected)).child(name))
                    .child(div().min_w_0().truncate().text_color(theme::color(color::INK_FAINT)).child(folder)),
            )
            .child(stats(file.additions(), file.deletions()))
            .child(checkbox(("stage", index), staged).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_staged(vec![path.clone()], staged == Staged::Yes, cx);
            })))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_menu(index, event, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click(index, event.modifiers(), window, cx);
            }))
            .into_any_element()
    }

    /// The branch, and its whole diff as a review.
    fn render_footer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        // Only when there's something to review: work not yet committed, or commits of its own.
        (!self.files.is_empty() || self.commits_past_base > 0).then(|| {
            // An action, as the sidebar's rows are: its mark and words, lit under the pointer.
            // Its line and its row's fill run to the card's inner edges, as the lists' do.
            // Its row takes on the room above it, under the line, and below it, down to the line or
            // edge under the sidebar's content (the footer reaches past its box there, which is padded
            // by as much), so its fill, hover and click reach both while its words stay put.
            chrome::card_list(div())
                .flex_none()
                .mb(px(0.) - len(space::SPACE_1))
                .border_t_1()
                .border_color(crate::chrome::line::inside())
                .child(
                    div()
                        .id("review-branch")
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .h(px(akyba_design::size::ROW + space::SPACE_1 * 2.))
                        .py(len(space::SPACE_1))
                        .px(chrome::card_row_inset(space::SPACE_2))
                        .rounded(theme::corner(akyba_design::radius::RADIUS_SM))
                        .cursor_pointer()
                        .text_scale(text::LABEL)
                        .text_color(theme::color(color::INK))
                        .hover(|style| style.bg(theme::fill_hover()))
                        .child(chrome::icon("git-pull-request", icon::SM, theme::color(color::INK_MUTED)))
                        .child("Review this branch")
                        .tooltip(chrome::tip("Everything this branch changed, committed or not, as a review"))
                        .on_click(cx.listener(|this, _, _, cx| this.review_branch(cx))),
                )
        })
    }
}

/// A stage checkbox in the macOS manner: 14px, a quiet relative outline when off; when on, the
/// accent with a soft highlight along its top edge and a thin white tick (a dash when partly).
pub fn checkbox(id: impl Into<ElementId>, staged: Staged) -> gpui_kit::Stateful<gpui_kit::Div> {
    let on = staged != Staged::No;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(theme::corner(4.))
        .cursor_pointer()
        .when(on, |box_| {
            box_.bg(theme::color(color::BLUE_VIVID)).shadow(vec![gpui_kit::BoxShadow {
                color: theme::color(color::INK_ON_ACCENT).opacity(0.22),
                offset: gpui_kit::point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            }])
        })
        .when(!on, |box_| {
            box_.bg(theme::tone(tone::FAINT))
                .border_1()
                .border_color(crate::chrome::line::control())
                .hover(|s| s.bg(theme::fill_hover()))
        })
        .children(match staged {
            Staged::Yes => Some(chrome::icon("check", icon::XS, theme::color(color::INK_ON_ACCENT))),
            Staged::Partly => Some(chrome::icon("minus", icon::XS, theme::color(color::INK_ON_ACCENT))),
            Staged::No => None,
        })
}

/// `+12 −3`, in the diff's own colours.
pub fn stats(added: usize, removed: usize) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .gap(len(space::SPACE_1))
        .font_family(akyba_design::font::MONO)
        .text_scale(text::MICRO)
        .when(added > 0, |stats| {
            stats.child(div().text_color(theme::color(color::TERM_GREEN)).child(format!("+{added}")))
        })
        .when(removed > 0, |stats| stats.child(div().text_color(theme::color(color::RED)).child(format!("−{removed}"))))
}

impl Render for ChangesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = if self.loaded && self.files.is_empty() {
            div()
                .flex_1()
                .p(len(space::SPACE_4))
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK_MUTED))
                .child("Nothing uncommitted.")
                .into_any_element()
        } else {
            uniform_list(
                "changes",
                self.items.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|index| this.render_item(this.items[index], cx)).collect::<Vec<_>>()
                }),
            )
            // To the card's inner edges, so a row's fill is; its rows' padding keeps them lined up
            // with the tabs.
            .flex_1()
            .map(chrome::card_list)
            .into_any_element()
        };
        div()
            .id("changes-area")
            .key_context("Changes")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ClearPicked, _, cx| {
                this.picked.clear();
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .children(self.render_conflicts(cx))
            .child(list)
            .children(self.render_menu(cx))
            .children(self.problem.clone().map(|problem| {
                chrome::problem(problem)
                    .flex_none()
                    .px(len(space::SPACE_3))
                    .py(len(space::SPACE_2))
                    .text_scale(text::META)
            }))
            .children(self.render_footer(cx))
    }
}
