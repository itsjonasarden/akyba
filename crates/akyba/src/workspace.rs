//! The window's root: the title bar and the grid of terminal panes, each with tabs.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use akyba_bridge::{Bridge, HookCall};
use akyba_core::agents::Agent;
use akyba_core::agents::best_of;
use akyba_core::agents::conversation::PaneView;
use akyba_core::agents::limits::{self, Choice as CarryOn};
use akyba_core::agents::routines::Routine;
use akyba_core::agents::session_name::rename_for_prompt;
use akyba_core::agents::session_usage::{self, Tally, Tokens};
use akyba_core::agents::state::{AgentState, tab_title};
use akyba_core::agents::usage::Limit;
use akyba_core::agents::waiting::{self, Waiting};
use akyba_core::git;
use akyba_core::git::checks;
use akyba_core::git::multi_repo;
use akyba_core::git::overlap;
use akyba_core::git::pull_request::{self, ChecksState, PrState, PullRequest, ReviewNotes};
use akyba_core::git::recipe::{self, Source};
use akyba_core::git::worktree_include;
use akyba_core::git::worktrees::Worktree;
use akyba_core::grid::grid_scroll::{self, Side, Span};
use akyba_core::grid::layout::{Cell, CellId, Direction, Layout, RowId, TabId};
use akyba_core::grid::snapshot::{self, Snapshot};
use akyba_core::machines::identity::Identity;
use akyba_core::machines::ports;
use akyba_core::machines::servers::{self, Server, Service};
use akyba_core::machines::shared_env;
use akyba_core::phone::simulators::Simulator;
use akyba_core::tracker::{Choice, Scope, Ticket};
use akyba_design::{color, radius, shadow, space};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::{
    Action, AnyElement, AppContext as _, Bounds, ClickEvent, Context, CursorStyle, DragMoveEvent, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, PathPromptOptions, Pixels,
    Point, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, actions,
    div, point, prelude::FluentBuilder as _, px, relative,
};

use crate::chrome;
use crate::editor::editor_view::{CloseFiles, EditorView};
use crate::editor::files_view::{FilesEvent, FilesView};
use crate::editor::unsaved::{self, Unsaved};
use crate::git::changes_view::{ChangesEvent, ChangesView};
use crate::git::review_comments::{SendToAgent, Touched};
use crate::settings::{self, AppearanceSetting, Panels, Settings};
use crate::shell::menu;
use crate::shell::session::{self, ClosedRepo, SavedGrid, SavedGroup, SavedPage, SavedTab};
use crate::shell::status_bar::StatusBar;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::tracker;
use crate::tracker::clickup;
use crate::tracker::tickets_view::TicketsView;
use crate::{
    git::github, settings::view as settings_view, shell::dock, shell::menu_bar, shell::notify, shell::palette,
    tracker::ticket_picker,
};
use akyba_core::tracker::linked_actions::{self, Meant};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;
use std::sync::Arc;

mod accounts;
mod answers;
mod editor;
mod fakes;
mod grid;
mod groups;
mod limit_switch;
mod menus;
mod panes;
mod phone;
mod pull_requests;
mod remote;
mod review;
mod right_panel;
mod sidebar_room;
mod starting;
mod tickets;
mod titlebar;
mod workplaces;
mod worktrees;

actions!(
    akyba,
    [
        RemoteAllow,
        RemoteDeny,
        RemoteMaximize,
        RemoteClose,
        RemoteNewGroup,
        RemoteNewTerminal,
        NewTab,
        SplitRight,
        SplitDown,
        CloseTab,
        NextTab,
        PreviousTab,
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
        ToggleMaximize,
        SwitchPaneView,
        UseConversations,
        UseTerminals,
        EvenOutPanes,
        ToggleGridScroll,
        NextAttention,
        Paste,
        Copy,
        ToggleSidebar,
        ToggleEditor,
        OpenProject,
        OpenSettings,
        ShowDevices,
        SaveFile,
        OpenTicketPicker,
        FocusPane1,
        FocusPane2,
        FocusPane3,
        FocusPane4,
        FocusPane5,
        FocusPane6,
        FocusPane7,
        FocusPane8,
        FocusPane9,
        GoToFile,
        CommandPalette,
        ShowHistory,
        ShowSchema,
        ShowLineage,
        ShowProblems,
        ToggleTickets,
        TogglePullRequests,
        StartOnIssue,
        TextBigger,
        TextSmaller,
        TextReset,
        SetUpWorktree,
        StartApp,
        CreateRecipe,
        ShowWorktrees,
        CopyRepoPath,
        ShowRepoInFinder,
        CleanUpWorktrees,
        ShowWaiting,
        RunCheck,
        EditPrBody,
        SendFailedChecks,
        SendReviewComments,
        OpenPullRequest,
        ShowPictures,
        ChooseSimulator,
        ShowSimulator,
        SimulatorHome,
        SimulatorLock,
        SimulatorScreenshot,
        TypeIntoSimulator,
        ShowPreview,
        ShowContext,
        TeachRepo,
        SendToSeveral,
        BestOfN,
        CompareAttempts,
        SearchSessions,
        ShowRoutines,
        ShowAssistants,
        ShowPullRequests,
        NextGroup,
        PreviousGroup,
        RenameGroup,
        DeleteGroup,
        ToggleSortByState,
    ]
);

thread_local! {
    /// Every window's workspace, so app-wide shortcuts can find the one in front.
    static OPEN: std::cell::RefCell<Vec<(gpui_kit::AnyWindowHandle, gpui_kit::WeakEntity<Workspace>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `act` on the workspace of the window in front, if it has one: for shortcuts that arrive
/// while nothing in the window has the keyboard.
pub fn in_front(cx: &mut gpui_kit::App, act: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)) {
    let Some(front) = cx.active_window() else { return };
    let workspace = OPEN.with_borrow_mut(|open| {
        open.retain(|(_, workspace)| workspace.upgrade().is_some());
        open.iter().find(|(window, _)| *window == front).map(|(_, workspace)| workspace.clone())
    });
    if let Some(workspace) = workspace.and_then(|workspace| workspace.upgrade()) {
        let _ = front.update(cx, |_, window, cx| workspace.update(cx, |workspace, cx| act(workspace, window, cx)));
    }
}

/// Every open window and its workspace, for what spans windows (phones list every pane).
pub fn all() -> Vec<(gpui_kit::AnyWindowHandle, Entity<Workspace>)> {
    OPEN.with_borrow_mut(|open| {
        open.retain(|(_, workspace)| workspace.upgrade().is_some());
        open.iter().filter_map(|(window, workspace)| Some((*window, workspace.upgrade()?))).collect()
    })
}
/// A repo's tickets as a phone gets them: see [`Workspace::phone_tickets`].
pub struct PhoneTickets {
    /// The tracker's name, when one is connected.
    pub tracker: Option<String>,
    pub tickets: Vec<(Ticket, Option<TabId>)>,
    pub problem: Option<String>,
    pub loading: bool,
}

/// One pane, as a phone sees it.
pub struct PhonePane {
    pub tab: TabId,
    /// The repo whose grid holds it.
    pub repo: PathBuf,
    pub name: String,
    pub state: AgentState,
    pub agent: Option<Agent>,
    pub waiting: Option<Waiting>,
    /// What the pane's header shows beside it.
    pub details: akyba_core::phone::protocol::Details,
    pub view: Entity<TerminalView>,
}

/// Where a pane's agent keeps its conversation: Claude Code's transcript, or Codex's session id.
#[derive(Clone, PartialEq, Eq)]
pub enum SessionFile {
    Claude(PathBuf),
    Codex(String),
    Antigravity(PathBuf),
}

/// An automation's run in a pane: its id and time, whether its session has been tied to it yet,
/// and its fresh worktree with the commit it was made at.
type AutomationRun = (String, i64, bool, Option<(PathBuf, String)>);

/// A pane whose agent stopped at its account's limit, and who can carry on instead: what the
/// pane's strip says and offers. Never acted on without you.
pub struct LimitOffer {
    /// The account that ran out, by name, or its agent's when it's the only one.
    pub from: String,
    /// Which limit, in words: "5-hour limit".
    pub limit: String,
    /// How much of it is used, while it's only near: 90, say. None once it's reached.
    pub used: Option<u8>,
    /// The limit it's near and the mark it passed (90 or 95), to put the offer away by.
    near: Option<(String, Limit, u8)>,
    /// When it starts again, for "It resets …", when that's known.
    pub resets: Option<String>,
    resets_at: Option<i64>,
    /// Who can carry on (`akyba_core::agents::limits::who_can`): the same agent's other accounts first,
    /// then other agents. Empty when none can: the strip then only says what happened.
    pub to: Vec<CarryOn>,
}

impl LimitOffer {
    fn for_phone(self) -> akyba_core::phone::protocol::LimitOffer {
        akyba_core::phone::protocol::LimitOffer {
            from: self.from,
            limit: self.limit,
            used: self.used,
            resets: self.resets,
            to: self.to.into_iter().map(Into::into).collect(),
        }
    }
}

/// What the panes' limit offers remember: the ones put away, until the limit starts again (when
/// that's known) or the pane's agent does, and the pane whose list of accounts is open.
#[derive(Default)]
struct LimitOffers {
    dismissed: HashMap<TabId, Option<i64>>,
    /// The limit a pane's screen said was reached when its account's login changed: that login's,
    /// not the new one's.
    left_behind: HashMap<TabId, limits::Hit>,
    choosing: Option<TabId>,
}

/// Told the pane an agent started in, or none when it didn't start: what a phone waits on.
pub type Started = Box<dyn FnOnce(Option<TabId>, &mut gpui_kit::App)>;

/// A one-tap action a phone asks for on a pane, as the pane's header offers it.
pub enum PhoneAction {
    FixCi,
    SendReviewComments,
    SendCheckFailure(String),
    /// Runs a check in the pane's checkout by its name, or all of them.
    RunCheck(Option<String>),
    /// Asks the agent in the pane's checkout (or a new one) to resolve its conflicts, with this.
    ResolveConflicts(String),
    /// Carries on on another account of the same agent, by its id.
    ContinueOn(String),
    /// Puts the pane's limit offer away, as its Not now does.
    LimitNotNow,
}

/// The window in front when it's one of Akyba's own, else the first open: never an assistant's
/// window on the Mac (`assistants::floating`), which has no workspace.
pub fn front_window(cx: &gpui_kit::App) -> Option<gpui_kit::AnyWindowHandle> {
    let open = all();
    cx.active_window()
        .filter(|front| open.iter().any(|(window, _)| window == front))
        .or_else(|| open.first().map(|(window, _)| *window))
}

/// Runs `act` on the workspace of the window in front, else of the first window open, for what
/// happens on its own (a routine due). Whether there was one.
pub fn in_any(cx: &mut gpui_kit::App, act: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)) -> bool {
    let front = cx.active_window();
    let chosen = OPEN.with_borrow_mut(|open| {
        open.retain(|(_, workspace)| workspace.upgrade().is_some());
        open.iter().find(|(window, _)| Some(*window) == front).or(open.first()).cloned()
    });
    let Some((window, workspace)) = chosen else { return false };
    let Some(workspace) = workspace.upgrade() else { return false };
    window.update(cx, |_, window, cx| workspace.update(cx, |workspace, cx| act(workspace, window, cx))).is_ok()
}

/// Registers what actions do, for as long as they can be done: one that's off while a linked Mac's
/// repo shows (`linked_actions`) gets no handler, so the menu bar's line is off and nothing happens
/// to this Mac's repo hidden behind.
trait Offer: gpui_kit::InteractiveElement + Sized {
    fn offer<A: Action>(self, linked: bool, listener: impl Fn(&A, &mut Window, &mut gpui_kit::App) + 'static) -> Self {
        if linked_actions::offered(A::name_for_type(), linked) { self.on_action(listener) } else { self }
    }
}

impl<E: gpui_kit::InteractiveElement> Offer for E {}

/// What an action is called where people find it: in the command palette, else in Settings' shortcuts.
pub fn name_of(action: &str) -> Option<&'static str> {
    let command = commands().into_iter().find(|(_, _, known)| known.name() == action).map(|(name, ..)| name);
    let shortcut = || crate::settings::keymap::SHORTCUTS.iter().find(|known| (known.action)().name() == action);
    command.or_else(|| shortcut().map(|shortcut| shortcut.name))
}

/// Every command the command palette offers: its name, its icon, and the action it runs (whose
/// shortcut the palette shows).
pub fn commands() -> Vec<(&'static str, &'static str, Box<dyn gpui_kit::Action>)> {
    let mut commands: Vec<(&'static str, &'static str, Box<dyn gpui_kit::Action>)> = vec![
        ("Go to file", "search", Box::new(GoToFile)),
        ("New terminal", "plus", Box::new(NewTab)),
        ("Split right", "columns-2", Box::new(SplitRight)),
        ("Split down", "rows-2", Box::new(SplitDown)),
        ("Close terminal", "x", Box::new(CloseTab)),
        ("Next pane", "square-arrow-right", Box::new(NextTab)),
        ("Previous pane", "arrow-left", Box::new(PreviousTab)),
        ("Maximise the pane", "maximize-2", Box::new(ToggleMaximize)),
        ("Show the agent's terminal or its conversation", "message-square", Box::new(SwitchPaneView)),
        ("Agents show their conversation", "message-square", Box::new(UseConversations)),
        ("Agents show their terminal", "square-terminal", Box::new(UseTerminals)),
        ("Even out the panes", "columns-2", Box::new(EvenOutPanes)),
        ("Scroll panes sideways, on or off", "gallery-horizontal-end", Box::new(ToggleGridScroll)),
        ("Go to the next agent that needs you", "bot", Box::new(NextAttention)),
        ("Next group", "arrow-down", Box::new(NextGroup)),
        ("Previous group", "arrow-up", Box::new(PreviousGroup)),
        ("Rename the group", "pencil", Box::new(RenameGroup)),
        ("Delete the group", "trash", Box::new(DeleteGroup)),
        ("Sort panes by state, on or off", "list-filter", Box::new(ToggleSortByState)),
        ("Pull requests: start an agent on one", "git-pull-request", Box::new(ShowPullRequests)),
        ("Review this branch", "git-pull-request", Box::new(crate::review::ReviewBranch)),
        ("Back to agents", "arrow-left", Box::new(crate::review::BackToAgents)),
        ("New agent", "square-plus", Box::new(OpenTicketPicker)),
        ("Send to several agents", "send", Box::new(SendToSeveral)),
        ("Best of N: one task, several agents", "git-fork", Box::new(BestOfN)),
        ("Compare attempts", "git-compare", Box::new(CompareAttempts)),
        ("Search sessions and resume one", "text-search", Box::new(SearchSessions)),
        ("Automations: agents on a schedule", "calendar-clock", Box::new(ShowRoutines)),
        ("Assistants: they watch your sources and tell you what matters", "inbox", Box::new(ShowAssistants)),
        ("Show or hide the sidebar", "panel-left", Box::new(ToggleSidebar)),
        ("Show or hide the editor", "panel-top", Box::new(ToggleEditor)),
        ("Show or hide the side panel", "panel-right", Box::new(ToggleTickets)),
        ("Show or hide pull requests", "git-pull-request", Box::new(TogglePullRequests)),
        ("New agent on one of your issues", "square-plus", Box::new(StartOnIssue)),
        ("Bigger text in terminals and files", "zoom-in", Box::new(TextBigger)),
        ("Smaller text in terminals and files", "zoom-out", Box::new(TextSmaller)),
        ("Usual text size", "scan", Box::new(TextReset)),
        ("History", "git-branch", Box::new(ShowHistory)),
        ("Set up this worktree", "wrench", Box::new(SetUpWorktree)),
        ("Start the app", "play", Box::new(StartApp)),
        ("Create worktree recipe", "file-code", Box::new(CreateRecipe)),
        ("Worktrees", "folder-git", Box::new(ShowWorktrees)),
        ("Clean up worktrees", "trash", Box::new(CleanUpWorktrees)),
        ("Agents waiting for you", "bot", Box::new(ShowWaiting)),
        ("Run a check", "play", Box::new(RunCheck)),
        ("Edit the pull request's description", "git-pull-request", Box::new(EditPrBody)),
        ("Pictures of the app", "camera", Box::new(ShowPictures)),
        ("Simulator: the one this pane's agent can use", "smartphone", Box::new(ChooseSimulator)),
        ("Show the simulator", "smartphone", Box::new(ShowSimulator)),
        ("Simulator: Home", "house", Box::new(SimulatorHome)),
        ("Simulator: lock or wake", "lock", Box::new(SimulatorLock)),
        ("Simulator: screenshot to Downloads", "camera", Box::new(SimulatorScreenshot)),
        ("Simulator: type into the app", "keyboard", Box::new(TypeIntoSimulator)),
        ("Preview the app", "globe", Box::new(ShowPreview)),
        ("What the agent is told", "book-open", Box::new(ShowContext)),
        ("Teach the repository: keep a correction for every session", "sprout", Box::new(TeachRepo)),
        ("Database diagram", "database", Box::new(ShowSchema)),
        ("dbt lineage", "workflow", Box::new(ShowLineage)),
        ("Problems", "circle-x", Box::new(ShowProblems)),
        ("Save the file", "file-code", Box::new(SaveFile)),
        ("Close the other files", "x", Box::new(crate::editor::editor_view::CloseOtherFiles)),
        ("Close the files to the right", "x", Box::new(crate::editor::editor_view::CloseFilesToTheRight)),
        ("Close the files to the left", "x", Box::new(crate::editor::editor_view::CloseFilesToTheLeft)),
        ("Close the saved files", "x", Box::new(crate::editor::editor_view::CloseSavedFiles)),
        ("Close all files", "x", Box::new(crate::editor::editor_view::CloseAllFiles)),
        ("Add a repository", "folder", Box::new(OpenProject)),
        ("Settings", "settings", Box::new(OpenSettings)),
        ("Devices: connect a phone, iPad or another Mac", "monitor-smartphone", Box::new(ShowDevices)),
        ("Check for updates", "square-arrow-right", Box::new(crate::CheckForUpdates)),
        ("Keyboard shortcuts", "keyboard", Box::new(crate::shell::help::ShowShortcuts)),
        ("What's new in this version", "sparkles", Box::new(crate::shell::help::ShowWhatsNew)),
        ("Take the tour", "map", Box::new(crate::shell::help::TakeTour)),
        ("Getting started", "list-checks", Box::new(crate::shell::help::GettingStarted)),
        ("Documentation", "book-open", Box::new(crate::shell::help::OpenDocs)),
        ("Report a problem", "bug", Box::new(crate::shell::help::ReportProblem)),
    ];
    if !crate::shell::updates::offered() {
        commands.retain(|(_, _, action)| action.name() != crate::CheckForUpdates.name());
    }
    commands
}

impl Panels {
    /// The panels on screen: none while a pane is maximised, since it covers them all.
    fn on_screen(self, maximized: bool) -> Self {
        if maximized { Self { sidebar: false, editor: false, tickets: false } } else { self }
    }
}

#[derive(Clone, Copy)]
pub enum Placement {
    /// Wherever new panes go: the grid's first, or to the right of the focused one.
    New,
    Right,
    Down,
}

/// Tall enough that the title bar's outer controls sit 10px from the window's edges: 48 = 28 + 2 × 10.
const TITLEBAR_HEIGHT: f32 = akyba_design::size::TITLEBAR;

/// How tall the title bar's controls stand. They stand bare, in no track, so they fill the bar
/// but for the gap between cards above and below them, as far from the panes as the panes are
/// from each other.
fn titlebar_control() -> f32 {
    let akyba_design::TitleBar::Bare = chrome::look().title_bar;
    TITLEBAR_HEIGHT - 2. * chrome::pane_gap()
}
/// The room macOS's buttons take, from the window's gutter: the toolbar starts 12px after the
/// green one, as the buttons are 14px from the window's edge.
const TRAFFIC_LIGHTS_WIDTH: f32 = 66.0;
/// What the title bar needs beside the tabs and the counts: the window's buttons, the +, Automations,
/// New agent with its arrow, and the gaps between them.
const TITLEBAR_REST: f32 = 320.;
/// About how wide one count is with its words ("1 needs you").
const COUNT_WIDTH: f32 = 110.;

/// The title bar's tabs as they're made: this Mac's repos, then each linked Mac's.
#[derive(Default)]
struct RepoTabs {
    elements: Vec<AnyElement>,
    /// Which of them is the repo showing.
    selected: Option<usize>,
    /// About how wide they are together.
    width: f32,
}

impl RepoTabs {
    fn add(&mut self, width: f32, selected: bool, tab: impl IntoElement) {
        if selected {
            self.selected = Some(self.elements.len());
        }
        self.width += width;
        self.elements.push(tab.into_any_element());
    }
}
const TAB_HEIGHT: f32 = chrome::CONTROL_HEIGHT;
/// A tab's narrowest: its status, the start of its name and its ✕.
const TAB_MIN_WIDTH: f32 = 64.0;
/// No pane is dragged smaller than this share of its row or of the grid.
const MIN_SHARE: f32 = 0.08;
/// Programs a tab can close without asking, because nothing is lost.
const SHELLS: &[&str] = &["zsh", "-zsh", "bash", "-bash", "fish", "sh", "login"];

/// Coding agents, by the name of their program: what review comments may be pasted into.
const AGENTS: &[&str] = &["claude", "codex", "gemini", "opencode", "aider", "amp", "cursor-agent"];

/// A tab being dragged to another place in the grid.
#[derive(Clone)]
struct DraggedTab {
    tab: TabId,
    name: String,
}

impl Render for DraggedTab {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(len(space::SPACE_3))
            .h(len(TAB_HEIGHT))
            .flex()
            .items_center()
            .rounded(theme::corner(radius::RADIUS_SM))
            .bg(theme::fill_pressed())
            .border_1()
            .border_color(theme::color(color::BLUE))
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            .text_color(theme::color(color::INK))
            .font_family(akyba_design::look().sans)
            .child(self.name.clone())
    }
}

/// A group being dragged to another place in the sidebar's list, by its line there.
#[derive(Clone)]
struct DraggedGroup {
    index: usize,
    name: String,
}

impl Render for DraggedGroup {
    /// The row lifted off the list, on the surface of what floats, under the pointer.
    #[profiling::function]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        chrome::floating(div())
            .px(len(space::SPACE_2))
            .h(px(akyba_design::size::ROW))
            .min_w(px(akyba_design::size::CONTROL_LARGE_WIDTH))
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            .text_color(theme::color(color::INK))
            .font_family(akyba_design::look().sans)
            .child(chrome::icon("layers", icon::SM, theme::color(color::INK_MUTED)))
            .child(self.name.clone())
    }
}

/// Where each panel's divider sits: the sidebar's width, the editor's height and the side panel's
/// width, each as its group keeps it.
struct PanelSizes {
    sidebar: Entity<ResizableState>,
    editor: Entity<ResizableState>,
    side: Entity<ResizableState>,
}

impl PanelSizes {
    /// The sidebar's width, the editor's height and the side panel's width to begin with, and to
    /// go back to.
    const SIDEBAR: f32 = 270.;
    const EDITOR: f32 = 260.;
    const SIDE: f32 = 300.;

    fn new(cx: &mut gpui_kit::App) -> Self {
        Self {
            sidebar: cx.new(|_| ResizableState::default()),
            editor: cx.new(|_| ResizableState::default()),
            side: cx.new(|_| ResizableState::default()),
        }
    }

    /// A divider's look, which a double click puts back: panel `index` of `state` to `size`.
    fn handle(
        id: &'static str,
        state: &Entity<ResizableState>,
        index: usize,
        size: f32,
    ) -> gpui_kit::base::ResizeHandleRenderer {
        let state = state.downgrade();
        chrome::resettable_resize_handle(id, move |window, cx| {
            let _ = state.update(cx, |state, cx| state.resize_panel(index, px(size), window, cx));
        })
    }
}

/// A divider in the grid being dragged: between two rows, or between two cells of a row.
#[derive(Clone, Copy)]
enum GridDivider {
    Rows(usize),
    Cells(RowId, usize),
}

struct DividerPreview;

impl Render for DividerPreview {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct Workspace {
    /// The repos this window holds, in the sidebar's order. The first names the saved session.
    projects: Vec<PathBuf>,
    /// The selected repo: where new tabs and ticket worktrees go, and whose ticket settings apply.
    project: PathBuf,
    /// The group whose grid is showing: a repo's Ungrouped (the repo's own path) or a group made of
    /// its panes. Each has its own grid, as a browser tab has its own page.
    page: PathBuf,
    /// The grid showing.
    layout: Layout,
    /// The other groups' grids, put aside while another shows; their terminals keep running.
    pages: HashMap<PathBuf, Layout>,
    terminals: HashMap<TabId, Entity<TerminalView>>,
    /// Names typed by hand; they win over the terminal's own title.
    names: HashMap<TabId, String>,
    /// Tabs that changed into a state asking for the user while they looked elsewhere.
    unseen: HashSet<TabId>,
    /// The pane whose terminal has the keyboard, as of the last frame: the keyboard's ring goes there,
    /// not where the keyboard was last, so reading a file leaves no pane looking focused.
    keyboard_in: Option<TabId>,
    /// Panes in conversation mode, as they show: the conversation of each pane in front whose
    /// agent shows it, followed while it shows.
    conversations: HashMap<TabId, Entity<crate::agents::conversation_view::ConversationView>>,
    /// Panes switched by hand (their ⋯, ⌥⌘T) to the other view than the setting's.
    switched: HashSet<TabId>,
    /// A linked Mac's panes showing their conversation, by the Mac's key and the pane's id there.
    remote_conversations: HashMap<(u64, String), Entity<crate::agents::conversation_view::ConversationView>>,
    /// How far the grid has scrolled sideways, when its panes are wider together than the window.
    grid_scroll: ScrollHandle,
    /// Where the title bar's tabs are scrolled to, when there are more than fit.
    tabs_scroll: ScrollHandle,
    /// The tab brought into view last, how many there were and the room they had.
    tab_in_view: std::cell::Cell<(usize, usize, Pixels)>,
    /// `caffeinate`, keeping the Mac awake while agents work, when asked to.
    awake: Option<std::process::Child>,
    /// The sizes of the window's panels (the sidebar, the editor over the grid, the side panel),
    /// kept here so a double click on a divider can put it back where it began.
    panel_sizes: PanelSizes,
    /// The grid gliding to a pane being shown.
    grid_motion: Option<Task<()>>,
    /// The panes' sort by state, waiting for the states to settle (Sort panes by state).
    sort_due: Option<Task<()>>,
    renaming: Option<(TabId, Entity<InputState>)>,
    next_tab: u64,
    focus: FocusHandle,
    /// Which of the window's panels are showing.
    panels: Panels,
    settings: Settings,
    /// Where the Akyba plugin's hooks reach this window; `None` if it could not start.
    bridge: Option<Bridge>,
    /// The last name Akyba gave each tab's Claude session.
    session_names: HashMap<TabId, String>,
    /// The number on the Dock icon right now.
    badge: usize,
    /// Agents waiting for you, as last told to the menu bar.
    waiting: usize,
    /// The sidebar's tree and changes, per repository or worktree it has shown, so switching back
    /// is instant and each keeps watching its folder.
    roots: HashMap<PathBuf, RootViews>,
    /// The folder the sidebar shows: the project, or the checkout the focused pane's agent works in.
    root: PathBuf,
    /// Whether the sidebar follows the focused pane into the checkout its agent works in.
    follow_pane: bool,
    /// Where each pane's work is: its folder's checkout, or the worktree its agent went to.
    workplaces: HashMap<TabId, workplaces::Workplace>,
    trails: Option<workplaces::Trails>,
    /// Open files, in the top panel: the showing repo's.
    editor: Entity<EditorView>,
    /// The other repos' open files, put aside with their grids.
    editors: HashMap<PathBuf, Entity<EditorView>>,
    /// Along the window's foot: problems, the language server, the cursor, the branch.
    status_bar: Entity<StatusBar>,
    /// The assistant standing in the window's corner.
    corner: Entity<crate::assistants::corner::Corner>,
    /// Your tracker's tickets, on the right (made the first time it opens).
    tickets_view: Option<Entity<TicketsView>>,
    /// What the sidebar shows.
    sidebar_tab: SidebarTab,
    /// The agent's session running in each tab (whose, and its id), from its hooks, so a restart can
    /// offer to resume it.
    sessions: HashMap<TabId, (Agent, String)>,
    /// The agent Akyba started in each tab (by typing its command), or found running there, before
    /// any hook says more. Gone when the shell's prompt comes back.
    started: HashMap<TabId, Agent>,
    /// When Akyba started (or found) a tab's agent, in Unix seconds: a Codex session that began in
    /// its folder since then is its own.
    started_at: HashMap<TabId, i64>,
    /// The account each tab's agent was started on, by its id (`akyba_core::agents::accounts::MAIN` for the
    /// agent's own login).
    accounts: HashMap<TabId, String>,
    /// The account New agent picked for the next start of that agent, used up by it.
    next_account: Option<(Agent, String)>,
    /// The account on the linked Mac showing the next start there is on, by its id there (New
    /// agent's account choice on that Mac's repo); none: that Mac's default.
    remote_account: Option<(Agent, String)>,
    /// The agent (and account, when known) the next pane Akyba opens is for: its shell gets the
    /// account's folder in its environment, so nothing needs typing.
    opening_for: Option<(Agent, Option<String>)>,
    /// The agent and account each pane's shell was opened for.
    pane_accounts: HashMap<TabId, (Agent, String)>,
    limit_offers: LimitOffers,
    limit_moves: limit_switch::LimitMoves,
    /// What each pane last called you about, so it notifies once per change.
    called: HashMap<TabId, akyba_core::agents::state::Called>,
    /// Accounts being logged in, each in its own pane, by agent and account id.
    pub logging_in: HashMap<(Agent, String), TabId>,
    /// The account a login just landed for: its row in Settings says so, for a minute.
    pub just_logged_in: Option<(Agent, String)>,
    /// When each tab's foreground program was last looked up, to find an agent typed by hand without
    /// running `ps` on every title change.
    program_checked: HashMap<TabId, Instant>,
    /// Panes a routine started, until their session is known: the routine and its time.
    /// An automation's run in each pane until its session is known (its id and time), and the
    /// fresh worktree it made with the commit it was made at, until the pane closes: removed then,
    /// unless the run left work in it.
    routine_tabs: HashMap<TabId, AutomationRun>,
    /// The window's other repos the next agent also works in, picked in New agent.
    also_in: Vec<PathBuf>,
    /// For each pane in a worktree, the same work's worktrees in the window's other repos: their
    /// folders and their repos' names.
    links: HashMap<TabId, Vec<(PathBuf, String)>>,
    /// The tracker, when one is chosen and connected; no ticket shows otherwise.
    tracker: TrackerState,
    /// Where a dragged tab would land: a cell, and the side to split it on (`None`: into the cell).
    drop_target: Option<(CellId, Option<Direction>)>,
    /// The repository and branch each tab is in, read in the background.
    checkouts: HashMap<TabId, Checkout>,
    /// The pull request each tab works on, from `gh`: an open one naming its ticket, else the one last
    /// linked in it, else its branch's, else a merged or closed one naming its ticket.
    pull_requests: HashMap<TabId, PullRequest>,
    /// Whether the two above are being read, so refreshes don't pile up.
    checkout_refresh: Refresh,
    /// The checkouts whose env files have been shared with the main checkout's this session.
    env_shared: HashSet<PathBuf>,
    /// The servers running under each tab's shell (an agent's `pnpm dev`), by port.
    servers: HashMap<TabId, Vec<Server>>,
    /// This window's repos' Docker Compose services with ports on this Mac: shared by every tab.
    services: Vec<Service>,
    /// Whether the two above are being read.
    reading_servers: bool,
    /// Each checkout's first port (`AKYBA_PORT`), as its terminals were given it.
    ports: HashMap<PathBuf, u16>,
    /// For each pane's checkout, the others of its repository that change some of the same files.
    overlaps: std::collections::BTreeMap<PathBuf, Vec<(PathBuf, Vec<String>)>>,
    /// Whether they're being read.
    reading_overlaps: bool,
    /// Each tab's agent's last turn: its files before and after, to undo it.
    turns: HashMap<TabId, Turn>,
    /// Each tab's Claude session transcript, as its hooks name it.
    transcripts: HashMap<TabId, PathBuf>,
    /// What each tab's session used in the plan's current 5-hour window.
    spent: HashMap<TabId, Tokens>,
    /// Each tab's transcript as read so far, so the next read takes only what was added; `None`
    /// while a read has them.
    tallies: Option<HashMap<TabId, Tally>>,
    /// What each tab's agent waits for, from its hooks.
    waits: HashMap<TabId, Waiting>,
    /// The button menu that's open, if one is.
    open_menu: Option<OpenMenu>,
    /// The height the sidebar's growing sections had last frame, shared out again each frame.
    sidebar_room: sidebar_room::SidebarRoom,
    /// The menu a click outside just closed, and when: the click that closes a menu by landing on
    /// its own button must not open it again.
    menu_dismissed: Option<(OpenMenu, Instant)>,
    /// The group whose ⋯ a group's action was picked from, by its place in the sidebar's list;
    /// without one, the action is for the group showing.
    menu_group: Option<usize>,
    /// The checks run in each checkout, newest last: running ones have no outcome yet.
    check_runs: HashMap<PathBuf, Vec<CheckRun>>,
    /// What reviewers left open on each tab's pull request.
    review_notes: HashMap<TabId, ReviewNotes>,
    /// The iOS simulator each tab's agent may use, by its UDID and name: none until the person
    /// chooses one (Simulator, in the pane's ⋯), and a simulator belongs to one tab at a time.
    simulators: HashMap<TabId, (String, String)>,
    /// The simulators booted as last read, for the Simulator menu; `None` while they're read.
    booted_simulators: Option<Vec<Simulator>>,
    /// How many of each tab's simulator tool calls are under way: its chip is blue meanwhile.
    simulator_busy: HashMap<TabId, usize>,
    /// The simulator shown live in the right panel.
    sidebar_simulator: SidebarSimulator,
    /// The tabs a fresh simulator is being made for (New simulator), until it boots.
    making_simulator: HashSet<TabId>,
    /// The simulators Akyba made, by UDID: deleted when their pane closes.
    made_simulators: HashSet<String>,
    /// The groups the person made, of every repo here, in the order they were made.
    groups: Vec<Group>,
    /// The group each repo showed last, shown again when the repo is picked.
    last_group: HashMap<PathBuf, PathBuf>,
    /// Where the next work started from New agent goes: the group showing, or one of its own.
    next_work_in: Destination,
    /// Each repo's sections folded or opened against how they start (Groups and Files open).
    toggled_sections: HashMap<PathBuf, HashSet<&'static str>>,
    /// Where a right click on the repo's tab or on Files opened the repo's actions.
    repo_menu_at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// The Pull requests section, made once gh is known to be signed in, for the repo selected then.
    pull_requests_view: Option<Entity<crate::git::pull_requests_view::PullRequestsView>>,
    /// A linked Mac's repo showing in place of this Mac's, by the machine's key and the repo's id
    /// there (Machines).
    remote: Option<(u64, String)>,
    /// The linked Mac's pane last clicked (where its menu's actions go), and whether it waits for
    /// a permission, for its menu.
    remote_pane: Option<(String, bool)>,
    /// A linked Mac's pane shown alone, over the others.
    remote_maximized: Option<String>,
    /// The linked Mac's pane whose terminal has the keyboard, as of the last frame.
    remote_keyboard: Option<String>,
    /// The linked Mac's repo's tree, changes and editor, while it shows.
    linked: Option<LinkedRoot>,
    /// Linked Macs' repos shown before, kept while files in their editors have unsaved changes.
    linked_aside: Vec<LinkedRoot>,
    /// The linked Mac's group showing, by its id; none: its Ungrouped.
    remote_group: Option<String>,
    /// What's said under the linked Mac's pane in front, and what takes it away after a moment.
    linked_words: Option<(String, Task<()>)>,
    /// The Review page, and whether it's in front.
    reviewing: review::Reviewing,
}

/// A linked Mac's repo shown as this Mac's are (Machines): the same tree, changes list and editor,
/// fed by the link instead of this disk and git.
struct LinkedRoot {
    machine: u64,
    root: String,
    files: Entity<FilesView>,
    changes: Entity<ChangesView>,
    editor: Entity<EditorView>,
    pull_requests: Entity<crate::git::pull_requests_view::PullRequestsView>,
    /// The branch checked out there, once its git state has said.
    branch: Option<String>,
    _events: [Subscription; 5],
    /// Hands what the other Mac says about the root to the views.
    _news: Task<()>,
}

/// How many of a linked Mac's panes sit side by side before the next row starts.
const REMOTE_ACROSS: usize = 3;

/// A number that names a linked Mac's pane in element ids and menus.
fn remote_menu_id(pane: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pane.hash(&mut hasher);
    hasher.finish()
}

/// A card with one quiet line in its middle, where a linked Mac's panes would be.
fn remote_note(words: &str) -> AnyElement {
    chrome::card()
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK_MUTED))
                .child(words.to_owned()),
        )
        .into_any_element()
}

/// A linked Mac's repo as its tab shows it: what names it there, its name, and whether one of
/// its agents waits for you.
struct RemoteTab {
    id: String,
    name: String,
    waiting: Option<AgentState>,
    /// Its Mac is away: the tab stays while its repo shows, so where you are keeps its place.
    away: bool,
}

/// A check run in a checkout, and how it went (`None` while it runs).
struct CheckRun {
    name: String,
    command: String,
    log: PathBuf,
    outcome: Option<checks::Outcome>,
    /// Still news, so its pane's header shows it: until the agent changes files or the next check
    /// starts, and a passed one until you type in the pane.
    shown: bool,
}

/// An agent's turn, saved before and after (`akyba_core::grid::snapshot`), so its files can go back.
struct Turn {
    checkout: PathBuf,
    before: Option<Snapshot>,
    /// Once the turn has ended.
    after: Option<Snapshot>,
    /// What it changed.
    files: Vec<String>,
    undone: bool,
    /// Being undone or redone right now.
    busy: bool,
    /// What the last undo or redo said, or why it couldn't.
    said: Option<Result<String, String>>,
}

/// A background refresh: not running, running, or running with another asked for meanwhile (a new
/// tab, a folder change), to run once it's done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Refresh {
    Idle,
    Running,
    RunningStale,
}

/// The simulator shown live in the right panel's Simulator tab: the one of the last focused pane
/// that has one, unless it's pinned, so focusing a plain terminal keeps it in view.
#[derive(Default)]
struct SidebarSimulator {
    view: Option<Entity<crate::machines::simulator_view::SimulatorView>>,
    /// The pane whose simulator shows.
    tab: Option<TabId>,
    /// Kept on its simulator whichever pane has focus.
    pinned: bool,
    /// Put away with ×: the simulator keeps running, and Show the simulator brings it back.
    hidden: bool,
    /// The simulator being read for the view, so a render doesn't read it twice.
    reading: Option<String>,
}

/// A menu opened from a button (see `menu`): New agent's arrow, a pane's ⋯, or the repo's ⋯.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    NewAgent,
    Pane(CellId),
    Repo,
    /// A pane's pull request chip: what it is and how its checks went, then what can be done.
    PullRequest(CellId),
    /// A pane's review comment count: how many, then what can be done.
    Comments(CellId),
    /// A linked Mac's pane's ⋯, by its id's hash.
    RemotePane(u64),
    /// Which simulator a pane's agent may use, from its ⋯ or its simulator chip.
    Simulator(CellId),
    /// The checks run in a pane's checkout, from their chip in its header.
    Checks(CellId),
    /// A group's ⋯ in the sidebar, by its place in the list (its repo's Ungrouped first), this
    /// Mac's or a linked Mac's, whichever repo shows.
    Group(usize),
}

/// More ways to start agents, under New agent's arrow; from a pull request when `gh` is signed in.
fn new_agent_menu(github: bool) -> Vec<menu::Item> {
    vec![
        Some(("square-plus", "New agent", Box::new(OpenTicketPicker))),
        github.then(|| {
            ("git-pull-request", "From a pull request", Box::new(ShowPullRequests) as Box<dyn gpui_kit::Action>)
        }),
        Some(("square-terminal", "Open a terminal", Box::new(NewTab))),
        None,
        Some(("git-fork", "Best of N: one task, several agents", Box::new(BestOfN))),
        Some(("send", "Send to several agents", Box::new(SendToSeveral))),
        None,
        Some(("text-search", "Search sessions and resume one", Box::new(SearchSessions))),
        Some(("calendar-clock", "Automations: agents on a schedule", Box::new(ShowRoutines))),
        Some(("inbox", "Assistants", Box::new(ShowAssistants))),
    ]
}

/// What applies to one pane: its app, its checks, its pull request, what its agent is told.
/// `maximized`: the pane is maximised, so its line restores it; `pull_request`: it works on one,
/// so its description can be edited.
/// `view`: what a pane with an agent shows, so its line switches to the other.
fn pane_menu(maximized: bool, pull_request: bool, view: Option<PaneView>) -> Vec<menu::Item> {
    let maximize = if maximized { ("minimize-2", "Restore the pane") } else { ("maximize-2", "Maximise the pane") };
    let mut items: Vec<menu::Item> = vec![
        Some(("square-terminal", "New terminal", Box::new(NewTab))),
        Some(("square-plus", "New agent", Box::new(OpenTicketPicker))),
        Some((maximize.0, maximize.1, Box::new(ToggleMaximize))),
    ];
    if let Some(view) = view {
        let (icon, words) = match view {
            PaneView::Conversation => ("square-terminal", "Show the terminal"),
            PaneView::Terminal => ("message-square", "Show the conversation"),
        };
        items.push(Some((icon, words, Box::new(SwitchPaneView))));
    }
    items.extend::<Vec<menu::Item>>(vec![
        None,
        Some(("play", "Start the app", Box::new(StartApp))),
        Some(("globe", "Preview the app", Box::new(ShowPreview))),
        Some(("camera", "Pictures of the app", Box::new(ShowPictures))),
        Some(("smartphone", "Simulator", Box::new(ChooseSimulator))),
        Some(("list-checks", "Run a check", Box::new(RunCheck))),
        None,
    ]);
    // Only a pane working on a pull request has a description to edit.
    if pull_request {
        items.push(Some(("git-pull-request", "Edit the pull request's description", Box::new(EditPrBody))));
    }
    let rest: Vec<menu::Item> = vec![
        Some(("wrench", "Set up this worktree", Box::new(SetUpWorktree))),
        None,
        Some(("book-open", "What the agent is told", Box::new(ShowContext))),
        Some(("sprout", "Teach the repository: keep a correction", Box::new(TeachRepo))),
    ];
    items.extend(rest);
    items
}

/// What applies to the repo the sidebar shows, on a right click on its tab or on Files: new files,
/// its worktrees, its history, and its database diagram and dbt lineage when it has them.
fn repo_menu(schema: bool, lineage: bool) -> Vec<menu::Item> {
    let mut items: Vec<menu::Item> = vec![
        Some(("file-plus", "New file", Box::new(crate::editor::files_view::NewFile))),
        Some(("folder-plus", "New folder", Box::new(crate::editor::files_view::NewFolder))),
        None,
        Some(("copy", "Copy path", Box::new(CopyRepoPath))),
        Some(("folder-open", "Show in Finder", Box::new(ShowRepoInFinder))),
        None,
        Some(("folder-git", "Worktrees", Box::new(ShowWorktrees))),
        Some(("trash", "Clean up worktrees", Box::new(CleanUpWorktrees))),
        Some(("git-compare", "Compare attempts", Box::new(CompareAttempts))),
        Some(("file-code", "Create worktree recipe", Box::new(CreateRecipe))),
        None,
        Some(("git-branch", "History", Box::new(ShowHistory))),
    ];
    if schema {
        items.push(Some(("database", "Database diagram", Box::new(ShowSchema))));
    }
    if lineage {
        items.push(Some(("workflow", "dbt lineage", Box::new(ShowLineage))));
    }
    items
}

/// A branch checked out in a repository (or worktree), named by its top folder.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Checkout {
    root: PathBuf,
    branch: String,
}

/// A group the person made of a repo's panes. Its grid sits among the repos' own, keyed by
/// `group_key`.
#[derive(Clone)]
struct Group {
    key: PathBuf,
    repo: PathBuf,
    name: String,
}

/// How wide a pane's limit strip must be for its button to name the account it continues on.
const LIMIT_STRIP_WIDE: f32 = 460.; // off-scale: the message and the long button side by side

thread_local! {
    /// Each limit strip's width when it was last drawn, by its pane.
    static LIMIT_STRIP_WIDTHS: std::cell::RefCell<HashMap<u64, f32>> = std::cell::RefCell::new(HashMap::new());
}

/// Made-up session names for screenshots' made-up agents.
const FAKE_SESSIONS: [&str; 11] = [
    "Tour skips missing stops",
    "Pick the release notes",
    "Studio simulator taps",
    "Dock badge count",
    "Dev server",
    "Setup skips ready agents",
    "Hints show once",
    "Linked Mac's pull requests",
    "Relay reconnects",
    "Pair by code",
    "Download button",
];

/// Where work started from New agent goes.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Destination {
    /// The group showing.
    #[default]
    GroupShowing,
    /// A group of its own, named after the work.
    NewGroup,
}

/// Where a group's grid is kept: a name inside its repo's path that no folder has, so grids stay
/// keyed by path, a repo's Ungrouped by the repo itself.
fn group_key(repo: &Path, number: u64) -> PathBuf {
    repo.join(format!(".akyba-group-{number}"))
}

/// What a tab's pull request can be found from.
struct TabSources {
    tab: TabId,
    dir: PathBuf,
    /// The pull request last linked in the tab's terminal.
    link: Option<String>,
    /// The ticket the tab is named after.
    ticket: Option<String>,
    /// The pull request the tab is named after ("241", "#241", "PR 241").
    number: Option<u64>,
}

/// What finds a pull request, so tabs that share one ask `gh` once.
#[derive(Clone, PartialEq, Eq, Hash)]
enum PrLookup {
    Link(String),
    Branch(Checkout),
    Number(PathBuf, u64),
    Commit(PathBuf, String),
}

/// The branch each tab is on, and the pull request each works on: the one it's named after, else an
/// open one whose title or branch names its ticket, else the one last linked in it (the agent opened
/// it, or you pasted it), else its branch's (or, on no branch, the one ending at its commit), else a
/// merged or closed one that names its ticket. Slow: runs `git` and `gh`.
fn read_checkouts(
    tabs: Vec<TabSources>,
) -> (HashMap<TabId, Checkout>, HashMap<TabId, PullRequest>, HashMap<TabId, ReviewNotes>) {
    let mut checkouts = HashMap::new();
    let mut pull_requests = HashMap::new();
    let mut found: HashMap<PrLookup, Option<PullRequest>> = HashMap::new();
    let mut for_tickets: HashMap<(PathBuf, String), Option<PullRequest>> = HashMap::new();
    // Panes in one checkout share its branch and commit: git is asked once per checkout, not per
    // pane.
    let mut branches: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut heads: HashMap<PathBuf, Option<String>> = HashMap::new();
    for sources in tabs {
        let toplevel = git::toplevel(&sources.dir);
        let checkout = toplevel.clone().and_then(|root| {
            let branch = branches.entry(root.clone()).or_insert_with(|| git::branch(&root)).clone();
            branch.map(|branch| Checkout { root, branch })
        });
        let root = toplevel.clone().unwrap_or_else(|| sources.dir.clone());
        let mut look = |lookup: PrLookup| {
            found
                .entry(lookup.clone())
                .or_insert_with(|| match &lookup {
                    PrLookup::Link(link) => github::pull_request(&root, link),
                    PrLookup::Branch(checkout) => github::pull_request(&checkout.root, &checkout.branch),
                    PrLookup::Number(root, number) => github::pull_request(root, &number.to_string()),
                    PrLookup::Commit(root, commit) => github::pull_request_for_commit(root, commit),
                })
                .clone()
        };
        // Named after a pull request: that one, whatever the agent links or checks out.
        if let Some(pull_request) = sources
            .number
            .filter(|_| toplevel.is_some())
            .and_then(|number| look(PrLookup::Number(root.clone(), number)))
        {
            if let Some(checkout) = checkout {
                checkouts.insert(sources.tab, checkout);
            }
            pull_requests.insert(sources.tab, pull_request);
            continue;
        }
        // A review checked out at the pull request's commit, on no branch.
        let detached = toplevel.as_ref().filter(|_| checkout.is_none()).and_then(|root| {
            let head = heads.entry(root.clone()).or_insert_with(|| git::head(root)).clone();
            head.map(|commit| PrLookup::Commit(root.clone(), commit))
        });
        // An open pull request that names the tab's ticket (in its title or branch) wins even over a
        // link, so a link to some other pull request the agent mentions in passing doesn't take the
        // tab's chip. A merged or closed one only counts when nothing else is found.
        let for_ticket = sources.ticket.filter(|_| checkout.is_some()).and_then(|ticket| {
            for_tickets
                .entry((root.clone(), ticket.clone()))
                .or_insert_with(|| github::pull_request_for_ticket(&root, &ticket))
                .clone()
        });
        let ticket_open = for_ticket.clone().filter(|pr| matches!(pr.state, PrState::Open | PrState::Draft));
        let pull_request = ticket_open
            .or_else(|| sources.link.and_then(|link| look(PrLookup::Link(link))))
            .or_else(|| checkout.clone().and_then(|checkout| look(PrLookup::Branch(checkout))))
            .or_else(|| detached.and_then(&mut look))
            .or(for_ticket);
        if let Some(checkout) = checkout {
            checkouts.insert(sources.tab, checkout);
        }
        if let Some(pull_request) = pull_request {
            pull_requests.insert(sources.tab, pull_request);
        }
    }
    // Where open pull requests are deployed, once each; a deployment wins over a check's link.
    let mut previews: HashMap<u64, Option<pull_request::Preview>> = HashMap::new();
    for (tab, pr) in &mut pull_requests {
        if !matches!(pr.state, PrState::Open | PrState::Draft) {
            continue;
        }
        let Some(root) = checkouts.get(tab).map(|checkout: &Checkout| checkout.root.clone()) else { continue };
        let found = previews.entry(pr.number).or_insert_with(|| github::deployment_preview(&root, pr)).clone();
        if found.is_some() {
            pr.preview = found;
        }
    }
    // What reviewers left open, for open pull requests only, once each.
    let mut notes_of: HashMap<u64, Option<ReviewNotes>> = HashMap::new();
    let notes = pull_requests
        .iter()
        .filter(|(_, pr)| matches!(pr.state, PrState::Open | PrState::Draft))
        .filter_map(|(tab, pr)| {
            let root = checkouts.get(tab).map(|checkout: &Checkout| checkout.root.clone())?;
            let found = notes_of.entry(pr.number).or_insert_with(|| github::review_notes(&root, pr)).clone()?;
            (found.count() > 0).then_some((*tab, found))
        })
        .collect();
    (checkouts, pull_requests, notes)
}

/// One tracker the window is connected to, or connecting.
#[derive(Default)]
pub struct Connection {
    pub kind: tracker::Kind,
    /// The tracker, once connected.
    pub tracker: Option<Arc<dyn tracker::Tracker>>,
    /// Who the connection belongs to, once checked.
    pub account: Option<String>,
    /// The last thing that went wrong with it, shown in Settings.
    pub problem: Option<String>,
    /// Checking what was typed in.
    pub busy: bool,
    /// What a repo's scope can keep to in it, once read.
    pub choices: Option<Vec<Choice>>,
}

impl Connection {
    /// Its name, for its messages ("Checking with Jira…").
    pub fn name(&self) -> &'static str {
        self.tracker.as_ref().map_or(self.kind.name(), |tracker| tracker.name())
    }
}

/// The window's trackers and their tickets: any number connected at once, their tickets together.
#[derive(Default)]
pub struct TrackerState {
    /// One per tracker connected or connecting, by kind.
    pub connections: Vec<Connection>,
    /// Open tickets assigned to you in every tracker and every repo's scope together, refreshed
    /// every minute: what a pane's ticket and the phone are found in.
    pub tickets: Vec<Ticket>,
    /// Each repo's tickets, as far as its scopes reach.
    pub by_project: HashMap<PathBuf, Vec<Ticket>>,
    pub loading: bool,
}

/// What one refresh read from one tracker: each repo's tickets, all of them once, what a scope
/// can keep to, and the first thing that went wrong.
struct Fetched {
    by_project: HashMap<PathBuf, Vec<Ticket>>,
    all: Vec<Ticket>,
    choices: Option<Vec<Choice>>,
    problem: Option<String>,
}

/// Reads each repo's tickets from one tracker with one call per distinct reach. Blocks.
fn fetch_tickets(tracker: &dyn tracker::Tracker, scopes: Vec<(PathBuf, Scope)>, want_choices: bool) -> Fetched {
    let keeps_to_repo = tracker.keeps_to_repo();
    let mut fetched: HashMap<tracker::Reach, Result<Vec<Ticket>, String>> = HashMap::new();
    let mut by_project = HashMap::new();
    let mut problem = None;
    for (project, scope) in scopes {
        let repo = keeps_to_repo
            .then(|| git::origin_url(&project).and_then(|url| akyba_core::git::github_issues::repo_of_remote(&url)))
            .flatten();
        let reach = tracker::Reach { scope, repo };
        match fetched.entry(reach).or_insert_with_key(|reach| tracker.my_tickets(reach)) {
            Ok(tickets) => {
                by_project.insert(project, tickets.clone());
            }
            Err(why) => {
                problem.get_or_insert_with(|| why.clone());
            }
        }
    }
    let mut all: Vec<Ticket> = Vec::new();
    for ticket in fetched.into_values().flatten().flatten() {
        if !all.iter().any(|seen| seen.same(&ticket)) {
            all.push(ticket);
        }
    }
    let choices = want_choices.then(|| tracker.choices().unwrap_or_default());
    Fetched { by_project, all, choices, problem }
}

impl TrackerState {
    /// Whether any tracker is connected.
    pub fn connected(&self) -> bool {
        self.live().next().is_some()
    }

    /// Whether more than one is: lists then say which tracker each ticket is from.
    pub fn several(&self) -> bool {
        self.live().nth(1).is_some()
    }

    /// The connected trackers.
    pub fn live(&self) -> impl Iterator<Item = &Connection> {
        self.connections.iter().filter(|connection| connection.tracker.is_some())
    }

    /// `kind`'s connection, connected or connecting.
    pub fn get(&self, kind: tracker::Kind) -> Option<&Connection> {
        self.connections.iter().find(|connection| connection.kind == kind)
    }

    fn entry(&mut self, kind: tracker::Kind) -> &mut Connection {
        if let Some(at) = self.connections.iter().position(|connection| connection.kind == kind) {
            return &mut self.connections[at];
        }
        self.connections.push(Connection { kind, ..Connection::default() });
        self.connections.sort_by_key(|connection| connection.kind);
        self.connections.iter_mut().find(|connection| connection.kind == kind).expect("just added")
    }

    /// `project`'s tickets; all of them before a refresh has read each repo's (the demo's).
    pub fn tickets_for(&self, project: &Path) -> &[Ticket] {
        self.by_project.get(project).map_or(&self.tickets, Vec::as_slice)
    }

    /// Who's being asked, for "Checking with …": the one tracker, or all of them.
    pub fn name(&self) -> &'static str {
        let mut live = self.live();
        match (live.next(), live.next()) {
            (Some(only), None) => only.name(),
            _ => "your trackers",
        }
    }

    /// The first thing that went wrong in any of them.
    pub fn problem(&self) -> Option<&str> {
        self.connections.iter().find_map(|connection| connection.problem.as_deref())
    }

    /// What the trackers call their two groupings, for the filter's headings: the one tracker's
    /// own words ("Space" and "List"; "Project" and "Type" in Jira), or plain ones for several.
    pub fn grouping_names(&self) -> (&'static str, &'static str) {
        let mut live = self.live().filter_map(|connection| connection.tracker.as_ref());
        match (live.next(), live.next()) {
            (Some(only), None) => (only.group_name(), only.list_name()),
            _ => ("Group", "List"),
        }
    }
}

/// What the sidebar shows for one folder.
struct RootViews {
    files: Entity<FilesView>,
    changes: Entity<ChangesView>,
    /// Whether it describes a database (Prisma or SQL migrations), for the diagram's button.
    has_schema: bool,
    /// The branch checked out there, for the sidebar's header.
    branch: Option<String>,
    /// The dbt project in it, for the lineage graph's button.
    dbt_project: Option<PathBuf>,
    _events: [Subscription; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Files,
    Changes,
}

/// The settings every window shares: the editor's (read by each editor as it draws) and the
/// terminals'.
/// Whether Settings → General keeps panes sorted by state, for the View menu's tick, which is drawn
/// without a window to ask.
pub static SORT_PANES_BY_STATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn apply_app_settings(settings: &Settings, cx: &mut gpui_kit::App) {
    use std::sync::atomic::Ordering;
    if SORT_PANES_BY_STATE.swap(settings.sort_panes_by_state, Ordering::Relaxed) != settings.sort_panes_by_state {
        crate::set_menus(cx);
    }
    crate::shell::login::apply(settings.open_at_login);
    crate::shell::updates::set_automatic(settings.check_for_updates);
    cx.set_global(settings.editor.clone());
    akyba_terminal::view::OPTION_AS_META.store(settings.terminal.option_as_meta, Ordering::Relaxed);
    akyba_terminal::view::COPY_ON_SELECT.store(settings.terminal.copy_on_select, Ordering::Relaxed);
    akyba_terminal::view::OPEN_LINKS_WITH_CLICK.store(settings.terminal.open_links_with_click, Ordering::Relaxed);
    akyba_terminal::element::set_line_spacing(settings.terminal.line_spacing.multiple());
    cx.refresh_windows();
}

thread_local! {
    /// How many agents work in each window, for quitting to ask about.
    static WORKING: std::cell::RefCell<HashMap<gpui_kit::WindowId, usize>> = std::cell::RefCell::new(HashMap::new());
}

/// Quits, asking first about files with unsaved changes in any window, then while agents work.
pub fn quit_asking(cx: &mut gpui_kit::App) {
    // A shortcut or a menu's line gets here while its window is being updated: the question waits
    // until it's free.
    cx.defer(|cx| {
        let open = all();
        let files: Vec<Unsaved> = open.iter().flat_map(|(_, workspace)| workspace.read(cx).unsaved_files(cx)).collect();
        let front = cx.active_window().filter(|front| open.iter().any(|(window, _)| window == front));
        let Some(window) = front.or_else(|| open.first().map(|(window, _)| *window)).filter(|_| !files.is_empty())
        else {
            return quit_asking_agents(cx);
        };
        // Quit from the Dock or the menu bar, Akyba may be behind: the question would go unseen.
        let forward = !crate::spike::is_automated();
        if forward {
            cx.activate(true);
        }
        let _ = window.update(cx, |_, window, cx| {
            if forward {
                window.activate_window();
            }
            unsaved::ask(files, false, |_, cx| cx.defer(quit_asking_agents), window, cx);
        });
    });
}

/// Whether `window` can close now. With unsaved changes in it, it asks, and closes once answered.
pub fn may_close(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut gpui_kit::App) -> bool {
    let files = workspace.read(cx).unsaved_files(cx);
    if files.is_empty() {
        return true;
    }
    unsaved::ask(
        files,
        false,
        |window, _| {
            unsaved::count(window, 0);
            window.remove_window();
        },
        window,
        cx,
    );
    false
}

/// Asks before closing a repository in a window, in Akyba's own dialog: `title` the question
/// ("Close acme-web?"), `line` what happens to its panes when it has any, then Cancel and Close
/// project. Return closes it, as Close project does; Escape cancels.
fn ask_close_project(
    title: String,
    line: Option<String>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
    confirmed: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    let confirmed = std::rc::Rc::new(confirmed);
    window.open_dialog(cx, move |dialog, _, _| {
        let (on_click, on_return) = (confirmed.clone(), confirmed.clone());
        let words = div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).children(line.clone());
        let buttons = div().flex().justify_end().child(chrome::button_group(
            space::SPACE_3,
            [
                chrome::button("close-project-cancel", "Cancel", false)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
                chrome::button("close-project", "Close project", true).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    on_click(window, cx);
                }),
            ],
        ));
        let above = if line.is_some() { chrome::Above::Words } else { chrome::Above::Edge };
        let content = chrome::over_buttons(words, above, buttons);
        chrome::question(dialog, title.clone(), akyba_design::size::DIALOG_SMALL, content).on_ok(
            move |_, window, cx| {
                on_return(window, cx);
                true
            },
        )
    });
}

/// Quits, asking first while agents work (Settings → General → Ask before quitting while agents work).
fn quit_asking_agents(cx: &mut gpui_kit::App) {
    let working: usize = WORKING.with_borrow(|working| working.values().sum());
    if working == 0 || !crate::settings::load().ask_before_quitting {
        unsaved::quit(cx);
        return;
    }
    let Some(window) = front_window(cx) else {
        unsaved::quit(cx);
        return;
    };
    let question = if working == 1 {
        "Quit while an agent works?".to_owned()
    } else {
        format!("Quit while {working} agents work?")
    };
    let _ = window.update(cx, |_, window, cx| {
        let answer = window.prompt(
            gpui_kit::PromptLevel::Warning,
            &question,
            Some("They stop when Akyba quits, and resume when it opens again."),
            &["Quit", "Cancel"],
            cx,
        );
        cx.spawn(async move |cx| {
            if answer.await == Ok(0) {
                cx.update(unsaved::quit);
            }
        })
        .detach();
    });
}

/// The Akyba plugin that Claude sessions in Akyba's panes load: inside Akyba.app
/// (`Contents/Resources/plugin`), else `plugin/` in this repository when run from source.
pub fn plugin_dir() -> Option<PathBuf> {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|macos| macos.join("../Resources/plugin")))
        .and_then(|dir| dir.canonicalize().ok());
    std::env::var_os("AKYBA_PLUGIN_DIR")
        .map(PathBuf::from)
        .or(bundled)
        .or_else(|| Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugin")).canonicalize().ok())
        .filter(|dir| dir.join(".claude-plugin/plugin.json").is_file())
}

/// Starts the hook bridge on a socket only this Akyba instance uses.
fn start_bridge() -> Option<(Bridge, async_channel::Receiver<HookCall>)> {
    let path = std::env::temp_dir().join(format!(
        "{}-{}.sock",
        akyba_core::channel::Channel::current().slug(),
        std::process::id()
    ));
    match Bridge::start(&path) {
        Ok(started) => Some(started),
        Err(error) => {
            eprintln!("akyba: hooks can't reach this window ({error}); agent states come from the terminal only");
            None
        }
    }
}

/// A pane's ticket: its status in the tracker's own colour, opening the ticket.
fn ticket_chip(cell: CellId, ticket: &Ticket) -> impl IntoElement {
    let url = ticket.url.clone();
    div()
        .id(("ticket-chip", cell.key()))
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(TAB_HEIGHT))
        .px(len(space::SPACE_3))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::META)
        .font_weight(theme::name_weight())
        .text_color(theme::color(color::INK_MUTED))
        .hover(|s| s.bg(theme::fill_hover()))
        .child(ticket_picker::status_dot(ticket))
        .child(ticket.status.clone())
        .tooltip(chrome::tip_saying(format!("{}: {}. Click to open it in the browser", ticket.key, ticket.title)))
        .on_click(move |_, _, _| {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        })
}

/// Opens `url` in the browser, from a menu line.
fn open_url(url: String) -> impl Fn(&mut Window, &mut gpui_kit::App) + 'static {
    move |_, _| {
        let _ = std::process::Command::new("open").arg(&url).spawn();
    }
}

/// A menu line's quiet mark: an icon in muted ink.
fn faint(name: &'static str) -> impl IntoElement {
    chrome::icon(name, icon::SM, theme::color(color::INK_MUTED))
}

/// With `AKYBA_STATE_LOG=<file>`, notes each hook that arrives beside the terminal's own state log.
fn log_hook(call: &HookCall) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("AKYBA_STATE_LOG") else { return };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let kind = call.field("notification_type").or_else(|| call.field("agent_type")).unwrap_or_default();
        let _ = writeln!(file, "{}.{:03} hook event {} {kind}", at.as_secs(), at.subsec_millis(), call.event());
    }
}

/// A pull request's icon and its colour, wherever it shows (the header, the pane's ⋯): open green,
/// or red once its checks failed; draft grey, merged purple, closed red with GitHub's crossed icon.
fn pull_request_icon(pr: &PullRequest) -> (&'static str, akyba_design::Token) {
    pull_request_look(pr.state, pr.checks.state())
}

/// The rule `pull_request_icon` follows, from a pull request's state and its checks: the sidebar's
/// Pull requests reads it too.
pub(crate) fn pull_request_look(state: PrState, checks: Option<ChecksState>) -> (&'static str, akyba_design::Token) {
    match state {
        PrState::Open if checks == Some(ChecksState::Failed) => ("git-pull-request", color::RED),
        PrState::Open => ("git-pull-request", color::TERM_GREEN),
        PrState::Draft => ("git-pull-request-draft", color::INK_FAINT),
        PrState::Merged => ("git-merge", color::TERM_MAGENTA),
        PrState::Closed => ("git-pull-request-closed", color::RED),
    }
}

/// A pull request's checks in words: how many passed, which run, which failed.
fn checks_in_words(pr: &PullRequest) -> Option<String> {
    let s = |count: usize| if count == 1 { "" } else { "s" };
    Some(match pr.checks.state()? {
        ChecksState::Passed => format!("{} check{} passed", pr.checks.passed, s(pr.checks.passed)),
        ChecksState::Running => format!("Checks running: {}", pr.checks.running.join(", ")),
        ChecksState::Failed => format!(
            "{} check{} failed: {}",
            pr.checks.failed.len(),
            s(pr.checks.failed.len()),
            pr.checks.failed.iter().map(|check| check.name.as_str()).collect::<Vec<_>>().join(", ")
        ),
    })
}

/// A pane's pull request: its icon in the colour of its state and its number. The checks show only as
/// the icon turning red when they failed; the tooltip says them in words. A click opens it on GitHub
/// at once; a right click opens its menu (`pressed` while it's open): what failed, then sending it
/// to the agent.
fn pull_request_chip(cell: CellId, pr: &PullRequest, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (icon, state_color) = pull_request_icon(pr);
    let checks = checks_in_words(pr).map(|words| format!("\n{words}")).unwrap_or_default();
    let tip =
        format!("Open pull request #{} · right-click for more\n{} · {}{checks}", pr.number, pr.state.label(), pr.title);
    let url = pr.url.clone();
    div()
        .id(("pr-chip", cell.key()))
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_1))
        .h(len(TAB_HEIGHT))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::META)
        .font_weight(theme::name_weight())
        .text_color(theme::color(color::INK_MUTED))
        .hover(|s| s.bg(theme::fill_hover()))
        .when(pressed, |chip| chip.bg(theme::fill_pressed()))
        .child(chrome::icon(icon, icon::MD, theme::color(state_color)))
        // The number stays grey: the icon says the state, and turns red when checks failed.
        .child(format!("#{}", pr.number))
        .tooltip(crate::chrome::tip_saying(tip))
        .on_click(move |_, _, _| {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        })
}

/// While the pane's pull request's checks fail: a quiet wrench right after its chip that sends what
/// failed to the agent, as the chip's menu does, so the fix is one click away. Gone otherwise.
fn fix_checks_button(
    cell: CellId,
    tab: TabId,
    pr: &PullRequest,
    cx: &mut Context<Workspace>,
) -> Option<gpui_kit::AnyElement> {
    if pr.checks.state() != Some(ChecksState::Failed) {
        return None;
    }
    let names = pr.checks.failed.iter().map(|check| check.name.as_str()).collect::<Vec<_>>().join(", ");
    let tip = format!("Send the failed checks to the agent\n{names}");
    Some(
        chrome::icon_button(("fix-checks", cell.key()), "wrench", true)
            .size(len(TAB_HEIGHT))
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this, _, window, cx| this.fix_ci(tab, window, cx)))
            .into_any_element(),
    )
}

/// Where the pane's pull request is deployed: its icon, opening it (the tooltip says which), or the
/// same icon faint while it deploys.
fn preview_chip(cell: CellId, pr: &PullRequest) -> Option<impl IntoElement> {
    let preview = pr.preview.clone()?;
    let tip = match &preview.url {
        Some(url) => format!("Open the preview ({}): {url}", preview.name),
        None => format!("Deploying the preview ({})…", preview.name),
    };
    let tint = if preview.ready { color::INK_MUTED } else { color::INK_FAINT };
    Some(
        div()
            .id(("preview-chip", cell.key()))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(len(TAB_HEIGHT))
            .rounded(theme::corner(radius::RADIUS_SM))
            .when(preview.url.is_some(), |chip| chip.cursor_pointer().hover(|s| s.bg(theme::fill_hover())))
            .child(chrome::icon("external-link", icon::SM, theme::color(tint)))
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(move |_, _, _| {
                if let Some(url) = &preview.url {
                    let _ = std::process::Command::new("open").arg(url).spawn();
                }
            }),
    )
}

/// This pane's worktree changes files another worktree also changes: they'll meet at merge time.
/// Read-only: what to do about it is a decision, not a click.
fn overlap_chip(cell: CellId, others: &[(PathBuf, Vec<String>)]) -> impl IntoElement {
    let count: usize = others.iter().map(|(_, files)| files.len()).sum();
    let mut tip = String::from("Other worktrees change the same files, so merging both will meet here:");
    for (other, files) in others {
        let name =
            other.file_name().map_or_else(|| other.display().to_string(), |name| name.to_string_lossy().into_owned());
        let shown: Vec<&str> = files.iter().take(8).map(String::as_str).collect();
        let more =
            if files.len() > shown.len() { format!(" and {} more", files.len() - shown.len()) } else { String::new() };
        let _ = write!(tip, "\n\n{name}: {}{more}", shown.join(", "));
    }
    div()
        .id(("overlap-chip", cell.key()))
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_1))
        .h(len(TAB_HEIGHT))
        .px(len(space::SPACE_2))
        .text_scale(text::META)
        .font_weight(theme::name_weight())
        .text_color(theme::color(color::INK_MUTED))
        .child(chrome::icon("triangle-alert", icon::SM, theme::color(color::AMBER_TEXT)))
        .child(count.to_string())
        .tooltip(crate::chrome::tip_saying(tip))
}

/// The strip under a linked Mac's pane while files are on their way to it, as the limit's is: what
/// and how far, with a ✕ to stop it, or why they weren't sent.
fn render_transfer(key: u64, pane: &str, cx: &gpui_kit::App) -> Option<AnyElement> {
    use crate::machines::transfer::Shown;
    let shown = crate::machines::get(key, cx)?.transfers.get(pane)?.shown.as_ref()?;
    let (words, tip) = match shown {
        Shown::Sending { what, percent } => {
            (div().child(format!("Sending {what}, {percent}%")).into_any_element(), "Stop sending")
        }
        Shown::Failed(why) => (chrome::problem(why.clone()).into_any_element(), "Dismiss"),
        Shown::Note(note) => (div().child(note.clone()).into_any_element(), "Dismiss"),
    };
    let pane_id = pane.to_owned();
    let stop = move |_: &ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| {
        crate::machines::transfer::stop(key, &pane_id, cx);
    };
    Some(strip(("transfer-stop", remote_menu_id(pane)), words, tip, stop))
}

/// A strip of a pane's own under its terminal, below a hairline as the limit's: what's said, and a ✕.
fn strip(
    id: impl Into<gpui_kit::ElementId>,
    words: impl IntoElement,
    tip: &'static str,
    put_away: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .border_t_1()
        .border_color(chrome::line::inside())
        // No room after the ✕, which stands under the pane's own.
        .pl(len(space::SPACE_2))
        .py(len(space::SPACE_1))
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK_MUTED))
        .child(div().flex_1().min_w_0().child(words))
        .child(chrome::icon_button(id, "x", true).tooltip(chrome::tip(tip)).on_click(put_away))
        .into_any_element()
}

/// What a pane says when its repo has no recipe yet.
fn no_recipe() -> String {
    format!(
        "Akyba couldn't tell how this repository is set up or started. Add {} to the repository, for example:\n  {{ \"setup\": [\"pnpm install\"], \"run\": {{ \"web\": \"pnpm dev\" }} }}",
        recipe::FILE
    )
}

/// What a pane says before steps Akyba guessed.
fn guessed() -> String {
    "Akyba guessed these steps from the repository's files. \"Create worktree recipe\" (⇧⌘P) saves them to adjust and commit."
        .to_owned()
}

/// Where in a pane a dragged tab lands: within a quarter of an edge splits the pane on that side,
/// anywhere further in moves the tab into the pane (`None`).
fn drop_side(bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<Direction> {
    let x = f32::from(at.x - bounds.origin.x) / f32::from(bounds.size.width).max(1.);
    let y = f32::from(at.y - bounds.origin.y) / f32::from(bounds.size.height).max(1.);
    let edges = [(x, Direction::Left), (1. - x, Direction::Right), (y, Direction::Up), (1. - y, Direction::Down)];
    let (distance, side) =
        edges.into_iter().fold((f32::MAX, Direction::Left), |best, edge| if edge.0 < best.0 { edge } else { best });
    (distance < 0.25).then_some(side)
}

/// The blue preview of where a dropped tab goes: half the pane on a side, or the whole pane.
fn drop_preview(side: Option<Direction>) -> impl IntoElement {
    let preview = div()
        .absolute()
        .rounded(theme::corner(radius::RADIUS_SM))
        .bg(theme::color(color::BLUE_VIVID).opacity(0.14))
        .border_2()
        .border_color(theme::color(color::BLUE).opacity(0.7));
    match side {
        Some(Direction::Left) => preview.top_0().left_0().h_full().w(relative(0.5)),
        Some(Direction::Right) => preview.top_0().right_0().h_full().w(relative(0.5)),
        Some(Direction::Up) => preview.top_0().left_0().w_full().h(relative(0.5)),
        Some(Direction::Down) => preview.bottom_0().left_0().w_full().h(relative(0.5)),
        None => preview.top_0().left_0().size_full(),
    }
}

/// The grid's panes across it, as `grid_scroll` measures them.
struct GridGeometry {
    /// How wide the window onto the grid is.
    viewport: f32,
    /// How far the grid has scrolled left, and how far it can.
    scroll: f32,
    max: f32,
    panes: Vec<(CellId, Span)>,
}

impl GridGeometry {
    fn span_of(&self, cell: CellId) -> Option<Span> {
        self.panes.iter().find(|(id, _)| *id == cell).map(|(_, span)| *span)
    }
}

/// What a pane adds to its terminal's columns: the panel's padding and the well's inset.
const PANE_FRAME: f32 = 28.;
/// Frames of a glide, at about 60 a second.
const GLIDE_STEPS: u16 = 10;
/// How long after the last sideways scroll the grid settles on a pane's edge: longer than the
/// gaps between a swipe's events and its momentum's, short enough to feel like part of the swipe.
const SETTLE_AFTER_MS: u64 = 140;

use crate::chrome::state_color;

fn status_dot(state: AgentState) -> impl IntoElement {
    chrome::state_mark(state)
}

/// Moves the divider after `index` to `at` (0–1 across the container), keeping both neighbours
/// above the minimum share.
fn move_divider(sizes: &[f32], index: usize, at: f32) -> Vec<f32> {
    let total: f32 = sizes.iter().sum();
    let before: f32 = sizes[..index].iter().sum();
    let pair = sizes[index] + sizes[index + 1];
    let minimum = total * MIN_SHARE;
    let first = (at * total - before).clamp(minimum, (pair - minimum).max(minimum));
    let mut next = sizes.to_vec();
    next[index] = first;
    next[index + 1] = pair - first;
    next
}

/// Shares the space of the two neighbours of the divider after `index` evenly between them,
/// leaving the others as they are.
fn even_divider(sizes: &[f32], index: usize) -> Vec<f32> {
    let half = f32::midpoint(sizes[index], sizes[index + 1]);
    let mut next = sizes.to_vec();
    next[index] = half;
    next[index + 1] = half;
    next
}

/// The name of the program in the foreground of a terminal, e.g. `zsh` or `claude`.
fn process_name(pid: i32) -> Option<String> {
    let output = std::process::Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let name = name.rsplit('/').next().unwrap_or(&name).to_owned();
    (!name.is_empty()).then_some(name)
}

/// The strip under a pane's header that speaks of its account's limit: its own, under a hairline as the
/// editor's is, and as tall with a button as without.
fn limit_strip() -> gpui_kit::Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .border_t_1()
        .border_color(chrome::line::inside())
        .pl(len(space::SPACE_2))
        // Below it, the panel's own gap before the terminal is as much.
        .pt(len(space::SPACE_1))
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK_MUTED))
}

impl Workspace {
    /// What changes outside Akyba without telling it, read again on timers: the tracker's tickets,
    /// branches and pull requests, and the servers panes run.
    fn keep_fresh(window: &mut Window, cx: &mut Context<Self>) {
        // A linked Mac's panes are this Mac's size only while this window is in front.
        cx.observe_window_activation(window, |this, window, cx| {
            if this.remote.is_some() {
                crate::machines::in_front(window.is_window_active(), cx);
            }
        })
        .detach();
        // Following the system: redraw when macOS switches between light and dark.
        cx.observe_window_appearance(window, |this, _, cx| {
            if this.settings.appearance == AppearanceSetting::System {
                theme::apply(&this.settings, cx);
            }
        })
        .detach();
        // The trackers connected, with what was saved for each, turn tickets on; what was saved is
        // read off the main thread. Settings from before there was a choice mean ClickUp when a
        // ClickUp token is saved.
        cx.spawn_in(window, async move |this, cx| {
            let chosen = this.update(cx, |this, _| this.settings.trackers.clone()).ok().flatten();
            let remembered = chosen.is_some();
            let saved = cx
                .background_spawn(async move {
                    let kinds = chosen.unwrap_or_else(|| {
                        if clickup::token().is_some() { vec![tracker::Kind::ClickUp] } else { Vec::new() }
                    });
                    kinds
                        .into_iter()
                        .filter_map(|kind| {
                            let connected = kind.saved()?;
                            let account = connected.account().ok();
                            Some((kind, connected, account))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !remembered {
                    let kinds: Vec<tracker::Kind> = saved.iter().map(|(kind, _, _)| *kind).collect();
                    this.change_settings(|settings| settings.trackers = Some(kinds), cx);
                }
                for (kind, connected, account) in saved {
                    // A tracker set up meanwhile (the demo's) stays.
                    let connection = this.tracker.entry(kind);
                    if connection.tracker.is_none() {
                        connection.tracker = Some(connected);
                        connection.account = account;
                    }
                }
                if this.tracker.connected() {
                    // The Tickets panel waits for a tracker before it reopens: without one, it's
                    // empty.
                    if this.settings.panels.tickets {
                        this.open_tickets(window, cx);
                    } else {
                        this.refresh_tickets(cx);
                    }
                }
            });
            // Statuses change in the trackers; a minute is fresh enough and far under their rate
            // limits.
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(60)).await;
                if this.update(cx, Workspace::refresh_tickets).is_err() {
                    break;
                }
            }
        })
        .detach();
        // Branches change inside panes without telling Akyba, and pull requests change on GitHub;
        // a minute is fresh enough and far under GitHub's rate limit.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                if this
                    .update(cx, |this, cx| {
                        this.look_again();
                        this.refresh_checkouts(cx);
                        this.refresh_spent(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self::follow_agents(window, cx);
        // Servers start and stop without telling anyone. Reading them runs `ps`, `lsof` and
        // `docker ps` (which wakes Docker's VM), so every ten seconds: current enough for a chip.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(10)).await;
                if this.update(cx, Workspace::refresh_servers).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    #[expect(clippy::too_many_lines, reason = "the window's state, one field to a line")]
    pub fn new(project: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::keep_fresh(window, cx);
        // Pane sizes change by dragging, which saves nothing on its own; quitting saves them, and
        // that this window was open, so the next start opens it again.
        cx.on_app_quit(|this, cx| {
            this.delete_made_simulators();
            this.save_session(cx);
            this.remember_panels(cx);
            session::remember_open_window(&this.projects[0]);
            // Saves are written in the background: the last ones land before the app goes.
            settings::flush();
            async {}
        })
        .detach();
        let (bridge, calls) = start_bridge().unzip();
        if let Some(calls) = calls {
            Self::listen(calls, cx);
        }
        let roots = HashMap::from([(project.clone(), Self::root_views(&project, window, cx))]);
        let editor = Self::new_editor(window, cx);
        let handle = window.window_handle();
        let weak = cx.weak_entity();
        OPEN.with_borrow_mut(|open| open.push((handle, weak)));
        let status_bar = {
            let (editor, workspace) = (editor.clone(), cx.weak_entity());
            cx.new(|cx| StatusBar::new(editor, workspace, &project, cx))
        };
        let saved_settings = settings::load();
        let corner = cx.new(|cx| crate::assistants::corner::Corner::new(window, cx));
        Self {
            status_bar,
            corner,
            tickets_view: None,
            sidebar_tab: SidebarTab::Files,
            sessions: HashMap::new(),
            started: HashMap::new(),
            program_checked: HashMap::new(),
            started_at: HashMap::new(),
            accounts: HashMap::new(),
            next_account: None,
            remote_account: None,
            opening_for: None,
            pane_accounts: HashMap::new(),
            limit_offers: LimitOffers::default(),
            limit_moves: limit_switch::LimitMoves::default(),
            called: HashMap::new(),
            logging_in: HashMap::new(),
            just_logged_in: None,
            routine_tabs: HashMap::new(),
            also_in: Vec::new(),
            links: HashMap::new(),
            tracker: TrackerState::default(),
            checkouts: HashMap::new(),
            drop_target: None,
            pull_requests: HashMap::new(),
            checkout_refresh: Refresh::Idle,
            env_shared: HashSet::new(),
            servers: HashMap::new(),
            services: Vec::new(),
            reading_servers: false,
            ports: HashMap::new(),
            overlaps: std::collections::BTreeMap::new(),
            reading_overlaps: false,
            turns: HashMap::new(),
            transcripts: HashMap::new(),
            spent: HashMap::new(),
            tallies: Some(HashMap::new()),
            waits: HashMap::new(),
            open_menu: None,
            sidebar_room: sidebar_room::SidebarRoom::default(),
            menu_dismissed: None,
            menu_group: None,
            review_notes: HashMap::new(),
            simulators: HashMap::new(),
            booted_simulators: None,
            simulator_busy: HashMap::new(),
            sidebar_simulator: SidebarSimulator::default(),
            making_simulator: HashSet::new(),
            made_simulators: HashSet::new(),
            groups: Vec::new(),
            last_group: HashMap::new(),
            next_work_in: Destination::default(),
            repo_menu_at: None,
            toggled_sections: HashMap::new(),
            pull_requests_view: None,
            remote: None,
            remote_pane: None,
            remote_maximized: None,
            remote_keyboard: None,
            linked: None,
            linked_aside: Vec::new(),
            remote_group: None,
            linked_words: None,
            reviewing: review::Reviewing::default(),
            check_runs: HashMap::new(),
            roots,
            root: project.clone(),
            // Off to begin with: the sidebar stays on the repo until you ask it to follow panes.
            follow_pane: saved_settings.follow_pane,
            workplaces: HashMap::new(),
            trails: Some(workplaces::Trails::default()),
            editor,
            editors: HashMap::new(),
            projects: vec![project.clone()],
            page: project.clone(),
            project,
            layout: Layout::default(),
            pages: HashMap::new(),
            terminals: HashMap::new(),
            names: HashMap::new(),
            unseen: HashSet::new(),
            keyboard_in: None,
            conversations: HashMap::new(),
            switched: HashSet::new(),
            remote_conversations: HashMap::new(),
            grid_scroll: ScrollHandle::new(),
            tabs_scroll: ScrollHandle::new(),
            tab_in_view: std::cell::Cell::default(),
            awake: None,
            panel_sizes: PanelSizes::new(cx),
            grid_motion: None,
            sort_due: None,
            renaming: None,
            next_tab: 0,
            focus: cx.focus_handle(),
            panels: Panels { tickets: false, ..saved_settings.panels },
            settings: saved_settings,
            bridge,
            session_names: HashMap::new(),
            badge: 0,
            waiting: 0,
        }
    }

    /// Whether a pane of this Mac's is maximised over the panels. A linked Mac's is only over its grid,
    /// and one of this Mac's hidden behind it covers nothing.
    fn covered(&self) -> bool {
        self.remote.is_none() && self.layout.maximized.is_some()
    }

    /// Restores the pane that covers the panels, when one does.
    fn uncover(&mut self) -> bool {
        let covered = self.covered();
        if covered {
            self.layout.maximized = None;
        }
        covered
    }

    /// The sidebar's button and shortcut (⌘B). A maximised pane covers the sidebar, so asking for
    /// it then restores the pane and shows it, rather than toggling something unseen.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.toggle_review_panel(akyba_core::review::room::Side::Sidebar, cx) {
            return;
        }
        self.panels.sidebar = self.uncover() || !self.panels.sidebar;
        self.remember_panels(cx);
        cx.notify();
    }

    /// A tree and a changes list for `root`. A file picked in the tree opens in the editor; a new
    /// git state makes the changes list read again.
    fn root_views(root: &Path, window: &mut Window, cx: &mut Context<Self>) -> RootViews {
        let files = cx.new(|cx| FilesView::new(root, cx));
        let changes = cx.new(|cx| ChangesView::new(root, cx));
        let files_events = {
            let (changes, folder) = (changes.clone(), root.to_owned());
            cx.subscribe_in(&files, window, move |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::Open(path) => this.open_file(path, window, cx),
                FilesEvent::GitChanged => {
                    changes.update(cx, ChangesView::reload);
                    this.status_bar.update(cx, StatusBar::refresh);
                    Self::read_branch(&folder, cx);
                }
                FilesEvent::Changed(paths) => {
                    // Another branch, which may change no file.
                    if paths.iter().any(|path| path.ends_with("HEAD")) {
                        this.status_bar.update(cx, StatusBar::refresh);
                        Self::read_branch(&folder, cx);
                    }
                    // A file open in a repo out of sight is kept current too.
                    for editor in std::iter::once(&this.editor).chain(this.editors.values()) {
                        editor.update(cx, |editor, cx| editor.files_changed(paths, window, cx));
                    }
                }
            })
        };
        let changes_events = Self::follow_changes(&changes, window, cx);
        Self::read_branch(root, cx);
        // Whether there's a schema to draw is a walk of the folder: off the main thread.
        let folder = root.to_owned();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn({
                    let folder = folder.clone();
                    async move {
                        // Only when there's something to draw: SQL files alone (a dbt project's
                        // models) aren't a schema.
                        let schema = !akyba_core::editor::schema::find_sources(&folder).is_empty()
                            && !akyba_core::editor::schema::load(&folder).tables.is_empty();
                        (schema, akyba_core::editor::dbt::find_projects(&folder).into_iter().next())
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(views) = this.roots.get_mut(&folder) {
                    (views.has_schema, views.dbt_project) = found;
                    cx.notify();
                }
            });
        })
        .detach();
        RootViews {
            files,
            changes,
            branch: None,
            has_schema: false,
            dbt_project: None,
            _events: [files_events, changes_events],
        }
    }

    /// The views of the folder the sidebar shows.
    fn current_root(&self) -> &RootViews {
        self.roots.get(&self.root).or_else(|| self.roots.get(&self.project)).expect("the project's views exist")
    }

    /// Reads the branch checked out in `root` for the sidebar's header, off the main thread.
    fn read_branch(root: &Path, cx: &mut Context<Self>) {
        let root = root.to_owned();
        cx.spawn(async move |this, cx| {
            let folder = root.clone();
            let branch = cx.background_spawn(async move { git::branch(&folder) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(views) = this.roots.get_mut(&root)
                    && views.branch != branch
                {
                    views.branch = branch;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Turns the sidebar's following on or off, as its button does, and remembers it for the next
    /// start and new windows.
    fn toggle_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let follow = !self.follow_pane;
        self.follow_pane = follow;
        self.change_settings(|settings| settings.follow_pane = follow, cx);
        self.sync_root(window, cx);
        cx.notify();
    }

    /// Points the sidebar at the checkout the focused pane's agent works in when following, else at
    /// the project. A pane whose place isn't known yet comes here again once it's read.
    fn sync_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.layout.focused_tab().filter(|_| self.follow_pane);
        let target = tab.map_or_else(|| self.project.clone(), |tab| self.checkout_shown(tab, cx));
        let repo = tab.and_then(|tab| self.workplace(tab, cx)).and_then(|place| place.repo.clone());
        let owner = self.projects.iter().find(|project| target.starts_with(project) || repo.as_ref() == Some(*project));
        if let Some(owner) = owner.cloned() {
            self.project = owner;
        }
        if target == self.root {
            return;
        }
        if !self.roots.contains_key(&target) {
            let views = Self::root_views(&target, window, cx);
            self.roots.insert(target.clone(), views);
        }
        self.root = target;
        let root = self.root.clone();
        self.status_bar.update(cx, |bar, cx| bar.set_root(&root, cx));
        Self::read_branch(&root, cx);
        cx.notify();
    }

    /// Reviewing a change opens it in the editor panel; new changes refresh an open review.
    fn follow_changes(changes: &Entity<ChangesView>, window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe_in(changes, window, |this, changes, event: &ChangesEvent, window, cx| match event {
            ChangesEvent::Open { files, scope, path } => {
                let repo = changes.read(cx).repo().to_owned();
                this.editor.update(cx, |editor, cx| editor.review(files.clone(), *scope, path, &repo, cx));
                this.show_editor();
                cx.notify();
            }
            ChangesEvent::Updated { files, scope } => {
                this.editor.update(cx, |editor, cx| editor.refresh_review(files.clone(), *scope, cx));
            }
            ChangesEvent::Resolve { message } => {
                let repo = changes.read(cx).repo().to_owned();
                this.send_to_agent(&repo, message, window, cx);
            }
            ChangesEvent::Review => {
                let repo = changes.read(cx).repo().to_owned();
                this.review_checkout(repo, None, window, cx);
            }
        })
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_on(None, window, cx);
    }

    fn show_devices(&mut self, _: &ShowDevices, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_on(Some(settings_view::Section::Devices), window, cx);
    }

    /// Help's shortcuts and what's new, from the keyboard, the Help menu and the menu bar.
    fn on_more_actions<E: gpui_kit::InteractiveElement>(root: E, linked: bool, cx: &mut Context<Self>) -> E {
        root.offer(
            linked,
            cx.listener(|this, _: &crate::shell::help::ShowShortcuts, window, cx| {
                this.open_settings_on(Some(settings_view::Section::Keymap), window, cx);
            }),
        )
        .offer(
            linked,
            cx.listener(|_, _: &crate::shell::help::ShowWhatsNew, window, cx| {
                crate::shell::help::open_whats_new(window, cx);
            }),
        )
    }

    /// Opens Settings on one section (Connect phone opens it on Phone).
    pub fn open_settings_on(
        &mut self,
        section: Option<settings_view::Section>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The repo open here first, then every other repo Akyba has opened.
        let mut repos = vec![self.project.clone()];
        repos.extend(self.settings.recent());
        let repos = akyba_core::files::shown_path::distinct(repos)
            .into_iter()
            .map(|repo| (repo.clone(), self.settings.project(&repo)))
            .collect();
        settings_view::open(cx.weak_entity(), repos, self.settings.agent_commands.clone(), section, window, cx);
    }

    /// The folder the sidebar shows: the selected repo, or one of its worktrees.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The selected repo.
    pub fn project_path(&self) -> &Path {
        &self.project
    }

    /// Shows `project` in the sidebar and makes it where new tabs open. Choosing a repo by hand
    /// stops the sidebar following panes, so the choice sticks: in this window until it's turned on
    /// again, as only the button is remembered.
    pub fn select_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_remote(cx);
        self.follow_pane = false;
        self.switch_to(project, window, cx);
        self.after_layout_change(window, cx);
    }

    /// Shows `project`: the group it showed last, else its Ungrouped.
    fn switch_to(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let group = self
            .last_group
            .get(&project)
            .filter(|group| self.groups.iter().any(|known| known.key == **group))
            .cloned()
            .unwrap_or(project);
        self.show_group(group, window, cx);
    }

    /// Next and previous pane, and next and previous group, from the keyboard and the menu bar.
    fn on_cycle_actions<E: gpui_kit::InteractiveElement>(root: E, linked: bool, cx: &mut Context<Self>) -> E {
        root.offer(
            linked,
            cx.listener(|this, _: &NextTab, window, cx| {
                this.go_to_pane(
                    window,
                    cx,
                    |l| l.cycle_pane(true),
                    |at, count| Some(at.map_or(0, |at| at + 1) % count),
                );
            }),
        )
        .offer(
            linked,
            cx.listener(|this, _: &PreviousTab, window, cx| {
                let there = |at: Option<usize>, count| Some((at.unwrap_or(0) + count - 1) % count);
                this.go_to_pane(window, cx, |l| l.cycle_pane(false), there);
            }),
        )
        .offer(linked, cx.listener(|this, _: &NextGroup, window, cx| this.cycle_group(true, window, cx)))
        .offer(linked, cx.listener(|this, _: &PreviousGroup, window, cx| this.cycle_group(false, window, cx)))
        .offer(linked, cx.listener(|this, _: &RenameGroup, window, cx| this.rename_listed_group(window, cx)))
        .offer(linked, cx.listener(|this, _: &DeleteGroup, window, cx| this.delete_listed_group(window, cx)))
        .offer(linked, cx.listener(|this, _: &ToggleSortByState, _, cx| this.toggle_sort_by_state(cx)))
        .offer(linked, cx.listener(|this, _: &ShowPullRequests, window, cx| this.show_pull_requests(window, cx)))
    }

    /// Takes a repo out of the window's list, once asked: its panes close, and come back when it's
    /// opened again. Files of its with unsaved changes are asked about next.
    fn close_project(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            return;
        }
        let name = project
            .file_name()
            .map_or_else(|| project.display().to_string(), |name| name.to_string_lossy().into_owned());
        let panes: usize = self
            .groups_of(project)
            .iter()
            .filter_map(|group| self.grid_of_group(group))
            .map(|grid| grid.tabs().count())
            .sum();
        let line = match panes {
            0 => None,
            1 => Some("Its pane closes and comes back when you open it again.".to_owned()),
            count => Some(format!("Its {count} panes close and come back when you open it again.")),
        };
        let (workspace, project) = (cx.weak_entity(), project.to_owned());
        ask_close_project(format!("Close {name}?"), line, window, cx, move |window, cx| {
            let _ = workspace.update(cx, |this, cx| this.close_project_asked(&project, window, cx));
        });
    }

    /// Asks to close the repo whose folder is named `name`, as its tab's ✕ does (for spikes:
    /// `AKYBA_CLOSE_REPO`).
    pub(crate) fn ask_to_close_repo(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let found =
            self.projects.iter().find(|project| project.file_name().is_some_and(|known| known == name)).cloned();
        if let Some(project) = found {
            self.close_project(&project, window, cx);
        }
    }

    /// Closes a repo once asked, asking first about files of its with unsaved changes.
    fn close_project_asked(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let files: Vec<Unsaved> = self
            .groups_of(project)
            .iter()
            .filter_map(|group| if *group == self.page { Some(&self.editor) } else { self.editors.get(group) })
            .flat_map(|editor| Self::unsaved_in(editor, project, cx))
            .collect();
        if files.is_empty() {
            self.remove_project(project, window, cx);
            return;
        }
        let (workspace, project) = (cx.weak_entity(), project.to_owned());
        let close = move |window: &mut Window, cx: &mut gpui_kit::App| {
            let _ = workspace.update(cx, |this, cx| this.remove_project(&project, window, cx));
        };
        unsaved::ask(files, self.settings.format_on_save, close, window, cx);
    }

    /// A group's grid: the one showing, or one put aside.
    fn grid_of_group(&self, group: &Path) -> Option<&Layout> {
        if self.page == group { Some(&self.layout) } else { self.pages.get(group) }
    }

    /// Adds a repo to the window (or selects it, if it's here already). One closed here before
    /// opens with its panes as they were, their agents' sessions resumed, as a start brings them back.
    pub fn add_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        settings::remember_project(&project);
        if self.projects.contains(&project) {
            self.select_project(project, window, cx);
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let taken = project.clone();
            let closed = cx.background_spawn(async move { session::take_closed(&taken) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.open_repo_with(project, closed, window, cx));
        })
        .detach();
    }

    /// Adds a repo to the window with the panes it had when it closed, if any.
    pub(crate) fn open_repo_with(
        &mut self,
        project: PathBuf,
        closed: Option<ClosedRepo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.projects.contains(&project) {
            self.projects.push(project.clone());
        }
        if let Some(closed) = closed {
            for group in closed.groups {
                if !self.groups.iter().any(|known| known.key == group.key) {
                    self.groups.push(Group { key: group.key, repo: group.repo, name: group.name });
                }
            }
            for page in closed.pages {
                let tabs = self.restore_tabs(&page.tabs, &project, window, cx);
                if !tabs.is_empty() {
                    self.pages.insert(page.project.clone(), Layout::from_shape(&page.shape, &tabs));
                }
            }
            if let Some(shown) = closed.shown {
                self.last_group.insert(project.clone(), shown);
            }
        }
        self.select_project(project, window, cx);
        if self.layout.is_empty() {
            self.open_terminal(Placement::New, window, cx);
        }
        self.save_session(cx);
    }

    /// Takes a repo out of the window's list. Its panes close, their shells and agents stopped,
    /// and are kept for when it's opened again.
    fn remove_project(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            return;
        }
        let tasks = self.groups_of(project);
        let kept = ClosedRepo {
            pages: tasks
                .iter()
                .filter_map(|group| Some((group, self.grid_of_group(group)?)))
                .filter(|(_, grid)| !grid.is_empty())
                .map(|(group, grid)| SavedPage {
                    project: group.clone(),
                    shape: grid.shape(),
                    tabs: self.saved_tabs(grid, project, cx),
                })
                .collect(),
            groups: self
                .groups
                .iter()
                .filter(|group| group.repo == project)
                .map(|group| SavedGroup { key: group.key.clone(), repo: group.repo.clone(), name: group.name.clone() })
                .collect(),
            shown: self.last_group.get(project).cloned(),
        };
        let closing: Vec<TabId> =
            tasks.iter().filter_map(|group| self.grid_of_group(group)).flat_map(Layout::tabs).collect();
        let showing = self.repo_of_group(&self.page) == project;
        self.projects.retain(|p| p != project);
        self.groups.retain(|group| group.repo != project);
        // Its review closes with it.
        self.reviewing.fronts.remove(project);
        if showing || self.project == project {
            let first = self.projects[0].clone();
            self.switch_to(first, window, cx);
        }
        for task in tasks {
            // Its open files close with it.
            self.editors.remove(&task);
            self.pages.remove(&task);
        }
        // Each pane goes when its shell reports the exit.
        for tab in closing {
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| view.kill());
            }
        }
        let project = project.to_owned();
        cx.background_spawn(async move { session::keep_closed(&project, kept) }).detach();
        self.after_layout_change(window, cx);
        self.save_session(cx);
    }

    /// Brings a tab to the front and gives it the keyboard, showing its repo's grid if another shows.
    pub fn go_to_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_remote(cx);
        let page = self.pages.iter().find(|(_, grid)| grid.tabs().any(|t| t == tab)).map(|(page, _)| page.clone());
        if let Some(page) = page {
            self.show_group(page, window, cx);
        }
        self.unseen.remove(&tab);
        if let Some(view) = self.terminals.get(&tab) {
            view.update(cx, akyba_terminal::view::TerminalView::look);
        }
        self.update_layout(window, cx, |layout| layout.activate_tab(tab));
    }

    /// Makes the text of terminals and files bigger (`by` 1), smaller (−1), or its usual size
    /// (`None`), and remembers it.
    pub fn change_text_size(&mut self, by: Option<i16>, cx: &mut Context<Self>) {
        let size = match by {
            None => settings::TEXT_SIZE,
            Some(by) => {
                let next = i32::from(self.settings.text_size) + i32::from(by);
                let next = u16::try_from(next).unwrap_or(settings::TEXT_SIZE);
                next.clamp(*settings::TEXT_SIZES.start(), *settings::TEXT_SIZES.end())
            }
        };
        if size != self.settings.text_size {
            self.change_settings(|settings| settings.text_size = size, cx);
        }
        theme::set_text_size(size, cx);
        for view in self.terminals.values() {
            view.update(cx, |_, cx| cx.notify());
        }
    }

    /// Saves which panels are showing, so the next window opens with the same. Only when they
    /// changed: the settings file is written by every window.
    fn remember_panels(&mut self, cx: &mut Context<Self>) {
        let panels = self.panels;
        if self.settings.panels != panels {
            self.change_settings(|settings| settings.panels = panels, cx);
        }
    }

    /// What the pane's ⋯ menu says about its work before its actions, as the iPhone's does: the
    /// ticket, the pull request with its checks in words, the preview, review comments, shared
    /// files, the attempt, the same work in other repos, the servers and the checks run here. Each opens what it names.
    fn work_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let mut facts = Vec::new();
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return facts };
        // The account the agent runs on, once the agent has more than one to tell apart.
        if let Some((agent, account)) = self.account_in(tab)
            && let Some(name) = crate::agents::accounts::shown_name(agent, &account, &self.settings)
        {
            let mark = chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED));
            facts.push(menu::Fact::new(mark, format!("{name} account")));
        }
        if let Some(ticket) = self.ticket_of(tab, cx) {
            facts.push(
                menu::Fact::new(ticket_picker::status_dot(ticket), format!("{} · {}", ticket.key(), ticket.status))
                    .detail(ticket.title.clone())
                    .open(open_url(ticket.url.clone())),
            );
        }
        if let Some(pr) = self.pull_request_of(tab) {
            let (name, tint) = pull_request_icon(pr);
            let mut fact = menu::Fact::new(
                chrome::icon(name, icon::SM, theme::color(tint)),
                format!("#{} · {}", pr.number, pr.state.label()),
            )
            .open(open_url(pr.url.clone()));
            fact = fact.detail(match checks_in_words(pr) {
                Some(checks) => format!("{}\n{checks}", pr.title),
                None => pr.title.clone(),
            });
            facts.push(fact);
            if let Some(preview) = &pr.preview {
                let fact = match &preview.url {
                    Some(url) => menu::Fact::new(faint("external-link"), "Preview")
                        .detail(format!("{} · {url}", preview.name))
                        .open(open_url(url.clone())),
                    None => menu::Fact::new(
                        chrome::icon("external-link", icon::SM, theme::color(color::INK_FAINT)),
                        "Deploying the preview…",
                    )
                    .detail(preview.name.clone()),
                };
                facts.push(fact);
            }
            if let Some(count) = self.review_notes.get(&tab).map(ReviewNotes::count).filter(|count| *count > 0) {
                let s = if count == 1 { "" } else { "s" };
                facts.push(
                    menu::Fact::new(faint("message-square"), format!("{count} open review comment{s}"))
                        .open(open_url(pr.url.clone())),
                );
            }
        }
        facts.extend(self.checkout_facts(tab, cx));
        facts
    }

    /// The facts about where a pane works, after its ticket and pull request: shared files, the
    /// attempt, linked repos, servers and the checks run here.
    fn checkout_facts(&self, tab: TabId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let mut facts = Vec::new();
        let checkout = self.checkouts.get(&tab);
        if let Some(others) = checkout.and_then(|checkout| self.overlaps.get(&checkout.root)) {
            let count: usize = others.iter().map(|(_, files)| files.len()).sum();
            let s = if count == 1 { "" } else { "s" };
            let names: Vec<String> = others
                .iter()
                .map(|(other, _)| {
                    other
                        .file_name()
                        .map_or_else(|| other.display().to_string(), |name| name.to_string_lossy().into_owned())
                })
                .collect();
            facts.push(
                menu::Fact::new(
                    chrome::icon("triangle-alert", icon::SM, theme::color(color::AMBER_TEXT)),
                    format!("{count} file{s} also changed in {}", names.join(", ")),
                )
                .detail("May conflict at merge."),
            );
        }
        if let Some((stem, number)) = checkout.and_then(|checkout| best_of::attempt_of(&checkout.branch)) {
            // Of the attempts open here: the highest number among them, as they're numbered from 1.
            let total = self
                .checkouts
                .values()
                .filter_map(|other| best_of::attempt_of(&other.branch))
                .filter(|(other, _)| *other == stem)
                .map(|(_, other)| other)
                .max()
                .unwrap_or(number)
                .max(number);
            facts.push(
                menu::Fact::new(faint("git-fork"), format!("Attempt {number} of {total}"))
                    .open(|window, cx| window.dispatch_action(Box::new(CompareAttempts), cx)),
            );
        }
        for (folder, repo) in self.links.get(&tab).into_iter().flatten() {
            let (workspace, folder) = (cx.weak_entity(), folder.clone());
            facts.push(menu::Fact::new(faint("link-2"), format!("Also in {repo}")).open(move |window, cx| {
                let _ = workspace.update(cx, |this, cx| this.go_to_folder(&folder, window, cx));
            }));
        }
        for server in self.servers.get(&tab).into_iter().flatten() {
            let url = format!("http://localhost:{}", server.port);
            facts.push(
                menu::Fact::new(faint("globe"), format!("{} :{}", server.name, server.port))
                    .detail(server.command.clone())
                    .open(open_url(url)),
            );
        }
        let runs = checkout.and_then(|checkout| self.check_runs.get(&checkout.root));
        facts.extend(Self::check_facts(tab, runs.into_iter().flatten().rev().take(3), cx));
        facts
    }

    /// Whether a section of the sidebar that folds is open for the repo showing: Groups at first,
    /// the rest folded.
    fn section_open(&self, key: &str) -> bool {
        let at_first = key != "pull-requests";
        at_first != self.toggled_sections.get(&self.project).is_some_and(|toggled| toggled.contains(key))
    }

    /// Folds an open section, or opens a folded one, for the repo showing.
    fn toggle_section(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let toggled = self.toggled_sections.entry(self.project.clone()).or_default();
        if !toggled.remove(key) {
            toggled.insert(key);
        }
        cx.notify();
    }

    /// The pictures of the assistants on screen, drawn over this view.
    pub fn assistant_pictures(&self, cx: &gpui_kit::App) -> Entity<crate::assistants::pictures::Pictures> {
        self.corner.read(cx).pictures()
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let (appearance, look, menu_bar) =
            (self.settings.appearance, self.settings.theme.clone(), self.settings.menu_bar);
        let codex_status_line = self.settings.codex_status_line;
        let antigravity_tools = self.settings.antigravity_simulator_tools;
        let phone = self.settings.phone;
        let pane_view = self.settings.pane_view;
        // The change goes on top of what's saved, not this window's copy from when it opened: what
        // other parts of Akyba saved since (a hint put away, onboarding seen, a project remembered)
        // would otherwise be written back over by the next change, quitting's included.
        self.settings = settings::load();
        change(&mut self.settings);
        settings::save(&self.settings);
        // Every window shows its agents the same way, and a pane switched by hand goes back to it.
        if self.settings.pane_view != pane_view {
            let view = self.settings.pane_view;
            self.switched.clear();
            let me = cx.entity_id();
            for (_, other) in all() {
                if other.entity_id() != me {
                    other.update(cx, |other, cx| {
                        other.settings.pane_view = view;
                        other.switched.clear();
                        cx.notify();
                    });
                }
            }
        }
        if self.settings.phone != phone {
            crate::phone::set_enabled(self.settings.phone, cx);
        }
        // Codex's status line lives in Akyba's Codex profile; the next Codex session shows it.
        if self.settings.codex_status_line != codex_status_line {
            cx.background_spawn(async { crate::agents::agent_choice::install_codex_profile() }).detach();
        }
        if self.settings.antigravity_simulator_tools != antigravity_tools {
            crate::agents::agent_choice::set_antigravity_tools(self.settings.antigravity_simulator_tools, cx);
        }
        if self.settings.appearance != appearance || self.settings.theme != look {
            theme::apply(&self.settings, cx);
            theme::set_text_size(self.settings.text_size, cx);
        }
        if self.settings.menu_bar != menu_bar {
            menu_bar::set_shown(self.settings.menu_bar);
        }
        apply_app_settings(&self.settings, cx);
        cx.notify();
        // Every window keeps the settings: one with older ones would show them, and write them back
        // over these with its own next change.
        let (settings, this) = (self.settings.clone(), cx.weak_entity());
        cx.defer(move |cx| {
            for (_, workspace) in all().into_iter().filter(|(_, workspace)| this != *workspace) {
                workspace.update(cx, |workspace, cx| {
                    workspace.settings = settings.clone();
                    cx.notify();
                });
            }
        });
    }

    /// The repos this window holds, in the sidebar's order.
    pub fn repos(&self) -> &[PathBuf] {
        &self.projects
    }

    /// Asks for a folder and adds it to the window's repos.
    fn open_project(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add Repository".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Err(_)) => {
                    let _ = this.update_in(cx, |_, window, cx| chrome::picker_failed(window, cx));
                    return;
                }
                _ => return,
            };
            let Some(project) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.add_project(project, window, cx));
        })
        .detach();
    }

    /// The pane the tour shows an agent in: one whose agent works, else any with an agent.
    fn tour_pane(&self, cx: &gpui_kit::App) -> Option<CellId> {
        let cells = || self.layout.rows.iter().flat_map(|row| &row.cells);
        cells()
            .find(|cell| self.tab_state(cell.active, cx) == AgentState::Working)
            .or_else(|| cells().find(|cell| self.agent_in(cell.active).is_some()))
            .map(|cell| cell.id)
    }

    /// The sidebar: the folder's header, its groups, the files or changes, then the pull requests
    /// under them when gh is signed in. Another Mac's repo shows its panes there instead: its files
    /// stay on that Mac.
    #[profiling::function]
    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let switch = self.render_sidebar_switch(cx);
        let heights = self.sidebar_heights(cx);
        let most_groups = heights.map(|heights| sidebar_room::at_most(heights.groups));
        let most_pull_requests = heights.map(|heights| sidebar_room::at_most(heights.pull_requests));
        let files_probe = self.sidebar_room.probe(sidebar_room::Section::Files);
        if let (Some((machine, repo)), Some(linked)) = (&self.remote, &self.linked) {
            let content = match self.sidebar_tab {
                SidebarTab::Files => linked.files.clone().cached(fill()).into_any_element(),
                SidebarTab::Changes => linked.changes.clone().cached(fill()).into_any_element(),
            };
            let header = self.render_remote_header(*machine, repo, cx);
            let groups = self.render_remote_groups(*machine, repo, most_groups, cx);
            let below = self.pull_requests_section(linked.pull_requests.clone(), most_pull_requests, cx);
            return chrome::sidebar(header, groups, switch, Some(content), Some(below), files_probe);
        }
        let root = self.current_root();
        // Drawn again only when they change: output in a pane redraws the workspace, not its files.
        let content = match self.sidebar_tab {
            SidebarTab::Files => root.files.clone().cached(fill()).into_any_element(),
            SidebarTab::Changes => root.changes.clone().cached(fill()).into_any_element(),
        };
        // The tour's groups stop lights them alone.
        let groups =
            div().relative().child(self.render_groups(most_groups, cx)).child(crate::shell::tour::target("groups"));
        let header = self.render_sidebar_header(cx);
        let below = self.render_pull_requests_section(most_pull_requests, cx);
        chrome::sidebar(header, groups, switch, Some(content), below, files_probe)
    }

    /// The most the sidebar's groups, files and pull requests are each given this frame: they share
    /// the room the sidebar has left, each up to its share (`akyba_core::sidebar`), out of what they
    /// had together last frame. The files fill whatever they're given.
    fn sidebar_heights(&self, cx: &gpui_kit::App) -> Option<akyba_core::sidebar::Sections> {
        let shown_pull_requests = match &self.linked {
            Some(linked) if self.remote.is_some() => Some(linked.pull_requests.clone()),
            _ => self.shown_pull_requests(cx),
        };
        let pull_requests_want = shown_pull_requests
            .as_ref()
            .filter(|_| self.section_open("pull-requests"))
            .map_or(0., |view| Self::pull_requests_want(view, None, cx));
        if pull_requests_want == 0. {
            self.sidebar_room.forget(sidebar_room::Section::PullRequests);
        }
        let groups_want = self.groups_want(cx);
        if groups_want == 0. {
            self.sidebar_room.forget(sidebar_room::Section::Groups);
        }
        self.sidebar_room.heights(akyba_core::sidebar::Sections {
            groups: groups_want,
            files: f32::INFINITY,
            pull_requests: pull_requests_want,
        })
    }

    /// Sidebar | (editor / grid) | tickets, with draggable dividers. The panels stay in the same
    /// place in the tree when toggled, so terminals never restart. A maximised pane covers them all.
    #[profiling::function]
    fn render_workbench(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panels = self.panels.on_screen(self.covered());
        // Another Mac's repo has an editor of its own, its files read and saved through the link.
        let editor = self.linked.as_ref().map_or_else(|| self.editor.clone(), |linked| linked.editor.clone());
        let editor_maximized = editor.read(cx).maximized();
        let half_gap = len(chrome::pane_gap() / 2.);
        let grid = if let Some((machine, repo)) = &self.remote {
            self.render_remote_grid(*machine, repo, cx)
        } else if self.layout.is_empty() {
            chrome::empty_grid(cx.listener(|this, _, window, cx| {
                this.open_terminal(Placement::New, window, cx);
            }))
        } else {
            self.render_grid(cx)
        };
        // The review takes the grid's place while it's in front, its editor beside it rather than over it.
        let reviewing = self.review_in_front();
        let grid = match &reviewing {
            Some(page) => {
                let beside = self
                    .review_editor_shown()
                    .then(|| div().flex_1().min_w_0().pl(half_gap).child(editor.clone()).into_any_element());
                div()
                    .flex()
                    .size_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(beside.is_some(), |page| page.pr(half_gap))
                            .child(page.clone()),
                    )
                    .children(beside)
                    .into_any_element()
            }
            None => grid,
        };
        // The review's side panels show as the room it has allows (`fit_review`).
        let fit = self.reviewing.fit;
        let panels = if reviewing.is_some() {
            Panels { editor: false, sidebar: fit.sidebar, tickets: fit.panel }
        } else {
            panels
        };
        let over = reviewing.as_ref().and_then(|_| self.render_review_over(cx));
        // The review's sidebar is drawn once: over the middle when it's open there.
        let sidebar = if over.is_some() && !panels.sidebar {
            div().into_any_element()
        } else {
            self.render_review_sidebar(cx).unwrap_or_else(|| self.render_sidebar(cx))
        };
        let work = div().size_full().when(panels.sidebar, |main| main.pl(half_gap)).child(
            v_resizable("main")
                .with_state(&self.panel_sizes.editor)
                .with_handle_appearance(PanelSizes::handle(
                    "editor-divider",
                    &self.panel_sizes.editor,
                    0,
                    PanelSizes::EDITOR,
                ))
                .child(
                    resizable_panel()
                        .size(px(PanelSizes::EDITOR))
                        .size_range(px(120.)..px(4000.))
                        .visible(panels.editor)
                        .child(div().size_full().pb(half_gap).child(editor)),
                )
                .child(
                    resizable_panel().visible(!(panels.editor && editor_maximized)).child(
                        div()
                            .relative()
                            .size_full()
                            .flex()
                            .flex_col()
                            .when(panels.editor, |grid| grid.pt(half_gap))
                            .child(grid)
                            .child(crate::assistants::corner::watch_area(self.corner.clone())),
                    ),
                ),
        );
        // The tickets panel joins the row only while it's shown: a hidden panel still counts in the
        // row's sizes, and the sidebar's handle then jumped as it was grabbed.
        let tickets = if panels.tickets {
            self.render_review_panel(cx).or_else(|| self.render_right_panel(window, cx))
        } else {
            None
        };
        let work = match tickets {
            Some(tickets) => h_resizable("work-and-tickets")
                .with_state(&self.panel_sizes.side)
                .with_handle_appearance(PanelSizes::handle("side-divider", &self.panel_sizes.side, 1, PanelSizes::SIDE))
                .child(resizable_panel().child(div().size_full().pr(half_gap).child(work)))
                .child(resizable_panel().size(px(PanelSizes::SIDE)).size_range(px(240.)..px(520.)).child(
                    div().relative().size_full().pl(half_gap).child(
                        div().relative().size_full().child(tickets).child(crate::shell::tour::on_panel("side-panel")),
                    ),
                ))
                .into_any_element(),
            None => work.into_any_element(),
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                h_resizable("workbench")
                    .with_state(&self.panel_sizes.sidebar)
                    .with_handle_appearance(PanelSizes::handle(
                        "sidebar-divider",
                        &self.panel_sizes.sidebar,
                        0,
                        PanelSizes::SIDEBAR,
                    ))
                    .child(
                        resizable_panel()
                            // A spike sets its width (`AKYBA_SIDEBAR_WIDTH=200`, the narrowest), to see it there.
                            .size(px(std::env::var("AKYBA_SIDEBAR_WIDTH")
                                .ok()
                                .and_then(|width| width.parse().ok())
                                .unwrap_or(PanelSizes::SIDEBAR)))
                            .size_range(px(200.)..px(480.))
                            .visible(panels.sidebar)
                            .child(
                                div().size_full().pr(half_gap).child(
                                    div()
                                        .relative()
                                        .size_full()
                                        .child(sidebar)
                                        .child(crate::shell::tour::on_panel("sidebar")),
                                ),
                            ),
                    )
                    .child(resizable_panel().child(work)),
            )
            // Over the work area's edge, past the sidebar's divider and To send's.
            .children(over)
    }

    /// The next agent that asks for you, after the one in front: this Mac's panes, then each linked
    /// Mac's, round again.
    fn next_attention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::agents::queue_view::At;
        let mut order: Vec<(At, bool)> =
            self.all_tabs().into_iter().map(|tab| (At::Here(tab), self.tab_state(tab, cx).asks_for_you())).collect();
        if let Some(machines) = cx.try_global::<crate::machines::Machines>() {
            for machine in &machines.list {
                order.extend(
                    machine
                        .panes
                        .iter()
                        .map(|pane| (At::There(machine.key, pane.id.clone()), pane.state().asks_for_you())),
                );
            }
        }
        let front = match (&self.remote, &self.remote_keyboard) {
            (Some((key, _)), Some(pane)) => {
                order.iter().position(|(at, _)| matches!(at, At::There(machine, id) if machine == key && id == pane))
            }
            (Some(_), None) => None,
            _ => self
                .layout
                .focused_tab()
                .and_then(|front| order.iter().position(|(at, _)| matches!(at, At::Here(tab) if *tab == front))),
        };
        let start = front.map_or(0, |index| index + 1);
        let target =
            order.iter().cycle().skip(start).take(order.len()).find(|(_, asks)| *asks).map(|(at, _)| at.clone());
        if let Some(at) = target {
            self.go_to(&at, window, cx);
        }
    }

    /// This Mac's pane in front, also while a linked Mac's repo shows over it.
    fn focused_view(&self) -> Option<Entity<TerminalView>> {
        self.layout.focused_tab().and_then(|tab| self.terminals.get(&tab)).cloned()
    }

    /// The pane an action is for: the one in front of those that show, here or on the linked Mac.
    fn pane_meant(&self, window: &Window, cx: &gpui_kit::App) -> Option<Meant<TabId, String>> {
        let linked = self.remote.is_some().then(|| self.remote_front(window, cx));
        linked_actions::meant(self.layout.focused_tab(), linked)
    }

    /// Goes to another pane: `here` in this Mac's grid, or while a linked Mac's repo shows, to the one
    /// `there` gives from where the pane in front is among its group's and how many there are.
    fn go_to_pane(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        here: impl FnOnce(&mut Layout),
        there: impl FnOnce(Option<usize>, usize) -> Option<usize>,
    ) {
        let Some((key, _)) = self.remote.clone() else { return self.update_layout(window, cx, here) };
        let panes = self.remote_panes(cx);
        if panes.is_empty() {
            return;
        }
        let front = self.remote_front(window, cx);
        let at = panes.iter().position(|pane| Some(pane) == front.as_ref());
        let Some(pane) = there(at, panes.len()).and_then(|index| panes.get(index)) else { return };
        // As this Mac's grid does, the pane gone to is the one maximised.
        if self.remote_maximized.is_some() {
            self.remote_maximized = Some(pane.clone());
        }
        self.focus_remote(key, pane, window, cx);
    }

    fn go_beside(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        let there = |at: Option<usize>, count| match at {
            Some(at) => linked_actions::beside(at, count, REMOTE_ACROSS, direction),
            None => Some(0),
        };
        self.go_to_pane(window, cx, |layout| layout.focus_direction(direction), there);
    }

    fn go_to_nth(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_pane(window, cx, |layout| layout.focus_nth(number), |_, _| number.checked_sub(1));
    }

    /// The shortcut of something that can't be done on the linked Mac showing was pressed: says so.
    fn say_whats_off(&mut self, event: &gpui_kit::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // The latest binding rules, and a shortcut changed in Settings leaves an `Unbind` on its old keys.
        let mut unbound = Vec::new();
        let action = cx.all_bindings_for_input(std::slice::from_ref(&event.keystroke)).into_iter().find_map(|bound| {
            if let Some(gone) = bound.action().as_any().downcast_ref::<gpui_kit::Unbind>() {
                unbound.push(gone.0.to_string());
                return None;
            }
            let name = bound.action().name();
            (bound.predicate().is_none() && !unbound.iter().any(|gone| gone == name)).then_some(name)
        });
        let Some(action) = action.filter(|action| !linked_actions::offered(action, true)) else { return };
        let words = linked_actions::why_off(name_of(action).unwrap_or("This"));
        self.say_on_linked(words, cx);
        cx.stop_propagation();
    }
}

impl Workspace {
    /// Copy and paste: in the focused terminal, unless the keyboard is in a text field (the editor,
    /// a dialog's input), which gets them instead. ⌘V and ⌘C reach Akyba first, through the Edit
    /// menu, so without this a token pasted into `.env` would be typed into the agent's pane.
    #[profiling::function]
    fn clipboard_actions(element: gpui_kit::Div, linked: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        element
            .offer(
                linked,
                cx.listener(|this, _: &Copy, window, cx| match this.terminal_for_keys(window, cx) {
                    Some(view) => {
                        view.update(cx, |view, cx| view.copy_selection(cx));
                    }
                    None => window.dispatch_action(Box::new(gpui_kit::component::input::Copy), cx),
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &Paste, window, cx| match this.terminal_for_keys(window, cx) {
                    Some(view) => view.update(cx, TerminalView::paste_from_clipboard),
                    None => window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx),
                }),
            )
    }

    /// The terminal the keyboard is in: the focused pane's, here or on the linked Mac whose repo
    /// shows, when it has the keyboard or nothing else does (the workspace holds it after a dialog
    /// closes). `None` when something else has it, a text field say.
    fn terminal_for_keys(&self, window: &Window, cx: &gpui_kit::App) -> Option<Entity<TerminalView>> {
        use akyba_core::machines::Panes;
        let has_keys = |view: &Entity<TerminalView>| view.read(cx).focus_handle(cx).is_focused(window);
        let here = self.focused_view();
        let here = Panes { with_keyboard: here.clone().filter(has_keys), in_front: here };
        let linked = self.remote.as_ref().map(|(key, _)| {
            let with_keyboard = self
                .remote_with_keyboard(window, cx)
                .and_then(|pane| crate::machines::get(*key, cx).and_then(|machine| machine.terminal(&pane)));
            let in_front = self
                .remote_clicked(cx)
                .and_then(|pane| crate::machines::get(*key, cx).and_then(|machine| machine.terminal(&pane)));
            Panes { with_keyboard, in_front }
        });
        let field_has_keys = window.focused(cx).is_some_and(|focused| focused != self.focus);
        akyba_core::machines::terminal_for_keys(here, linked, field_has_keys)
    }

    /// Best of N for the repo showing; on a linked Mac's, the attempts start there.
    fn best_of(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = match &self.remote {
            Some((_, repo)) => PathBuf::from(repo),
            None => git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone()),
        };
        crate::agents::best_of_view::start(cx.weak_entity(), &repo, window, cx);
    }

    /// Compare attempts for the repo showing; a linked Mac's are read there.
    fn compare_attempts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            crate::agents::best_of_view::compare_linked(cx.weak_entity(), key, repo, window, cx);
            return;
        }
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        crate::agents::best_of_view::compare(cx.weak_entity(), repo, window, cx);
    }

    /// The palettes, and the views the command palette opens by name.
    #[expect(clippy::too_many_lines, reason = "the actions, one after the other")]
    fn palette_actions(element: gpui_kit::Div, linked: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        profiling::function_scope!();
        element
            .offer(linked, cx.listener(|this, _: &ToggleTickets, window, cx| this.toggle_tickets(window, cx)))
            .offer(
                linked,
                cx.listener(|this, _: &TogglePullRequests, window, cx| this.toggle_pull_requests(window, cx)),
            )
            .offer(
                linked,
                cx.listener(|this, _: &StartOnIssue, window, cx| {
                    // A linked Mac's issues are in the side panel, where an agent starts on one there.
                    if this.remote.is_some() {
                        this.open_tickets(window, cx);
                    } else {
                        ticket_picker::open_issues(cx.weak_entity(), this.tracker.connected(), window, cx);
                    }
                }),
            )
            .offer(linked, cx.listener(|this, _: &TextBigger, _, cx| this.change_text_size(Some(1), cx)))
            .offer(linked, cx.listener(|this, _: &TextSmaller, _, cx| this.change_text_size(Some(-1), cx)))
            .offer(linked, cx.listener(|this, _: &TextReset, _, cx| this.change_text_size(None, cx)))
            .offer(
                linked,
                cx.listener(|this, _: &GoToFile, window, cx| {
                    palette::go_to_file(cx.weak_entity(), this.root.clone(), window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &CommandPalette, window, cx| {
                    palette::commands(this.remote.is_some(), window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &ShowHistory, _, cx| this.show_history(cx)))
            .offer(linked, cx.listener(|this, _: &ShowSchema, _, cx| this.show_schema(cx)))
            .offer(linked, cx.listener(|this, _: &SetUpWorktree, window, cx| this.set_up_worktree(window, cx)))
            .offer(linked, cx.listener(|this, _: &StartApp, window, cx| this.start_app(window, cx)))
            .offer(linked, cx.listener(|this, _: &CreateRecipe, window, cx| this.create_recipe(window, cx)))
            .offer(linked, cx.listener(|this, _: &ShowWorktrees, window, cx| this.show_worktrees(window, cx)))
            .offer(linked, cx.listener(|this, _: &CleanUpWorktrees, window, cx| this.clean_up_worktrees(window, cx)))
            // The folder the sidebar shows: its path to paste, or Finder at it.
            .offer(
                linked,
                cx.listener(|this, _: &CopyRepoPath, _, cx| {
                    let path =
                        this.remote.as_ref().map_or_else(|| this.root.display().to_string(), |(_, repo)| repo.clone());
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path));
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &ShowRepoInFinder, _, _| {
                    let _ = std::process::Command::new("open").arg(&this.root).spawn();
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &crate::editor::files_view::NewFile, window, cx| this.ask_new(false, window, cx)),
            )
            .offer(
                linked,
                cx.listener(|this, _: &crate::editor::files_view::NewFolder, window, cx| {
                    this.ask_new(true, window, cx);
                }),
            )
            // The menu bar's Undo and Redo of a file change, wherever the keyboard is: the tree of
            // the repository that shows.
            .offer(
                linked,
                cx.listener(|this, _: &crate::editor::files_view::UndoFileChange, _, cx| {
                    this.undo_file_change(false, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &crate::editor::files_view::RedoFileChange, _, cx| {
                    this.undo_file_change(true, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &EditPrBody, window, cx| this.edit_pr_body(window, cx)))
            .offer(
                linked,
                cx.listener(|this, _: &SendFailedChecks, window, cx| {
                    if let Some(tab) = this.focused_tab() {
                        this.fix_ci(tab, window, cx);
                    }
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SendReviewComments, window, cx| {
                    if let Some(tab) = this.focused_tab() {
                        this.send_review_notes(tab, window, cx);
                    }
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &OpenPullRequest, _, _| {
                    if let Some(pr) = this.focused_tab().and_then(|tab| this.pull_request_of(tab)) {
                        let _ = std::process::Command::new("open").arg(&pr.url).spawn();
                    }
                }),
            )
            .offer(linked, cx.listener(|this, _: &ShowPictures, window, cx| this.show_pictures(window, cx)))
            .offer(linked, cx.listener(|this, _: &ChooseSimulator, _, cx| this.choose_simulator(cx)))
            .offer(linked, cx.listener(|this, _: &ShowSimulator, _, cx| this.show_simulator(cx)))
            .offer(
                linked,
                cx.listener(|this, _: &SimulatorHome, _, cx| {
                    this.on_simulator(cx, crate::machines::simulator_view::SimulatorView::home);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SimulatorLock, _, cx| {
                    this.on_simulator(cx, crate::machines::simulator_view::SimulatorView::lock);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SimulatorScreenshot, _, cx| {
                    this.on_simulator(cx, crate::machines::simulator_view::SimulatorView::screenshot);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &TypeIntoSimulator, window, cx| {
                    if let Some(view) = this.shown_simulator(cx) {
                        view.update(cx, |view, cx| view.type_into(window, cx));
                    }
                }),
            )
            .offer(linked, cx.listener(|this, _: &ShowPreview, window, cx| this.show_preview(window, cx)))
            .offer(
                linked,
                cx.listener(|this, _: &TeachRepo, window, cx| {
                    let checkout = this.focused_checkout(cx);
                    let asked = this.layout.focused_tab().map(|tab| this.typed_prompts(tab)).unwrap_or_default();
                    crate::agents::teach_view::open(cx.weak_entity(), checkout, asked, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &ShowContext, window, cx| {
                    let checkout = this.focused_checkout(cx);
                    let folder = this
                        .layout
                        .focused_tab()
                        .and_then(|tab| this.terminals.get(&tab))
                        .map(|view| view.read(cx).cwd.clone())
                        .filter(|folder| folder.starts_with(&checkout))
                        .unwrap_or_else(|| checkout.clone());
                    // The pane's own agent, else the one new panes start.
                    let agent = this
                        .layout
                        .focused_tab()
                        .and_then(|tab| this.agent_in(tab))
                        .unwrap_or_else(|| crate::agents::agent_choice::current(cx));
                    crate::agents::context_view::open(cx.weak_entity(), checkout, &folder, agent, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &RunCheck, window, cx| {
                    let checkout = this.focused_checkout(cx);
                    crate::shell::palette::checks(cx.weak_entity(), checkout, window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &BestOfN, window, cx| this.best_of(window, cx)))
            .offer(linked, cx.listener(|this, _: &CompareAttempts, window, cx| this.compare_attempts(window, cx)))
            .offer(
                linked,
                cx.listener(|_, _: &ShowAssistants, window, cx| crate::assistants::window::open(None, window, cx)),
            )
            .offer(
                linked,
                cx.listener(|this, _: &ShowRoutines, window, cx| {
                    let folder = this.focused_checkout(cx);
                    let repos = this.repos().to_vec();
                    crate::agents::routines_view::open(cx.weak_entity(), folder, repos, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SearchSessions, window, cx| {
                    let open = this.sessions.iter().map(|(tab, (_, id))| (id.clone(), *tab)).collect();
                    crate::agents::sessions_view::open(cx.weak_entity(), open, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SendToSeveral, window, cx| {
                    let panes = this.broadcast_panes(cx);
                    crate::agents::broadcast_view::open(cx.weak_entity(), panes, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|_, _: &ShowWaiting, window, cx| {
                    crate::agents::queue_view::open(cx.weak_entity(), window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &ShowLineage, _, cx| this.show_lineage(cx)))
            .offer(linked, cx.listener(|this, _: &ShowProblems, _, cx| this.show_problems(cx)))
    }
}

impl Render for Workspace {
    #[expect(clippy::too_many_lines, reason = "the window's actions, one to a line")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        profiling::function_scope!();
        crate::profiler::panes(self.layout.tabs().count());
        crate::shell::menu::note_window(window);
        crate::shell::tour::workspace_drawn(window);
        // Its Mac was removed in Settings: back to this Mac's, rather than a sidebar with no name. Unsaved
        // edits stay in sight until they're dealt with: put aside, nothing would lead back to them.
        if self.remote.as_ref().is_some_and(|(machine, _)| crate::machines::get(*machine, cx).is_none())
            && self.linked.as_ref().is_none_or(|linked| linked.editor.read(cx).unsaved(cx).is_empty())
        {
            self.leave_remote(cx);
        }
        self.report_attention(window, cx);
        self.follow_simulator(cx);
        if crate::shell::tour::wants_pane(window)
            && let Some(pane) = self.tour_pane(cx).or_else(|| Some(self.layout.rows.first()?.cells.first()?.id))
        {
            self.reveal_pane(pane, cx);
        }
        // Pull requests is made once gh is known to be signed in, which is found after the window
        // opens; a window that opens on a repo without switching makes it here.
        self.refresh_pull_requests_view(window, cx);
        self.sync_conversations(window, cx);
        self.sync_remote_conversations(window, cx);
        self.sync_review(window, cx);
        self.keyboard_in = self.layout.focused_tab().filter(|tab| self.is_looking_at(*tab, window, cx));
        self.remote_keyboard = self.remote_with_keyboard(window, cx);
        // With nothing holding the keyboard (Akyba just came forward, a dialog just closed),
        // shortcuts would reach nothing: the workspace takes it.
        if window.focused(cx).is_none() {
            let focus = self.focus.clone();
            cx.defer_in(window, move |_, window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&focus, cx);
                }
            });
        }
        let linked = self.remote.is_some();
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(len(chrome::pane_gap()))
            // No fill: the title bar and the gaps are the ground the root view paints. The status
            // bar's card sets the space below.
            .text_color(theme::color(color::INK))
            .font_family(akyba_design::look().sans)
            // Every line at the text weight unless it says otherwise: GPUI would draw it at 400.
            .font_weight(theme::text_weight())
            .track_focus(&self.focus)
            .key_context(self.key_context())
            .map(|element| Self::palette_actions(element, linked, cx))
            .map(|element| Self::clipboard_actions(element, linked, cx))
            .offer(
                linked,
                cx.listener(|this, _: &NewTab, window, cx| {
                    if this.remote.is_some() {
                        this.new_remote_terminal(cx);
                    } else {
                        this.open_terminal(Placement::New, window, cx);
                    }
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SplitRight, window, cx| {
                    this.open_terminal(Placement::Right, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SplitDown, window, cx| {
                    this.open_terminal(Placement::Down, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &CloseTab, window, cx| {
                    if this.close_typed_in(window, cx) {
                        return;
                    }
                    match this.pane_meant(window, cx) {
                        Some(Meant::Here(tab)) => this.close_tab(tab, window, cx),
                        Some(Meant::There(pane)) => this.close_remote(&pane, window, cx),
                        None => {}
                    }
                }),
            )
            .map(|root| Self::on_cycle_actions(root, linked, cx))
            .map(|root| Self::on_close_files_actions(root, linked, cx))
            .map(|root| Self::on_more_actions(root, linked, cx))
            .offer(
                linked,
                cx.listener(|this, _: &FocusLeft, window, cx| {
                    this.go_beside(Direction::Left, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &FocusRight, window, cx| {
                    this.go_beside(Direction::Right, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &FocusUp, window, cx| {
                    this.go_beside(Direction::Up, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &FocusDown, window, cx| {
                    this.go_beside(Direction::Down, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &ToggleMaximize, window, cx| match this.pane_meant(window, cx) {
                    Some(Meant::There(pane)) => {
                        this.remember_remote_pane(&pane, cx);
                        this.toggle_remote_maximized(cx);
                    }
                    Some(Meant::Here(_)) => this.update_layout(window, cx, Layout::toggle_maximize),
                    None => {}
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SwitchPaneView, window, cx| {
                    if let Some(Meant::Here(tab)) = this.pane_meant(window, cx) {
                        this.switch_view(tab, window, cx);
                    }
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &UseConversations, _, cx| {
                    this.change_settings(|settings| settings.pane_view = PaneView::Conversation, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &UseTerminals, _, cx| {
                    this.change_settings(|settings| settings.pane_view = PaneView::Terminal, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &EvenOutPanes, window, cx| {
                    this.update_layout(window, cx, Layout::even_out);
                }),
            )
            .offer(linked, cx.listener(|this, _: &ToggleGridScroll, _, cx| this.toggle_grid_scroll(cx)))
            .offer(linked, cx.listener(|this, _: &NextAttention, window, cx| this.next_attention(window, cx)))
            .map(|root| Self::remote_actions(root, linked, cx))
            .offer(linked, cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .offer(
                linked,
                cx.listener(|this, _: &ToggleEditor, window, cx| {
                    if !this.review_editor(window, cx) {
                        this.toggle_editor(cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &crate::review::ReviewBranch, window, cx| this.review_branch(window, cx)))
            .on_action(cx.listener(|this, _: &crate::review::BackToAgents, _, cx| this.leave_review(cx)))
            .on_action(cx.listener(|this, _: &crate::review::EscapeReview, window, cx| this.escape_review(window, cx)))
            .offer(linked, cx.listener(|_, _: &OpenProject, window, cx| Self::open_project(window, cx)))
            .offer(linked, cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
            .offer(linked, cx.listener(Self::show_devices))
            .offer(linked, cx.listener(|this, _: &SaveFile, _, cx| this.save_file(cx)))
            .offer(
                linked,
                cx.listener(|this, _: &OpenTicketPicker, window, cx| {
                    ticket_picker::open(cx.weak_entity(), this.tracker.connected(), window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &FocusPane1, window, cx| this.go_to_nth(1, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane2, window, cx| this.go_to_nth(2, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane3, window, cx| this.go_to_nth(3, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane4, window, cx| this.go_to_nth(4, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane5, window, cx| this.go_to_nth(5, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane6, window, cx| this.go_to_nth(6, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane7, window, cx| this.go_to_nth(7, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane8, window, cx| this.go_to_nth(8, window, cx)))
            .offer(linked, cx.listener(|this, _: &FocusPane9, window, cx| this.go_to_nth(9, window, cx)))
            // What can't be done on a linked Mac has no handler above: its shortcut ends up here.
            .when(linked, |root| root.on_key_down(cx.listener(Self::say_whats_off)))
            .child(self.render_titlebar(window, cx))
            .child(self.render_workbench(window, cx))
            .child(self.status_bar.clone())
            .child(self.corner.clone())
            .children(self.render_repo_menu_at(cx))
    }
}

/// A cached view's room: all of what its parent gives it, as the files and changes take.
fn fill() -> gpui_kit::StyleRefinement {
    gpui_kit::StyleRefinement::default().size_full()
}

#[expect(clippy::cast_possible_truncation, reason = "a simulator's shape fits an f32")]
fn to_f32(value: f64) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::{Direction, drop_side, even_divider, move_divider};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn a_dropped_tab_splits_on_the_nearest_edge_or_joins_in_the_middle() {
        let pane = Bounds::new(point(px(100.), px(50.)), size(px(400.), px(200.)));
        let at = |x: f32, y: f32| drop_side(pane, point(px(x), px(y)));
        assert_eq!(at(110., 150.), Some(Direction::Left));
        assert_eq!(at(490., 150.), Some(Direction::Right));
        assert_eq!(at(300., 60.), Some(Direction::Up));
        assert_eq!(at(300., 240.), Some(Direction::Down));
        assert_eq!(at(300., 150.), None);
    }

    #[test]
    fn moves_a_divider_and_keeps_the_pair_total() {
        let sizes = move_divider(&[1.0, 1.0, 2.0], 0, 0.125);
        assert!((sizes[0] - 0.5).abs() < 1e-6 && (sizes[1] - 1.5).abs() < 1e-6 && (sizes[2] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn evens_out_the_two_neighbours_of_a_divider() {
        let sizes = even_divider(&[1.0, 0.5, 1.5, 2.0], 1);
        assert!((sizes[1] - 1.0).abs() < 1e-6 && (sizes[2] - 1.0).abs() < 1e-6);
        assert!((sizes[0] - 1.0).abs() < 1e-6 && (sizes[3] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn keeps_both_neighbours_above_the_minimum() {
        let sizes = move_divider(&[1.0, 1.0], 0, 0.0);
        assert!((sizes[0] - 2.0 * 0.08).abs() < 1e-6);
        let sizes = move_divider(&[1.0, 1.0], 0, 1.0);
        assert!((sizes[1] - 2.0 * 0.08).abs() < 1e-6);
    }
}
