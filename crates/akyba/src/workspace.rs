//! The window's root: the title bar and the grid of terminal panes, each with tabs.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use akyba_bridge::{Bridge, HookCall};
use akyba_core::agent_state::{AgentState, tab_title};
use akyba_core::agents::Agent;
use akyba_core::best_of;
use akyba_core::checks;
use akyba_core::conversation_view::PaneView;
use akyba_core::git;
use akyba_core::grid_scroll::{self, Side, Span};
use akyba_core::identity::Identity;
use akyba_core::layout::{Cell, CellId, Direction, Layout, RowId, TabId};
use akyba_core::limits::{self, Choice as CarryOn};
use akyba_core::multi_repo;
use akyba_core::overlap;
use akyba_core::phone::simulators::Simulator;
use akyba_core::ports;
use akyba_core::pull_request::{self, ChecksState, PrState, PullRequest, ReviewNotes};
use akyba_core::recipe::{self, Source};
use akyba_core::routines::Routine;
use akyba_core::servers::{self, Server, Service};
use akyba_core::session_name::rename_for_prompt;
use akyba_core::session_usage::{self, Tally, Tokens};
use akyba_core::shared_env;
use akyba_core::snapshot::{self, Snapshot};
use akyba_core::teams::{self, Team};
use akyba_core::tracker::{Choice, Scope, Ticket};
use akyba_core::usage::Limit;
use akyba_core::waiting::{self, Waiting};
use akyba_core::worktree_include;
use akyba_core::worktrees::Worktree;
use akyba_design::{color, radius, shadow, space};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::{
    Action, AnyElement, AppContext as _, Bounds, ClickEvent, Context, CursorStyle, DragMoveEvent, Entity, FocusHandle,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    PathPromptOptions, Pixels, Point, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription,
    Task, Window, actions, div, point, prelude::FluentBuilder as _, px, relative,
};

use crate::changes_view::{ChangesEvent, ChangesView};
use crate::chrome;
use crate::clickup;
use crate::editor_view::{CloseFile, EditorView};
use crate::files_view::{FilesEvent, FilesView};
use crate::menu;
use crate::review_comments::{SendToAgent, Touched};
use crate::session::{self, SavedGrid, SavedGroup, SavedPage, SavedTab};
use crate::settings::{self, AppearanceSetting, Panels, Settings};
use crate::status_bar::StatusBar;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::tickets_view::TicketsView;
use crate::tracker;
use crate::unsaved::{self, Unsaved};
use crate::{dock, github, menu_bar, notify, palette, settings_view, ticket_picker};
use akyba_core::linked_actions::{self, Meant};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;
use std::sync::Arc;

mod limit_switch;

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
    /// Who can carry on (`akyba_core::limits::who_can`): the same agent's other accounts first,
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
    let shortcut = || crate::keymap::SHORTCUTS.iter().find(|known| (known.action)().name() == action);
    command.or_else(|| shortcut().map(|shortcut| shortcut.name))
}

/// Every command the command palette offers: its name, its icon, and the action it runs (whose
/// shortcut the palette shows).
pub fn commands() -> Vec<(&'static str, &'static str, Box<dyn gpui_kit::Action>)> {
    vec![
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
        ("New agent", "square-plus", Box::new(OpenTicketPicker)),
        ("Send to several agents", "send", Box::new(SendToSeveral)),
        ("Best of N: one task, several agents", "git-fork", Box::new(BestOfN)),
        ("Compare attempts", "git-compare", Box::new(CompareAttempts)),
        ("Search sessions and resume one", "text-search", Box::new(SearchSessions)),
        ("Automations: agents on a schedule", "calendar-clock", Box::new(ShowRoutines)),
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
        ("Add a repository", "folder", Box::new(OpenProject)),
        ("Settings", "settings", Box::new(OpenSettings)),
        ("Devices: connect a phone, iPad or another Mac", "monitor-smartphone", Box::new(ShowDevices)),
        ("Check for updates", "square-arrow-right", Box::new(crate::CheckForUpdates)),
        ("Keyboard shortcuts", "keyboard", Box::new(crate::help::ShowShortcuts)),
        ("What's new in this version", "sparkles", Box::new(crate::help::ShowWhatsNew)),
        ("Take the tour", "map", Box::new(crate::help::TakeTour)),
        ("Getting started", "list-checks", Box::new(crate::help::GettingStarted)),
        ("Documentation", "book-open", Box::new(crate::help::OpenDocs)),
        ("Report a problem", "bug", Box::new(crate::help::ReportProblem)),
    ]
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
const TITLEBAR_REST: f32 = 280.;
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
    conversations: HashMap<TabId, Entity<crate::conversation_view::ConversationView>>,
    /// Panes switched by hand (their ⋯, ⌥⌘T) to the other view than the setting's.
    switched: HashSet<TabId>,
    /// A linked Mac's panes showing their conversation, by the Mac's key and the pane's id there.
    remote_conversations: HashMap<(u64, String), Entity<crate::conversation_view::ConversationView>>,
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
    /// The folder the sidebar shows: the project, or the focused pane's worktree.
    root: PathBuf,
    /// Whether the sidebar follows the focused pane's worktree.
    follow_pane: bool,
    /// Open files, in the top panel: the showing repo's.
    editor: Entity<EditorView>,
    /// The other repos' open files, put aside with their grids.
    editors: HashMap<PathBuf, Entity<EditorView>>,
    /// Along the window's foot: problems, the language server, the cursor, the branch.
    status_bar: Entity<StatusBar>,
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
    /// The account each tab's agent was started on, by its id (`akyba_core::accounts::MAIN` for the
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
    called: HashMap<TabId, akyba_core::agent_state::Called>,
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
    /// The agent team each pane's session leads, if any.
    teams: HashMap<TabId, Team>,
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
    pull_requests_view: Option<Entity<crate::pull_requests_view::PullRequestsView>>,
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
}

/// A linked Mac's repo shown as this Mac's are (Machines): the same tree, changes list and editor,
/// fed by the link instead of this disk and git.
struct LinkedRoot {
    machine: u64,
    root: String,
    files: Entity<FilesView>,
    changes: Entity<ChangesView>,
    editor: Entity<EditorView>,
    pull_requests: Entity<crate::pull_requests_view::PullRequestsView>,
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

/// An agent's turn, saved before and after (`akyba_core::snapshot`), so its files can go back.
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
    view: Option<Entity<crate::simulator_view::SimulatorView>>,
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
        Some(("file-plus", "New file", Box::new(crate::files_view::NewFile))),
        Some(("folder-plus", "New folder", Box::new(crate::files_view::NewFolder))),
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

/// A group's agents' states: a mark and its count for each state that has panes, the most urgent
/// first. Every count shows, 1 included, in `digits` slots a widest digit wide, `digits` being the
/// longest count among the rows shown together, so a 12 in one row can't push its marks out of line
/// with a 1 in another, whatever widths the face gives its digits. The phone draws the same.
fn state_summary(states: &[AgentState], digits: usize, cx: &gpui_kit::App) -> gpui_kit::Div {
    #[expect(clippy::cast_precision_loss, reason = "a count has a few digits")]
    let slot = chrome::digit_width(text::META, cx) * digits as f32;
    div().flex().items_center().gap(len(space::SPACE_3)).children(
        akyba_core::agent_state::group_counts(states).into_iter().map(|(state, count)| {
            div().flex().items_center().gap(len(space::SPACE_2)).child(chrome::state_mark(state)).child(
                div()
                    .flex_none()
                    .w(slot)
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(count.to_string()),
            )
        }),
    )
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
    for sources in tabs {
        let toplevel = git::toplevel(&sources.dir);
        let checkout = toplevel.clone().and_then(|root| git::branch(&root).map(|branch| Checkout { root, branch }));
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
        let detached = toplevel
            .as_ref()
            .filter(|_| checkout.is_none())
            .and_then(|root| git::head(root).map(|commit| PrLookup::Commit(root.clone(), commit)));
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
            .then(|| git::origin_url(&project).and_then(|url| akyba_core::github_issues::repo_of_remote(&url)))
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
    crate::login::apply(settings.open_at_login);
    crate::updates::set_automatic(settings.check_for_updates);
    cx.set_global(settings.editor.clone());
    akyba_terminal::view::OPTION_AS_META.store(settings.terminal.option_as_meta, Ordering::Relaxed);
    akyba_terminal::view::COPY_ON_SELECT.store(settings.terminal.copy_on_select, Ordering::Relaxed);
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

/// Quits, asking first while agents work (Settings → General → Ask before quitting).
fn quit_asking_agents(cx: &mut gpui_kit::App) {
    let working: usize = WORKING.with_borrow(|working| working.values().sum());
    if working == 0 || !crate::settings::load().ask_before_quitting {
        unsaved::quit(cx);
        return;
    }
    let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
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
    let path = std::env::temp_dir().join(format!("akyba-{}.sock", std::process::id()));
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
        .font_weight(FontWeight::MEDIUM)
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
        .font_weight(FontWeight::MEDIUM)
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

/// A pane whose agent team has messages waiting: the team's mark and how many, in blue. It opens the
/// team; the rest of the team (members, tasks) is in the pane's ⋯.
fn team_unread_chip(cell: CellId, tab: TabId, team: &Team, cx: &mut Context<Workspace>) -> Option<impl IntoElement> {
    let unread = team.unread();
    (unread > 0).then(|| {
        let s = if unread == 1 { "" } else { "s" };
        let tip = format!("{unread} unread message{s} in the team: open it");
        div()
            .id(("team-chip", cell.key()))
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(TAB_HEIGHT))
            .px(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .text_scale(text::META)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::word(color::BLUE))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .child(chrome::icon("users", icon::SM, theme::color(color::BLUE)))
            .child(unread.to_string())
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this: &mut Workspace, _, window, cx| {
                let title = this.teams.get(&tab).map(|team| team.name.clone()).unwrap_or_default();
                crate::team_view::open(cx.weak_entity(), tab, title, window, cx);
            }))
    })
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
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color(color::INK_MUTED))
        .child(chrome::icon("triangle-alert", icon::SM, theme::color(color::AMBER_TEXT)))
        .child(count.to_string())
        .tooltip(crate::chrome::tip_saying(tip))
}

/// The strip under a linked Mac's pane while files are on their way to it, as the limit's is: what
/// and how far, with a ✕ to stop it, or why they weren't sent.
fn render_transfer(key: u64, pane: &str, cx: &gpui_kit::App) -> Option<AnyElement> {
    use crate::machine_transfer::Shown;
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
        crate::machine_transfer::stop(key, &pane_id, cx);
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
        // Agent teams message each other inside a pane without a hook for every message; their
        // files are small, so every few seconds keeps the team chips current.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this.update(cx, Workspace::refresh_teams).is_err() {
                    break;
                }
            }
        })
        .detach();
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
        Self {
            status_bar,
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
            teams: HashMap::new(),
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
            check_runs: HashMap::new(),
            roots,
            root: project.clone(),
            // Off to begin with: the sidebar stays on the repo until you ask it to follow panes.
            follow_pane: false,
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

    /// Shows the editor panel. A maximised pane covers it, so the pane is restored first.
    fn show_editor(&mut self) {
        self.panels.editor = true;
        self.uncover();
    }

    /// The sidebar's button and shortcut (⌘B). A maximised pane covers the sidebar, so asking for
    /// it then restores the pane and shows it, rather than toggling something unseen.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.panels.sidebar = self.uncover() || !self.panels.sidebar;
        self.remember_panels(cx);
        cx.notify();
    }

    /// The editor's button and shortcut (⌘E), the same way as the sidebar's.
    fn toggle_editor(&mut self, cx: &mut Context<Self>) {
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

    /// A tree and a changes list for `root`. A file picked in the tree opens in the editor; a new
    /// git state makes the changes list read again.
    fn root_views(root: &Path, window: &mut Window, cx: &mut Context<Self>) -> RootViews {
        let files = cx.new(|cx| FilesView::new(root, cx));
        let changes = cx.new(|cx| ChangesView::new(root, cx));
        let files_events = {
            let changes = changes.clone();
            cx.subscribe_in(&files, window, move |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::Open(path) => this.open_file(path, window, cx),
                FilesEvent::GitChanged => {
                    changes.update(cx, ChangesView::reload);
                    this.status_bar.update(cx, StatusBar::refresh);
                }
                FilesEvent::Changed(paths) => {
                    // A file open in a repo out of sight is kept current too.
                    for editor in std::iter::once(&this.editor).chain(this.editors.values()) {
                        editor.update(cx, |editor, cx| editor.files_changed(paths, window, cx));
                    }
                }
            })
        };
        let changes_events = Self::follow_changes(&changes, window, cx);
        // Whether there's a schema to draw is a walk of the folder: off the main thread.
        let folder = root.to_owned();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn({
                    let folder = folder.clone();
                    async move {
                        // Only when there's something to draw: SQL files alone (a dbt project's
                        // models) aren't a schema.
                        let schema = !akyba_core::schema::find_sources(&folder).is_empty()
                            && !akyba_core::schema::load(&folder).tables.is_empty();
                        (schema, akyba_core::dbt::find_projects(&folder).into_iter().next())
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
            branch: git::branch(root),
            has_schema: false,
            dbt_project: None,
            _events: [files_events, changes_events],
        }
    }

    /// The linked Mac's repo showing, by the machine's key and the repo's id there.
    pub fn remote_repo(&self) -> Option<(u64, String)> {
        self.remote.clone()
    }

    /// The views of the folder the sidebar shows.
    fn current_root(&self) -> &RootViews {
        self.roots.get(&self.root).or_else(|| self.roots.get(&self.project)).expect("the project's views exist")
    }

    /// Points the sidebar at the focused pane's worktree when following, else at the project.
    fn sync_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane_folder = self
            .follow_pane
            .then(|| self.layout.focused_tab().and_then(|tab| self.terminals.get(&tab)))
            .flatten()
            .map(|view| view.read(cx).cwd.clone());
        let target =
            pane_folder.map_or_else(|| self.project.clone(), |folder| git::toplevel(&folder).unwrap_or(folder));
        if let Some(owner) = self.project_of(&target) {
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
            cx.listener(|this, _: &crate::help::ShowShortcuts, window, cx| {
                this.open_settings_on(Some(settings_view::Section::Keymap), window, cx);
            }),
        )
        .offer(
            linked,
            cx.listener(|_, _: &crate::help::ShowWhatsNew, window, cx| crate::help::open_whats_new(window, cx)),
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
        let repos = akyba_core::shown_path::distinct(repos)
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

    /// The repo of this window that `folder` belongs to: the repo itself, a folder inside it, or
    /// one of its worktrees.
    fn project_of(&self, folder: &Path) -> Option<PathBuf> {
        if let Some(project) = self.projects.iter().find(|project| folder.starts_with(project)) {
            return Some(project.clone());
        }
        let main = git::main_worktree(folder)?;
        self.projects.iter().find(|project| **project == main).cloned()
    }

    /// Shows `project` in the sidebar and makes it where new tabs open. Choosing a repo by hand
    /// stops the sidebar following panes, so the choice sticks.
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

    /// Shows `group`'s grid in place of the one showing, and makes its repo the selected one.
    pub fn show_group(&mut self, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != group {
            // Each group keeps its own open files, as it keeps its own grid.
            let next = self.editors.remove(&group).unwrap_or_else(|| Self::new_editor(window, cx));
            let hidden = std::mem::replace(&mut self.editor, next);
            self.editors.insert(self.page.clone(), hidden);
            let editor = self.editor.clone();
            self.status_bar.update(cx, |bar, cx| bar.set_editor(editor, cx));
        }
        self.show_page(&group);
        self.project = self.repo_of_group(&group);
        self.last_group.insert(self.project.clone(), group);
        if !self.roots.contains_key(&self.project) {
            let views = Self::root_views(&self.project, window, cx);
            self.roots.insert(self.project.clone(), views);
        }
        self.root = self.project.clone();
        let root = self.root.clone();
        self.status_bar.update(cx, |bar, cx| bar.set_root(&root, cx));
        self.refresh_pull_requests_view(window, cx);
        cx.notify();
    }

    /// The repo a group is of: itself for a repo's Ungrouped.
    fn repo_of_group(&self, group: &Path) -> PathBuf {
        if let Some(known) = self.groups.iter().find(|known| known.key == group) {
            return known.repo.clone();
        }
        self.projects.iter().find(|repo| *repo == group).cloned().unwrap_or_else(|| self.project.clone())
    }

    /// Every group's grid: the one showing, then those put aside.
    fn group_grids(&self) -> Vec<(PathBuf, &Layout)> {
        std::iter::once((self.page.clone(), &self.layout))
            .chain(self.pages.iter().map(|(group, grid)| (group.clone(), grid)))
            .collect()
    }

    /// A repo's groups in the sidebar's order: its Ungrouped, then its groups as they were made.
    fn groups_of(&self, repo: &Path) -> Vec<PathBuf> {
        std::iter::once(repo.to_owned())
            .chain(self.groups.iter().filter(|group| group.repo == repo).map(|group| group.key.clone()))
            .collect()
    }

    /// A group's name; a repo's Ungrouped is "Ungrouped".
    fn group_name(&self, group: &Path) -> String {
        self.groups
            .iter()
            .find(|known| known.key == group)
            .map_or_else(|| "Ungrouped".to_owned(), |known| known.name.clone())
    }

    /// The group whose grid holds `tab`.
    fn group_of(&self, tab: TabId) -> Option<PathBuf> {
        self.group_grids().into_iter().find(|(_, grid)| grid.tabs().any(|t| t == tab)).map(|(group, _)| group)
    }

    /// A repo's groups for a phone, in the sidebar's order, without its Ungrouped: each one's key
    /// and name.
    pub fn phone_groups(&self, repo: &Path) -> Vec<(PathBuf, String)> {
        self.groups
            .iter()
            .filter(|group| group.repo == repo)
            .map(|group| (group.key.clone(), group.name.clone()))
            .collect()
    }

    /// The group `tab` is in for a phone: none in its repo's Ungrouped.
    pub fn phone_group_of(&self, tab: TabId) -> Option<PathBuf> {
        self.group_of(tab).filter(|group| self.groups.iter().any(|known| known.key == *group))
    }

    /// Whether `group` is one of this window's groups.
    pub fn has_group(&self, group: &Path) -> bool {
        self.groups.iter().any(|known| known.key == group)
    }

    /// Moves `tab` into `group`, or into its repo's Ungrouped with none: for a phone.
    pub fn move_to_group_or_ungrouped(
        &mut self,
        tab: TabId,
        group: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(from) = self.group_of(tab) else { return false };
        let to = match group {
            Some(group) if self.has_group(&group) => group,
            Some(_) => return false,
            None => self.repo_of_group(&from),
        };
        self.move_to_group(tab, to, window, cx);
        true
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

    /// The repo's open pull requests under the files, foldable: a header (a chevron, "Pull requests"
    /// and the count) that folds it, and the list, as tall as its pull requests up to eight.
    fn render_pull_requests_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Hidden while `gh` isn't signed in, and for a repo with no remote on GitHub.
        let view = self.pull_requests_view.clone().filter(|view| {
            crate::github::known_ready() && crate::github::on_github(&view.read(cx).repo) != Some(false)
        })?;
        Some(self.pull_requests_section(view, cx))
    }

    /// The Pull requests section around a list: this Mac's repo's, or a linked Mac's.
    fn pull_requests_section(
        &self,
        view: Entity<crate::pull_requests_view::PullRequestsView>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = view.read(cx).count();
        let open = self.section_open("pull-requests");
        // A pull request is its title and a line under it.
        let rows = f32::from(u8::try_from(count.unwrap_or(1).clamp(1, 8)).unwrap_or(8));
        // The search over the list takes a control's height and the gaps over and under it, so the rows keep
        // their room; the height follows every open pull request, not what the search found, so
        // the sidebar doesn't move as it's typed.
        let search =
            if view.read(cx).searchable() { chrome::CONTROL_HEIGHT + 2. * akyba_design::space::SPACE_1 } else { 0. };
        let header =
            chrome::section_header("pull-requests-section", open, "Pull requests", chrome::row_name(false), count)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_section("pull-requests", cx)));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(header)
            .when(open, |section| {
                section.child(div().flex_none().h(px(akyba_design::size::ROW * 2. * rows + search)).child(view))
            })
            .into_any_element()
    }

    /// Starts an agent on a pull request in the repo showing: on the linked Mac when it's that
    /// Mac's, in the group showing there; else here, as Start does.
    pub fn start_pull_request_anywhere(
        &mut self,
        pr: akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote.is_none() {
            self.start_pull_request(pr, agent, window, cx);
            return;
        }
        self.start_pull_request_anywhere_now(&pr, agent, cx);
    }

    /// Starts an agent on a pull request on the linked Mac showing, in the group showing there.
    fn start_pull_request_anywhere_now(
        &mut self,
        pr: &akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        cx: &mut Context<Self>,
    ) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let start = akyba_core::phone::protocol::FromPhone::StartPullRequest {
            repo: repo.clone(),
            number: pr.number,
            agent: Some(akyba_core::phone::protocol::agent_name(agent).to_owned()),
            group: self.remote_group.clone(),
            account: self.remote_account(agent),
        };
        crate::machines::tell(key, &start, cx);
        // Which pane works on it shows once it's started.
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            cx.update(|cx| {
                crate::machines::tell(key, &akyba_core::phone::protocol::FromPhone::PullRequests { repo }, cx);
            });
        })
        .detach();
    }

    /// Asks for a new group's name on the linked Mac (`suggested` filled in), makes it there, and
    /// once that Mac lists it, starts an agent on `pr` in it and shows it.
    pub fn start_pull_request_in_new_remote_group(
        pr: akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let suggested = format!("#{} {}", pr.number, pr.title);
        let weak = cx.weak_entity();
        crate::files_view::ask_name(
            "New group",
            String::new(),
            suggested,
            "Create group",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::groups::name(&typed).ok_or("Give the group a name.")?;
                let pr = pr.clone();
                let _ = weak.update(cx, |this, cx| this.start_in_new_remote_group(pr, agent, name, cx));
                Ok(())
            },
        );
    }

    /// Makes the group `name` on the linked Mac showing and, once that Mac lists it (a new group by
    /// that name, within ten seconds), starts an agent on `pr` in it and shows it.
    pub fn start_in_new_remote_group(
        &mut self,
        pr: akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let known: Vec<String> = Self::remote_groups(key, &repo, cx).into_iter().map(|(id, _)| id).collect();
        let new_group =
            akyba_core::phone::protocol::FromPhone::NewGroup { repo: repo.clone(), name: name.clone(), pane: None };
        crate::machines::tell(key, &new_group, cx);
        cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let found = cx.update(|cx| {
                    Self::remote_groups(key, &repo, cx)
                        .into_iter()
                        .find(|(id, named)| *named == name && !known.contains(id))
                        .map(|(id, _)| id)
                });
                if let Some(group) = found {
                    let _ = this.update(cx, |this, cx| {
                        this.remote_group = Some(group);
                        this.start_pull_request_anywhere_now(&pr, agent, cx);
                        cx.notify();
                    });
                    return;
                }
            }
        })
        .detach();
    }

    /// A linked Mac's repo's groups, by id and name.
    fn remote_groups(key: u64, repo: &str, cx: &gpui_kit::App) -> Vec<(String, String)> {
        crate::machines::get(key, cx)
            .and_then(|machine| machine.repos.iter().find(|known| known.id == repo))
            .map(|known| known.groups.iter().map(|group| (group.id.clone(), group.name.clone())).collect())
            .unwrap_or_default()
    }

    /// Shows a linked Mac's pane wherever it is: its repository's tab, its group, the keyboard.
    pub fn show_remote_pane(&mut self, key: u64, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let repo = crate::machines::get(key, cx)
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .map(|known| known.repo.clone());
        let Some(repo) = repo else { return };
        self.select_remote(key, repo, window, cx);
        self.focus_remote_pane(pane, window, cx);
    }

    /// Shows one of the linked Mac's panes, in its group, with the keyboard.
    pub fn focus_remote_pane(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, _)) = self.remote.clone() else { return };
        let group = crate::machines::get(key, cx)
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .map(|known| known.group.clone());
        if let Some(group) = group {
            self.remote_group = group;
        }
        self.focus_remote(key, pane, window, cx);
    }

    /// ⌘R: folds the sidebar's Pull requests when it shows, else shows the sidebar with it open.
    fn toggle_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.sidebar && self.section_open("pull-requests") {
            self.toggle_section("pull-requests", cx);
        } else {
            self.show_pull_requests(window, cx);
        }
    }

    /// Opens the sidebar's Pull requests, for spikes.
    pub fn open_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_pull_requests(window, cx);
    }

    /// The Pull requests section of the sidebar open, for the selected repo, the sidebar showing.
    fn show_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.sidebar = true;
        if !self.section_open("pull-requests") {
            self.toggle_section("pull-requests", cx);
        }
        self.refresh_pull_requests_view(window, cx);
        cx.notify();
    }

    /// Makes the Pull requests tab again when it shows another repo's (or none yet).
    fn refresh_pull_requests_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Made as soon as gh is known to be signed in, so the tab's count shows before it's opened.
        if !crate::github::known_ready()
            || self.pull_requests_view.as_ref().is_some_and(|view| view.read(cx).repo == self.project)
        {
            return;
        }
        let (workspace, repo) = (cx.weak_entity(), self.project.clone());
        self.pull_requests_view =
            Some(cx.new(|cx| crate::pull_requests_view::PullRequestsView::new(workspace, repo, window, cx)));
    }

    /// The pane already working on `pr`: one named after it, or on its branch.
    pub fn pane_for_pull_request(&self, pr: &akyba_core::open_pull_requests::OpenPullRequest) -> Option<TabId> {
        let named = format!("#{} ", pr.number);
        let branch = akyba_core::open_pull_requests::branch(pr);
        self.all_tabs().into_iter().find(|tab| {
            self.names.get(tab).is_some_and(|name| name.starts_with(&named))
                || self
                    .checkouts
                    .get(tab)
                    .is_some_and(|checkout| checkout.branch == pr.branch || checkout.branch == branch)
        })
    }

    /// Starts `agent` on an open pull request: its branch, fetched off the main thread, checked out
    /// in a worktree of its own, in a pane named after it, in the group showing or a new one named
    /// after it, as chosen.
    pub fn start_pull_request(
        &mut self,
        pr: akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.project.clone();
        Self::start_pull_request_in(repo, pr, agent, None, Box::new(|_, _| {}), window, cx);
    }

    /// Starts `agent` on `pr` in `repo`, in `group` when one is given, then tells `started` the
    /// pane, or none when it didn't start (a phone waits for it).
    pub fn start_pull_request_in(
        repo: PathBuf,
        pr: akyba_core::open_pull_requests::OpenPullRequest,
        agent: Agent,
        group: Option<PathBuf>,
        started: Started,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = akyba_core::open_pull_requests::branch(&pr);
        cx.spawn_in(window, async move |this, cx| {
            let fetched = {
                let (repo, branch) = (repo.clone(), branch.clone());
                cx.background_spawn(async move { crate::github::fetch_pull_request(&repo, pr.number, &branch) }).await
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(why) = fetched {
                    notify::post(
                        &format!("pull-request-{}", pr.number),
                        &format!("#{} didn't start", pr.number),
                        &why,
                        false,
                    );
                    started(None, cx);
                    return;
                }
                let name = format!("#{} {}", pr.number, pr.title);
                let Some(tab) = this.start_work(&repo, (&branch, &pr.title), None, true, window, cx) else {
                    started(None, cx);
                    return;
                };
                if let Some(group) = group.filter(|group| this.has_group(group)) {
                    this.move_to_group(tab, group, window, cx);
                }
                started(Some(tab), cx);
                this.names.insert(tab, name);
                // Its first message, as the repo has it, the same for every agent.
                let template = this.settings.project(&repo).pull_request_message;
                let message = akyba_core::open_pull_requests::first_message(&template, &pr);
                this.type_into(tab, &agent.start(message.as_deref(), settings::shell_quote), cx);
            });
        })
        .detach();
    }

    /// The pane's group, in its ⋯ (and on a right click): the other groups to move it to, a new one,
    /// and out of its group when it's in one.
    fn group_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let mark = |name: &'static str| chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let weak = cx.weak_entity();
        let mut facts = vec![menu::Fact::heading("Add to group")];
        for group in self.groups_of(&self.project).into_iter().skip(1).filter(|group| *group != self.page) {
            let (weak, name) = (weak.clone(), self.group_name(&group));
            facts.push(menu::Fact::new(mark("layers"), name).act(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.move_to_group(tab, group.clone(), window, cx));
            }));
        }
        let made = weak.clone();
        facts.push(menu::Fact::new(mark("plus"), "New group…").act(move |window, cx| {
            let _ = made.update(cx, |_, cx| {
                Self::ask_group_name(
                    String::new(),
                    move |this, group, window, cx| this.move_to_group(tab, group, window, cx),
                    window,
                    cx,
                );
            });
        }));
        if self.page != self.project {
            let ungrouped = self.project.clone();
            facts.push(menu::Fact::new(mark("x"), "Remove from group").act(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.move_to_group(tab, ungrouped.clone(), window, cx));
            }));
        }
        facts
    }

    /// The selected repo's groups for New agent's chip: each one's key, name, and whether it's the
    /// repo's Ungrouped.
    pub fn group_choices(&self) -> Vec<(PathBuf, String, bool)> {
        self.groups_of(&self.project)
            .into_iter()
            .map(|group| {
                let name = self.group_name(&group);
                let ungrouped = group == self.project;
                (group, name, ungrouped)
            })
            .collect()
    }

    /// The group New agent starts in (its name), and whether the work gets a group of its own.
    pub fn group_choice(&self) -> (String, bool) {
        (self.group_name(&self.page), self.next_work_in == Destination::NewGroup)
    }

    /// Sets where New agent starts the work: in the group showing, or a new one.
    pub fn choose_destination(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.next_work_in = destination;
        cx.notify();
    }

    /// When New agent chose a group of its own for the work: makes it, named `name`, and shows it,
    /// so the work starts there.
    fn group_for_work(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.next_work_in) == Destination::NewGroup {
            let name = akyba_core::groups::name(name).unwrap_or_else(|| "New group".to_owned());
            let group = self.new_group(name, cx);
            self.show_group(group, window, cx);
        }
    }

    /// Shows the selected repo's next (or previous) group.
    fn cycle_group(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            let ids = Self::remote_groups(key, &repo, cx).into_iter().map(|(id, _)| Some(id));
            let groups: Vec<Option<String>> = std::iter::once(None).chain(ids).collect();
            if let Some(group) = akyba_core::groups::next(&groups, &self.remote_group, forward) {
                self.show_remote_group(group, window, cx);
            }
            return;
        }
        let groups = self.groups_of(&self.project);
        if let Some(group) = akyba_core::groups::next(&groups, &self.page, forward) {
            self.go_to_group(group, window, cx);
        }
    }

    /// Whether the groups of the repo showing can be put in another order: always this Mac's, a
    /// linked Mac's when its Akyba knows how.
    fn groups_reorder(&self, cx: &gpui_kit::App) -> bool {
        self.remote
            .as_ref()
            .is_none_or(|(key, _)| crate::machines::get(*key, cx).is_some_and(|machine| machine.move_group))
    }

    /// What a group's ⋯ holds, the `index`th line of the sidebar's list: renaming and deleting.
    /// Groups are put in another order by dragging them.
    fn group_menu(&self, index: usize) -> Vec<menu::Item> {
        let mut items: Vec<menu::Item> = Vec::new();
        if index > 0 {
            items.push(Some(("pencil", "Rename group", Box::new(RenameGroup))));
        }
        // The setting, for every group alike, a box ticked while it's on and empty while it's off, so
        // it reads as a switch; this Mac's panes only.
        if self.remote.is_none() {
            let tick = if self.settings.sort_panes_by_state { "square-check" } else { "square" };
            items.push(Some((tick, "Sort panes by state", Box::new(ToggleSortByState))));
        }
        if index == 0 {
            return items;
        }
        items.push(None);
        items.push(Some(("trash", "Delete group", Box::new(DeleteGroup))));
        items
    }

    /// The group a group's action is for, by its line in the sidebar's list: the one whose ⋯ it
    /// came from, else the one showing.
    fn acted_group(&mut self, cx: &gpui_kit::App) -> usize {
        if let Some(index) = self.menu_group.take() {
            return index;
        }
        match &self.remote {
            Some((key, repo)) => Self::remote_groups(*key, repo, cx)
                .iter()
                .position(|(id, _)| self.remote_group.as_ref() == Some(id))
                .map_or(0, |at| at + 1),
            None => self.groups_of(&self.project).iter().position(|group| *group == self.page).unwrap_or(0),
        }
    }

    /// Asks for a new name for the group a group's action is for.
    fn rename_listed_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.acted_group(cx);
        let Some(at) = index.checked_sub(1) else { return };
        if let Some((key, repo)) = self.remote.clone() {
            if let Some((id, name)) = Self::remote_groups(key, &repo, cx).get(at).cloned() {
                Self::ask_rename_remote_group(key, id, name, window, cx);
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(index).cloned() {
            let name = self.group_name(&group);
            Self::ask_rename_group(group, name, window, cx);
        }
    }

    /// Moves the repo showing's `from`th group to be its `to`th, counted among its groups alone
    /// (Ungrouped isn't one): what a drag in the list does. A linked Mac's are moved there.
    fn move_listed_group_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            let groups = Self::remote_groups(key, &repo, cx);
            if let (Some((id, _)), true, true) = (groups.get(from), to < groups.len(), self.groups_reorder(cx)) {
                let to_mac = akyba_core::phone::protocol::FromPhone::MoveGroup { group: id.clone(), to };
                crate::machines::tell(key, &to_mac, cx);
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(from + 1).cloned() {
            self.move_group(&group, to, cx);
        }
    }

    /// Moves `group` to be its repo's `to`th group, its Ungrouped not counted: Next and Previous
    /// group, the sidebar and phones follow. False when there's no such group or place.
    pub fn move_group(&mut self, group: &Path, to: usize, cx: &mut Context<Self>) -> bool {
        let Some(repo) = self.groups.iter().find(|known| known.key == group).map(|known| known.repo.clone()) else {
            return false;
        };
        let mine = |known: &Group| known.repo == repo;
        let Some(from) = self.groups.iter().filter(|known| mine(known)).position(|known| known.key == group) else {
            return false;
        };
        if !akyba_core::groups::reorder(&mut self.groups, mine, from, to) {
            return false;
        }
        self.save_session(cx);
        cx.notify();
        true
    }

    /// Deletes the group a group's action is for: its panes go to Ungrouped, still running.
    fn delete_listed_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.acted_group(cx);
        let Some(at) = index.checked_sub(1) else { return };
        if let Some((key, repo)) = self.remote.clone() {
            if let Some((id, _)) = Self::remote_groups(key, &repo, cx).get(at).cloned() {
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::DeleteGroup { group: id.clone() },
                    cx,
                );
                if self.remote_group.as_ref() == Some(&id) {
                    self.remote_group = None;
                }
                cx.notify();
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(index).cloned() {
            self.delete_group(&group, window, cx);
        }
    }

    /// Turns Sort panes by state on or off, in every window; on, the panes are sorted at once.
    fn toggle_sort_by_state(&mut self, cx: &mut Context<Self>) {
        let on = !self.settings.sort_panes_by_state;
        self.change_settings(|settings| settings.sort_panes_by_state = on, cx);
        let me = cx.entity_id();
        for (_, other) in all().into_iter().filter(|(_, other)| other.entity_id() != me) {
            other.update(cx, |other, cx| {
                other.settings.sort_panes_by_state = on;
                other.sort_by_state(cx);
            });
        }
        self.sort_by_state(cx);
    }

    /// Sorts the panes by state once the states have been still for two seconds, when Sort panes
    /// by state is on: a pane that needs you rises without the grid jumping at every report.
    fn sort_soon(&mut self, cx: &mut Context<Self>) {
        if !self.settings.sort_panes_by_state {
            return;
        }
        self.sort_due = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, Workspace::sort_by_state);
        }));
    }

    /// Puts each group's panes in order of their states, the pane with the keyboard staying in its
    /// place. Never while something is being dragged or a menu is open, which a moving grid would
    /// pull out from under the pointer: then it tries again shortly.
    fn sort_by_state(&mut self, cx: &mut Context<Self>) {
        self.sort_due = None;
        if !self.settings.sort_panes_by_state {
            return;
        }
        if cx.has_active_drag() || self.open_menu.is_some() || self.repo_menu_at.is_some() {
            self.sort_soon(cx);
            return;
        }
        let ranks: HashMap<TabId, u8> = self
            .layout
            .tabs()
            .chain(self.pages.values().flat_map(Layout::tabs))
            .map(|tab| (tab, self.tab_state(tab, cx).sort_rank()))
            .collect();
        let rank = |tab: TabId| ranks.get(&tab).copied().unwrap_or(u8::MAX);
        let mut moved = self.layout.sort_by(rank);
        for grid in self.pages.values_mut() {
            moved |= grid.sort_by(rank);
        }
        if moved {
            self.save_session(cx);
            cx.notify();
        }
    }

    /// Shows `group`, as picking it in the sidebar does.
    pub fn go_to_group(&mut self, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_group(group, window, cx);
        self.after_layout_change(window, cx);
    }

    /// Makes a group of the selected repo's, named `name`, and gives its key.
    pub fn new_group(&mut self, name: String, cx: &mut Context<Self>) -> PathBuf {
        let repo = self.project.clone();
        self.new_group_in(repo, name, cx)
    }

    /// Makes a group of `repo`'s, named `name`, and gives its key.
    pub fn new_group_in(&mut self, repo: PathBuf, name: String, cx: &mut Context<Self>) -> PathBuf {
        // One of as many numbers as there are groups, and one more, is free.
        let most = u64::try_from(self.groups.len()).unwrap_or(u64::MAX - 1) + 1;
        let key = (1..=most)
            .map(|number| group_key(&repo, number))
            .find(|key| !self.groups.iter().any(|known| known.key == *key))
            .expect("one of n + 1 numbers is free among n groups");
        self.groups.push(Group { key: key.clone(), repo, name });
        self.save_session(cx);
        cx.notify();
        key
    }

    /// Asks for a name, then makes a group of it and runs `then` with its key.
    pub fn ask_group_name(
        initial: String,
        then: impl Fn(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let then = std::rc::Rc::new(then);
        crate::files_view::ask_name(
            "New group",
            "Panes from any branch can share a group.".to_owned(),
            initial,
            "Create group",
            window,
            cx,
            move |typed, window, cx| {
                let name = akyba_core::groups::name(&typed).ok_or("Give the group a name.")?;
                let then = then.clone();
                let _ = weak.update(cx, |this, cx| {
                    let group = this.new_group(name, cx);
                    then(this, group, window, cx);
                });
                Ok(())
            },
        );
    }

    /// Moves `tab` into `group`'s grid, beside what's there; out of sight when that group isn't
    /// the one showing.
    pub fn move_to_group(&mut self, tab: TabId, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.group_of(tab) else { return };
        if from == group {
            return;
        }
        if from == self.page {
            self.layout.remove_tab(tab);
        } else if let Some(grid) = self.pages.get_mut(&from) {
            grid.remove_tab(tab);
            if grid.is_empty() {
                self.pages.remove(&from);
            }
        }
        let grid = if group == self.page { &mut self.layout } else { self.pages.entry(group).or_default() };
        if grid.is_empty() {
            grid.add_tab(tab, None);
        } else {
            grid.split_right(tab, None);
        }
        self.after_layout_change(window, cx);
    }

    /// Renames a group.
    pub fn rename_group(&mut self, group: &Path, name: String, cx: &mut Context<Self>) {
        if let Some(known) = self.groups.iter_mut().find(|known| known.key == group) {
            known.name = name;
        }
        self.save_session(cx);
        cx.notify();
    }

    /// Deletes a group: its panes go to its repo's Ungrouped, still running.
    pub fn delete_group(&mut self, group: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let repo = self.repo_of_group(group);
        if self.page == group {
            self.show_group(repo.clone(), window, cx);
        }
        if let Some(left) = self.pages.remove(group) {
            let grid = if repo == self.page { &mut self.layout } else { self.pages.entry(repo).or_default() };
            for tab in left.tabs() {
                if grid.is_empty() {
                    grid.add_tab(tab, None);
                } else {
                    grid.split_right(tab, None);
                }
            }
        }
        // Files being edited go with the panes.
        if let Some(editor) = self.editors.remove(group) {
            let unsaved = editor.update(cx, EditorView::take_unsaved);
            let repo = self.repo_of_group(group);
            if !unsaved.is_empty() {
                let into = if repo == self.page {
                    self.editor.clone()
                } else {
                    self.editors.entry(repo).or_insert_with(|| Self::new_editor(window, cx)).clone()
                };
                into.update(cx, |editor, cx| editor.adopt(unsaved, cx));
            }
        }
        self.groups.retain(|known| known.key != group);
        self.after_layout_change(window, cx);
    }

    /// The files with unsaved changes in every editor of the window, those out of sight too.
    pub fn unsaved_files(&self, cx: &gpui_kit::App) -> Vec<Unsaved> {
        let here = std::iter::once((&self.editor, self.root.clone()))
            .chain(self.editors.iter().map(|(group, editor)| (editor, self.repo_of_group(group))));
        let there =
            self.linked.iter().chain(&self.linked_aside).map(|linked| (&linked.editor, PathBuf::from(&linked.root)));
        here.chain(there).flat_map(|(editor, root)| Self::unsaved_in(editor, &root, cx)).collect()
    }

    fn unsaved_in(editor: &Entity<EditorView>, root: &Path, cx: &gpui_kit::App) -> Vec<Unsaved> {
        let unsaved = editor.read(cx).unsaved(cx).into_iter();
        unsaved.map(|(file, name)| Unsaved { editor: editor.clone(), file, name, root: root.to_owned() }).collect()
    }

    /// Keeps count of them, for macOS asking whether Akyba may quit.
    fn count_unsaved(&self, window: &Window, cx: &gpui_kit::App) {
        unsaved::count(window, self.unsaved_files(cx).len());
    }

    /// Closes a file open in `editor`, asking first when it has unsaved changes.
    fn close_file(
        &mut self,
        editor: &Entity<EditorView>,
        file: gpui_kit::EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files: Vec<Unsaved> =
            self.unsaved_files(cx).into_iter().filter(|open| open.editor == *editor && open.file == file).collect();
        if files.is_empty() {
            editor.update(cx, |editor, cx| editor.close(file, window, cx));
            return;
        }
        let editor = editor.clone();
        let close = move |window: &mut Window, cx: &mut gpui_kit::App| {
            editor.update(cx, |editor, cx| editor.close(file, window, cx));
        };
        unsaved::ask(files, self.settings.format_on_save, close, window, cx);
    }

    /// Closes the file being typed in, if one is; ⌘W is a pane's otherwise.
    fn close_typed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.editor().clone();
        let Some(file) = editor.read(cx).typed_in(window, cx) else { return false };
        self.close_file(&editor, file, window, cx);
        true
    }

    /// Takes a repo out of the window's list, asking first about files of its with unsaved changes.
    fn close_project(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            return;
        }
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

    /// An editor panel, for a repo's open files. The panel can take the grid's room; the workbench
    /// follows its changes.
    fn new_editor(window: &mut Window, cx: &mut Context<Self>) -> Entity<EditorView> {
        let editor = cx.new(|_| EditorView::default());
        cx.observe_in(&editor, window, |this, _, window, cx| {
            this.count_unsaved(window, cx);
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&editor, window, |this, editor, event: &CloseFile, window, cx| {
            this.close_file(editor, event.0, window, cx);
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
    fn show_page(&mut self, project: &Path) {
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
    fn all_tabs(&self) -> Vec<TabId> {
        self.layout.tabs().chain(self.pages.values().flat_map(Layout::tabs)).collect()
    }

    /// Adds a repo to the window (or selects it, if it's here already).
    pub fn add_project(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        settings::remember_project(&project);
        if !self.projects.contains(&project) {
            self.projects.push(project.clone());
        }
        self.select_project(project, window, cx);
        if self.layout.is_empty() {
            self.open_terminal(Placement::New, window, cx);
        }
        self.save_session(cx);
    }

    /// Takes a repo out of the window's list. Its panes join the grid showing, still running.
    fn remove_project(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            return;
        }
        let showing = self.repo_of_group(&self.page) == project;
        let tasks = self.groups_of(project);
        self.projects.retain(|p| p != project);
        self.groups.retain(|group| group.repo != project);
        if showing || self.project == project {
            let first = self.projects[0].clone();
            self.switch_to(first, window, cx);
        }
        for task in tasks {
            // Its open files close with it.
            self.editors.remove(&task);
            if let Some(left) = self.pages.remove(&task) {
                for tab in left.tabs() {
                    self.layout.add_tab(tab, None);
                }
            }
        }
        self.after_layout_change(window, cx);
    }

    pub fn tracker(&self) -> &TrackerState {
        &self.tracker
    }

    /// Adds `kind` to the trackers settings keep connected, or takes it out.
    fn remember_tracker(&mut self, kind: tracker::Kind, connected: bool, cx: &mut Context<Self>) {
        self.change_settings(
            move |settings| {
                let kinds = settings.trackers.get_or_insert_with(Vec::new);
                kinds.retain(|known| *known != kind);
                if connected {
                    kinds.push(kind);
                }
            },
            cx,
        );
    }

    /// Takes a connection made off the main thread: the tracker and who it's for, or what went
    /// wrong.
    fn connected_to(
        &mut self,
        kind: tracker::Kind,
        checked: Result<(Arc<dyn tracker::Tracker>, String), String>,
        cx: &mut Context<Self>,
    ) {
        let connection = self.tracker.entry(kind);
        connection.busy = false;
        match checked {
            Ok((tracker, account)) => {
                connection.tracker = Some(tracker);
                connection.account = Some(account);
                connection.problem = None;
                self.remember_tracker(kind, true, cx);
                self.refresh_tickets(cx);
            }
            Err(problem) => connection.problem = Some(problem),
        }
        cx.notify();
    }

    /// Connects `kind` with what was typed in: checked, then saved.
    pub fn connect_tracker(&mut self, kind: tracker::Kind, credentials: tracker::Credentials, cx: &mut Context<Self>) {
        let connection = self.tracker.entry(kind);
        connection.problem = None;
        connection.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let checked = cx.background_spawn(async move { kind.connect_with(&credentials) }).await;
            let _ = this.update(cx, |this, cx| this.connected_to(kind, checked, cx));
        })
        .detach();
    }

    /// Connects `kind` with a sign-in it keeps itself (`gh`), checked off the main thread.
    pub fn check_tracker(&mut self, kind: tracker::Kind, cx: &mut Context<Self>) {
        self.tracker.entry(kind).busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let checked = cx
                .background_spawn(async move {
                    let tracker = kind.saved().ok_or_else(|| format!("{} isn't signed in yet.", kind.name()))?;
                    let account = tracker.account()?;
                    Ok((tracker, account))
                })
                .await;
            let _ = this.update(cx, |this, cx| this.connected_to(kind, checked, cx));
        })
        .detach();
    }

    /// Disconnects `kind` and forgets what connected it; its tickets go.
    pub fn disconnect_tracker(&mut self, kind: tracker::Kind, cx: &mut Context<Self>) {
        kind.forget();
        let name = self.tracker.get(kind).map(Connection::name);
        self.tracker.connections.retain(|connection| connection.kind != kind);
        if let Some(name) = name {
            self.tracker.tickets.retain(|ticket| ticket.source != name);
            for tickets in self.tracker.by_project.values_mut() {
                tickets.retain(|ticket| ticket.source != name);
            }
        }
        self.remember_tracker(kind, false, cx);
        cx.notify();
    }

    /// Reads the open tickets again from every tracker, off the main thread: each repo's as far as
    /// its scope reaches, with one fetch for repos that reach as far, so the refresh costs no more
    /// than one repo's per tracker. What a repo's scope can keep to is read once, for Settings.
    pub fn refresh_tickets(&mut self, cx: &mut Context<Self>) {
        let trackers: Vec<(tracker::Kind, Arc<dyn tracker::Tracker>, bool)> = self
            .tracker
            .live()
            .filter_map(|connection| {
                Some((connection.kind, Arc::clone(connection.tracker.as_ref()?), connection.choices.is_none()))
            })
            .collect();
        if trackers.is_empty() {
            return;
        }
        self.tracker.loading = self.tracker.tickets.is_empty();
        let mut projects = self.projects.clone();
        if projects.is_empty() {
            projects.push(self.project.clone());
        }
        let scopes: Vec<(PathBuf, BTreeMap<tracker::Kind, Scope>)> = projects
            .into_iter()
            .map(|project| (project.clone(), self.settings.project(&project).ticket_scope))
            .collect();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_spawn(async move {
                    trackers
                        .into_iter()
                        .map(|(kind, tracker, want_choices)| {
                            let scopes = scopes
                                .iter()
                                .map(|(project, scopes)| {
                                    (project.clone(), scopes.get(&kind).cloned().unwrap_or_default())
                                })
                                .collect();
                            (kind, fetch_tickets(tracker.as_ref(), scopes, want_choices))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tracker.loading = false;
                let (mut all, mut by_project): (Vec<Ticket>, HashMap<PathBuf, Vec<Ticket>>) = Default::default();
                let mut read_any = false;
                for (kind, fetched) in fetched {
                    let connection = this.tracker.entry(kind);
                    if let Some(choices) = fetched.choices {
                        connection.choices = Some(choices);
                    }
                    connection.problem = fetched.problem;
                    read_any |= !fetched.by_project.is_empty();
                    all.extend(fetched.all);
                    for (project, tickets) in fetched.by_project {
                        by_project.entry(project).or_default().extend(tickets);
                    }
                }
                if read_any {
                    this.tracker.tickets = all;
                    this.tracker.by_project = by_project;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The tickets for the repo showing, as far as its scopes reach.
    pub fn tickets_here(&self) -> &[Ticket] {
        self.tracker.tickets_for(&self.project)
    }

    /// Keeps `project`'s tickets in `kind` to `scope`, and reads them again.
    pub fn set_ticket_scope(&mut self, project: PathBuf, kind: tracker::Kind, scope: Scope, cx: &mut Context<Self>) {
        self.change_settings(
            move |settings| {
                let scopes = &mut settings.projects.entry(project).or_default().ticket_scope;
                if scope == Scope::default() {
                    scopes.remove(&kind);
                } else {
                    scopes.insert(kind, scope);
                }
            },
            cx,
        );
        self.refresh_tickets(cx);
    }

    /// Starts an agent (or, with `None`, only a shell) on `ticket` in a new pane: in its own
    /// worktree when the project asks Akyba to make one, running the project's ticket command.
    pub fn start_ticket(&mut self, ticket: &Ticket, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        self.group_for_work(&format!("{} {}", ticket.key(), ticket.title), window, cx);
        let make_worktree = self.settings.project(&self.project).create_worktree;
        let repo = self.project.clone();
        self.start_work(&repo, (ticket.key(), &ticket.title), agent, make_worktree, window, cx);
    }

    /// Starts `agent` on the ticket `key` in `repo`, as its Tickets panel would, for a phone: the
    /// new pane goes on that repo's grid, whichever is showing. `None` when the ticket isn't among the
    /// repo's.
    pub fn start_ticket_in(
        &mut self,
        repo: &Path,
        key: &str,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let ticket = self.tracker.tickets_for(repo).iter().find(|ticket| ticket.key() == key)?.clone();
        let make_worktree = self.settings.project(repo).create_worktree;
        self.start_work(repo, (ticket.key(), &ticket.title), Some(agent), make_worktree, window, cx)
    }

    /// A repo's tickets for a phone, filtered as its Tickets panel is (without the panel's search),
    /// each with the tab already working on it.
    pub fn phone_tickets(&self, repo: &Path, cx: &gpui_kit::App) -> PhoneTickets {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
        let working: Vec<(String, TabId)> = self
            .all_tabs()
            .into_iter()
            .filter_map(|tab| Some((self.ticket_of(tab, cx)?.key().to_owned(), tab)))
            .collect();
        let tickets = self
            .tracker
            .tickets_for(repo)
            .iter()
            .filter(|ticket| self.settings.ticket_filter.keeps(ticket, now))
            .map(|ticket| {
                let tab = working.iter().find(|(key, _)| key == ticket.key()).map(|(_, tab)| *tab);
                (ticket.clone(), tab)
            })
            .collect();
        PhoneTickets {
            tracker: self.tracker.connected().then(|| self.tracker.name().to_owned()),
            tickets,
            problem: self.tracker.problem().map(str::to_owned),
            loading: self.tracker.loading,
        }
    }

    /// Starts `agent` in a new pane with no task and no worktree, where new terminals open; with
    /// `None`, the pane is a plain terminal.
    pub fn start_here(&mut self, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        if self.start_on_remote(None, agent, cx) {
            return;
        }
        self.group_for_work("", window, cx);
        self.opening_for = agent.map(|agent| (agent, None));
        if let Some(tab) = self.open_terminal(Placement::New, window, cx)
            && let Some(agent) = agent
        {
            self.type_into(tab, &agent.start(None, settings::shell_quote), cx);
        }
    }

    /// Starts `agent` on work named by hand in `repo`, for another Mac or a phone: the new pane
    /// goes on that repo's grid, whichever is showing.
    pub fn start_named_in(
        &mut self,
        repo: &Path,
        name: &str,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        self.start_work(repo, (name, name), Some(agent), true, window, cx)
    }

    /// The linked Mac whose repo shows, by name: New agent starts there then.
    pub fn remote_machine_name(&self, cx: &gpui_kit::App) -> Option<String> {
        let (key, _) = self.remote.as_ref()?;
        crate::machines::get(*key, cx).map(|machine| machine.saved.name.clone())
    }

    /// Starts an agent on the linked Mac whose repo shows: on named work, or on its own.
    fn start_on_remote(&self, name: Option<&str>, agent: Option<Agent>, cx: &mut Context<Self>) -> bool {
        let Some((key, repo)) = self.remote.clone() else { return false };
        let account = agent.and_then(|agent| self.remote_account(agent));
        let agent = agent.map(|agent| akyba_core::phone::protocol::agent_name(agent).to_owned());
        let message = match name {
            Some(name) => {
                akyba_core::phone::protocol::FromPhone::StartNamed { repo, name: name.to_owned(), agent, account }
            }
            None => akyba_core::phone::protocol::FromPhone::NewPane { repo, agent, group: None, account },
        };
        crate::machines::tell(key, &message, cx);
        true
    }

    /// Starts an agent (or only a shell) on work named by hand (`fix-login`), with no tracker:
    /// always in a worktree of its own, which is the point of naming it. On a linked Mac's repo,
    /// it starts there.
    pub fn start_named(&mut self, name: &str, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        if self.start_on_remote(Some(name), agent, cx) {
            return;
        }
        self.group_for_work(name, window, cx);
        let repo = self.project.clone();
        self.start_work(&repo, (name, name), agent, true, window, cx);
    }

    /// Starts `agent` on a piece of work, `key` (a ticket's id or a name) with its `title`, in a new
    /// pane: in a worktree of its own when `make_worktree`, set up by the repo's recipe, running the
    /// project's command for that agent. With no agent, the pane is a shell there once set up.
    fn start_work(
        &mut self,
        repo: &Path,
        (key, title): (&str, &str),
        agent: Option<Agent>,
        make_worktree: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let project = self.settings.project(repo);
        let mut problem = None;
        // A number-only key (GitHub's #12) names its branch with its title too.
        let work = git::ticket_work(key, title);
        let (cwd, made) = if make_worktree {
            match git::work_worktree(repo, &work) {
                Ok((dir, made)) => {
                    self.furnish_worktree(&dir, made);
                    (dir, made)
                }
                Err(why) => {
                    problem =
                        Some(format!("No worktree for {key}, so the agent works in the repository itself: {why}"));
                    (repo.to_owned(), false)
                }
            }
        } else {
            (repo.to_owned(), false)
        };
        self.opening_for = agent.map(|agent| (agent, None));
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        // In the group showing, as the Tickets panel starts it; a phone's start in another repo goes
        // in that repo's Ungrouped.
        let layout =
            if repo == self.project { &mut self.layout } else { self.pages.entry(repo.to_owned()).or_default() };
        if layout.is_empty() {
            layout.add_tab(tab, None);
        } else {
            layout.split_right(tab, None);
        }
        if let Some(problem) = problem {
            self.note(tab, &problem, cx);
        }
        let Some(agent) = agent else {
            if made && let Some(setup) = self.setup_for(tab, &cwd, cx) {
                self.type_into(tab, &setup, cx);
            }
            self.after_layout_change(window, cx);
            return Some(tab);
        };
        let mut command = project.command_for(agent, key, title);
        if make_worktree && cwd != repo {
            let folders = self.also_in_worktrees(&work, tab, cx);
            command = multi_repo::with_folders(&command, &folders, settings::shell_quote);
        }
        // A worktree made just now has the code and nothing else: the recipe's setup runs first,
        // and the agent starts only once it has worked.
        if made && let Some(setup) = self.setup_for(tab, &cwd, cx) {
            command = format!("{setup} && {command}");
        }
        self.type_into(tab, &command, cx);
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// The pane an automation's run (by its id and time) is still open in.
    pub fn pane_of_run(&self, routine: &str, due: i64) -> Option<TabId> {
        self.routine_tabs.iter().find(|(_, run)| run.0 == routine && run.1 == due).map(|(tab, _)| *tab)
    }

    /// Starts a routine for its time `due`: a pane in its folder, named after it, where its agent
    /// starts with its prompt. Its session is tied to the run once a hook tells it.
    pub fn start_routine(
        &mut self,
        routine: &Routine,
        due: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let there = routine.folder.is_dir();
        let folder = if there { routine.folder.clone() } else { self.project.clone() };
        // A fresh worktree for the run, when the automation asks for one, as a ticket gets.
        let mut problem = None;
        let fresh = (there && routine.fresh_worktree)
            .then(|| {
                let base = git::head(&folder)?;
                match git::work_worktree(&folder, &akyba_core::routines::fresh_work(&routine.name, due)) {
                    Ok((dir, made)) => {
                        self.furnish_worktree(&dir, made);
                        Some((dir, made, base))
                    }
                    Err(why) => {
                        problem = Some(format!("No fresh worktree, so it runs in the repository itself: {why}"));
                        None
                    }
                }
            })
            .flatten();
        let cwd = fresh.as_ref().map_or_else(|| folder.clone(), |(dir, _, _)| dir.clone());
        self.opening_for = Some((routine.agent, routine.account.clone()));
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        self.place_new(tab);
        self.names.insert(tab, routine.name.clone());
        if let Some(problem) = problem {
            self.note(tab, &problem, cx);
        }
        if there {
            let mut fresh_at = None;
            let mut command = routine.agent.start(Some(&routine.prompt), settings::shell_quote);
            if let Some((dir, made, base)) = fresh {
                // A worktree made just now is set up first, as a ticket's is.
                if made && let Some(setup) = self.setup_for(tab, &dir, cx) {
                    command = format!("{setup} && {command}");
                }
                crate::routines_view::ran_in(routine.id.clone(), due, dir.clone(), cx);
                fresh_at = Some((dir, base));
            }
            self.routine_tabs.insert(tab, (routine.id.clone(), due, false, fresh_at));
            self.type_into(tab, &command, cx);
            notify::post(&routine.id, &routine.name, "The automation started.", false);
        } else {
            let gone = routine.folder.display();
            self.note(tab, &format!("{} didn't start: {gone} isn't there any more.", routine.name), cx);
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Reads the team each pane's session leads, off the main thread.
    fn refresh_teams(&mut self, cx: &mut Context<Self>) {
        if self.sessions.is_empty() && self.teams.is_empty() {
            return;
        }
        // Agent teams are Claude Code's.
        let sessions: Vec<(TabId, String)> = self
            .sessions
            .iter()
            .filter(|(_, (agent, _))| *agent == Agent::Claude)
            .map(|(tab, (_, id))| (*tab, id.clone()))
            .collect();
        cx.spawn(async move |this, cx| {
            let teams = cx
                .background_spawn(async move {
                    let Some(home) = akyba_core::prompts::claude_home() else { return HashMap::new() };
                    sessions
                        .into_iter()
                        .filter_map(|(tab, session)| Some((tab, teams::for_session(&home, &session)?)))
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.teams != teams {
                    this.teams = teams;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The team a pane's session leads, as last read.
    pub fn team(&self, tab: TabId) -> Option<&Team> {
        self.teams.get(&tab)
    }

    /// Resumes an agent's session in a new pane in the folder it ran in.
    pub fn resume_session(
        &mut self,
        folder: &Path,
        agent: Agent,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A session Akyba didn't see start on an added account ran on the main one.
        let account = crate::accounts::account_of_session(id).unwrap_or_else(|| akyba_core::accounts::MAIN.to_owned());
        self.resume_session_on(folder, agent, id, Some(account), window, cx);
    }

    /// Resumes a session as [`Self::resume_session`] does, on `account` when it's known (Search
    /// sessions found it in that account's folder), else the agent's default.
    pub fn resume_session_on(
        &mut self,
        folder: &Path,
        agent: Agent,
        id: &str,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(command) = crate::session::resume_command(agent, id) else { return };
        // Resumed on this Mac: its repo shows, not the linked Mac's over it.
        self.leave_remote(cx);
        self.opening_for = Some((agent, account));
        let Some(tab) = self.spawn_terminal(folder, window, cx) else { return };
        self.place_new(tab);
        self.type_into(tab, &command, cx);
        self.after_layout_change(window, cx);
    }

    /// Remembers the account `tab`'s session runs on, when it's an added one, so resuming the
    /// session from anywhere runs it there.
    fn remember_session_account(&self, tab: TabId, cx: &mut Context<Self>) {
        if let (Some((_, session)), Some(account)) = (self.sessions.get(&tab), self.accounts.get(&tab)) {
            crate::accounts::remember_session(session.clone(), account.clone(), cx);
        }
    }

    /// The agent in `tab` and the account it was started on, when Akyba started it.
    pub fn account_in(&self, tab: TabId) -> Option<(Agent, String)> {
        Some((self.agent_in(tab)?, self.accounts.get(&tab)?.clone()))
    }

    /// The pane in front's agent and account, for the status bar's usage.
    pub fn focused_account(&self) -> Option<(Agent, String)> {
        self.account_in(self.focused_tab()?)
    }

    /// The account the next start of `agent` is on: the one picked in New agent, else its default.
    pub fn next_account(&self, agent: Agent) -> String {
        match &self.next_account {
            Some((picked, account)) if *picked == agent => account.clone(),
            _ => crate::accounts::default_for(agent, &self.settings),
        }
    }

    /// The account on the linked Mac showing the next start of `agent` there is on: the one picked,
    /// else none, its default there.
    pub fn remote_account(&self, agent: Agent) -> Option<String> {
        self.remote_account.as_ref().filter(|(picked, _)| *picked == agent).map(|(_, account)| account.clone())
    }

    /// Picks the account on the linked Mac showing the next start of `agent` there is on.
    pub fn pick_remote_account(&mut self, pick: Option<(Agent, String)>, cx: &mut Context<Self>) {
        self.remote_account = pick;
        cx.notify();
    }

    /// Picks the account the next start of `agent` is on (New agent's account choice); `None`
    /// forgets a pick, so the default is used again.
    pub fn pick_account(&mut self, pick: Option<(Agent, String)>, cx: &mut Context<Self>) {
        self.next_account = pick;
        cx.notify();
    }

    /// Opens a pane that logs `agent` in to an account, its folder in `folder` (none for the main
    /// one): the agent's own login, there to follow, pointed at the folder.
    pub fn log_in_account(
        &mut self,
        agent: Agent,
        id: &str,
        folder: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(login), Some(variable)) =
            (akyba_core::accounts::login_command(agent), akyba_core::accounts::variable(agent))
        else {
            return;
        };
        let project = self.project.clone();
        let Some(tab) = self.spawn_terminal(&project, window, cx) else { return };
        self.place_new(tab);
        let typed = match folder {
            Some(folder) => akyba_core::accounts::with_account(login, variable, folder),
            // `command`, so it isn't taken for an agent started in the pane, on its default account.
            None => format!("command {login}"),
        };
        self.type_into(tab, &typed, cx);
        self.after_layout_change(window, cx);
        let key = (agent, id.to_owned());
        self.logging_in.insert(key.clone(), tab);
        let before = crate::accounts::identity(agent, id, cx);
        Self::watch_login(key, tab, (folder.map(Path::to_path_buf), before), window, cx);
    }

    /// Watches a login in its pane until it lands or the pane closes; on an account that's logged in
    /// already (`before`), until it's somebody else. Landed: Akyba knows the
    /// account's email, closes the pane (it was only there for the login), reads its usage at once
    /// and shows its row in Settings saying so. Closed first: the account is logged out, with Log in
    /// again on its row.
    fn watch_login(
        key: (Agent, String),
        tab: TabId,
        (folder, before): (Option<PathBuf>, Option<Identity>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::accounts::{Login, Logins};
        let path = crate::lsp::login_path();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let Ok(open) = this
                    .update(cx, |this, _| this.logging_in.get(&key) == Some(&tab) && this.terminals.contains_key(&tab))
                else {
                    return;
                };
                let (agent, folder_now, path_now, before) = (key.0, folder.clone(), path.clone(), before.clone());
                let (found, landed) = cx
                    .background_spawn(async move {
                        let folder = folder_now.as_deref();
                        let found = akyba_core::accounts::logged_in_as(agent, folder, &path_now);
                        let another = before.is_none_or(|before| {
                            crate::accounts::read_identity(agent, folder, &path_now)
                                .is_ok_and(|now| now.is_some_and(|now| !now.same_login(&before)))
                        });
                        let landed = found.is_some() && another;
                        (found, landed)
                    })
                    .await;
                if !landed && open {
                    continue;
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.logging_in.get(&key) == Some(&tab) {
                        this.logging_in.remove(&key);
                    }
                    let login = found
                        .clone()
                        .map_or(Login::LoggedOut, |email| Login::As(Some(email).filter(|email| !email.is_empty())));
                    cx.default_global::<Logins>().0.insert(key.clone(), login);
                    if landed {
                        if this.terminals.contains_key(&tab) {
                            this.close_tab(tab, window, cx);
                        }
                        this.just_logged_in = Some(key.clone());
                        crate::usage::refresh(true, cx);
                        this.open_settings_on(Some(settings_view::Section::Agents), window, cx);
                    }
                    cx.notify();
                });
                if landed {
                    // The row says it for a minute, then shows the email alone.
                    cx.background_executor().timer(std::time::Duration::from_mins(1)).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.just_logged_in.as_ref() == Some(&key) {
                            this.just_logged_in = None;
                            cx.notify();
                        }
                    });
                }
                return;
            }
        })
        .detach();
    }

    /// What a pane says when its agent stopped at its account's limit, and who it offers to carry
    /// on: `None` while it works or when it's put away. The plan's own reading is enough, and so is
    /// what the agent says on its screen. Past 90% of a limit, and again past 95%, it offers the
    /// same before it's reached, between turns and only with somebody to offer. A spike makes one up
    /// for the first pane (`AKYBA_FAKE_LIMIT=Work`, the account that ran out, `agy/Main`, another
    /// agent's, or `Main=90`, how much it used).
    pub fn limit_offer(&self, tab: TabId, cx: &gpui_kit::App) -> Option<LimitOffer> {
        // It goes on by itself, or has: its strip says that.
        if self.speaks_of_move(tab) {
            return None;
        }
        let now = crate::usage::unix_now();
        if self.limit_offers.dismissed.get(&tab).is_some_and(|until| until.is_none_or(|until| until > now)) {
            return None;
        }
        let (agent, account, limits) = if let Some(fake) = self.fake_limit(tab, now) {
            fake
        } else {
            let agent = self.agent_in(tab)?;
            let account = self.accounts.get(&tab).cloned().unwrap_or_else(|| akyba_core::accounts::MAIN.to_owned());
            let limits = crate::usage::limits_of(agent, &account, cx).unwrap_or_default();
            (agent, account, limits)
        };
        let state = self.tab_state(tab, cx);
        let screen = self.terminals.get(&tab)?.read(cx).terminal().screen_text();
        // Claude Code's menu for a limit waits for an answer, whatever it last reported: with a
        // background task still counted under it, the pane would read as working.
        let busy = matches!(state, AgentState::Working | AgentState::Shell) && !limits::menu_on_screen(&screen);
        if busy && !self.is_fake_limit(tab) {
            return None;
        }
        let session = self.is_fake_limit(tab) || self.sessions.get(&tab).is_some_and(|(of, _)| *of == agent);
        let standings = crate::limits::standings(&self.settings, cx);
        let from = crate::limits::called(agent, &account, &self.settings);
        let who = |why| limits::who_can(agent, &account, session, &standings, why, now);
        let said = limits::on_screen(&screen).filter(|hit| self.limit_offers.left_behind.get(&tab) != Some(hit));
        let (limit, resets_at, resets) = match (limits::used_up(&limits, now), said) {
            (Some(limit), _) => (limits::words(&limit.label), limit.resets_at, None),
            (None, Some(hit)) => {
                // The plan, read a moment before, may not say so yet; it knows when that limit resets.
                let read = limits.iter().find(|limit| limits::words(&limit.label) == hit.limit);
                (hit.limit, read.and_then(|limit| limit.resets_at).filter(|at| *at > now), hit.resets)
            }
            (None, None) => {
                // A question mid-turn is still the turn: the offer waits for its end.
                if state == AgentState::NeedsYou {
                    return None;
                }
                let whose = crate::limits::whose(agent, &account, cx);
                let (limit, mark) = limits::near(&limits, &whose, crate::usage::put_away(cx)?, now)?;
                let to = Some(who(limits::Why::Near)).filter(|to| !to.is_empty())?;
                return Some(LimitOffer {
                    from,
                    limit: limits::words(&limit.label),
                    used: Some(limits::whole(limit.percent)),
                    near: Some((whose, limit.clone(), mark)),
                    resets: limit.resets_at.and_then(|at| limits::resets_words(at, now)),
                    resets_at: limit.resets_at,
                    to,
                });
            }
        };
        Some(LimitOffer {
            from,
            limit,
            used: None,
            near: None,
            resets: resets_at.and_then(|at| limits::resets_words(at, now)).or(resets),
            resets_at,
            to: who(limits::Why::Reached),
        })
    }

    /// Whether a spike's limit is on this pane: the first alone, as one account runs out while the
    /// others work.
    fn is_fake_limit(&self, tab: TabId) -> bool {
        std::env::var_os("AKYBA_FAKE_LIMIT").is_some() && self.terminals.keys().min() == Some(&tab)
    }

    /// A spike's limit: the agent, its account and the plan it ran out of.
    fn fake_limit(&self, tab: TabId, now: i64) -> Option<(Agent, String, Vec<akyba_core::usage::Limit>)> {
        let wanted = std::env::var("AKYBA_FAKE_LIMIT").ok().filter(|_| self.is_fake_limit(tab))?;
        let (wanted, percent) = match wanted.split_once('=') {
            Some((wanted, percent)) => (wanted, percent.parse().ok()?),
            None => (wanted.as_str(), 100.),
        };
        let (agent, name) = match wanted.split_once('/') {
            Some((program, name)) => (Agent::of_program(program)?, name),
            None => (Agent::Claude, wanted),
        };
        let account = crate::accounts::of(agent, &self.settings).into_iter().find(|choice| choice.name == name)?.id;
        let limit = akyba_core::usage::Limit { label: "Week".to_owned(), percent, resets_at: Some(now + 3 * 86_400) };
        Some((agent, account, vec![limit]))
    }

    /// Puts a pane's limit offer away ("Not now"): one for a limit reached in this pane, until the
    /// limit starts again or the pane's agent does; one for a limit that's near in every pane on
    /// the account, until 95% and then until the limit starts again.
    pub fn put_off_limit(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        if self.put_move_away(tab, cx) {
            return true;
        }
        let Some(offer) = self.limit_offer(tab, cx) else { return false };
        match offer.near {
            Some((whose, limit, mark)) => crate::usage::put_away_at(&whose, &limit, mark, cx),
            None => self.dismiss_limit_offer(tab, offer.resets_at, cx),
        }
        self.limit_offers.choosing = None;
        true
    }

    /// An account's login changed: what its panes' screens still say of a limit was the old login's,
    /// and so was anything put away for it.
    pub fn login_changed(&mut self, agent: Agent, account: &str, cx: &mut Context<Self>) {
        for (tab, view) in &self.terminals {
            let on = self.accounts.get(tab).map_or(akyba_core::accounts::MAIN, String::as_str);
            if self.agent_in(*tab) != Some(agent) || on != account {
                continue;
            }
            self.limit_offers.dismissed.remove(tab);
            self.limit_moves.login_changed(*tab);
            match limits::on_screen(&view.read(cx).terminal().screen_text()) {
                Some(hit) => self.limit_offers.left_behind.insert(*tab, hit),
                None => self.limit_offers.left_behind.remove(tab),
            };
        }
        cx.notify();
    }

    fn dismiss_limit_offer(&mut self, tab: TabId, until: Option<i64>, cx: &mut Context<Self>) {
        self.limit_offers.dismissed.insert(tab, until);
        self.limit_offers.choosing = None;
        // Not now, or in another pane: it doesn't go on by itself after that.
        self.limit_is_over(tab, cx);
        cx.notify();
    }

    /// Carries on, in a new pane in the same folder, with what stopped at its limit in `tab`, with
    /// the one of its offer's choices called `id`: on another account of the same agent the same
    /// session when both keep their sessions in one place, else a new one, of that agent or
    /// another, told to carry on from what changed. The pane that stopped stays as it was.
    pub fn continue_on(&mut self, tab: TabId, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.limit_offer(tab, cx) else { return };
        let Some(to) = offer.to.iter().find(|choice| choice.id == id).cloned() else { return };
        let Some(cwd) = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()) else { return };
        let session = self.sessions.get(&tab).filter(|(of, _)| *of == to.agent).map(|(_, id)| id.clone());
        let command = akyba_core::accounts::carry_on(to.agent, session.as_deref(), to.resumes, settings::shell_quote);
        self.dismiss_limit_offer(tab, offer.resets_at, cx);
        self.opening_for = Some((to.agent, Some(to.account.clone())));
        let Some(new) = self.spawn_terminal(&cwd, window, cx) else { return };
        self.place_new(new);
        let how = if to.resumes { "" } else { " A new conversation: it reads this folder's changes first." };
        let why = match offer.used {
            Some(used) => format!("used {used}% of its {}", offer.limit),
            None => format!("hit its {}", offer.limit),
        };
        self.note(new, &format!("Carries on from {}, which {why}.{how}", offer.from), cx);
        self.type_into(new, &command, cx);
        self.after_layout_change(window, cx);
    }

    /// The window's other repos, for New agent's "Also in".
    pub fn other_repos(&self) -> Vec<PathBuf> {
        self.projects.iter().filter(|repo| **repo != self.project).cloned().collect()
    }

    /// The other repos the next agent also works in.
    pub fn also_in(&self) -> &[PathBuf] {
        &self.also_in
    }

    pub fn clear_also_in(&mut self, cx: &mut Context<Self>) {
        self.also_in.clear();
        cx.notify();
    }

    pub fn toggle_also_in(&mut self, repo: &Path, cx: &mut Context<Self>) {
        if let Some(index) = self.also_in.iter().position(|picked| picked == repo) {
            self.also_in.remove(index);
        } else {
            self.also_in.push(repo.to_owned());
        }
        cx.notify();
    }

    /// Makes the work's worktree in each repo picked in "Also in", for the agent in `tab` to reach,
    /// and says in the pane what it reaches. The pick is used up.
    fn also_in_worktrees(&mut self, key: &str, tab: TabId, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let repos: Vec<PathBuf> =
            std::mem::take(&mut self.also_in).into_iter().filter(|repo| self.projects.contains(repo)).collect();
        let mut folders = Vec::new();
        for repo in repos {
            match git::work_worktree(&repo, key) {
                Ok((dir, made)) => {
                    self.furnish_worktree(&dir, made);
                    folders.push(dir);
                }
                Err(why) => {
                    let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.note(tab, &format!("No worktree for {key} in {name}: {why}"), cx);
                }
            }
        }
        if !folders.is_empty() {
            let names: Vec<String> = folders.iter().map(|dir| dir.display().to_string()).collect();
            self.note(tab, &format!("The agent also works in {}.", names.join(", ")), cx);
        }
        folders
    }

    /// Finds, for each pane in a worktree, the same work in the window's other repos, off the main
    /// thread.
    fn refresh_links(&mut self, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            if !self.links.is_empty() {
                self.links.clear();
                cx.notify();
            }
            return;
        }
        let repos = self.projects.clone();
        let checkouts: Vec<(TabId, PathBuf, String)> = self
            .checkouts
            .iter()
            .map(|(tab, checkout)| (*tab, checkout.root.clone(), checkout.branch.clone()))
            .collect();
        cx.spawn(async move |this, cx| {
            let links = cx
                .background_spawn(async move {
                    checkouts
                        .into_iter()
                        .filter(|(_, root, _)| git::main_worktree(root).is_some_and(|main| main != *root))
                        .filter_map(|(tab, root, branch)| {
                            let found: Vec<(PathBuf, String)> = multi_repo::linked(&branch, &repos, &root)
                                .into_iter()
                                .map(|dir| {
                                    let repo = git::main_worktree(&dir).unwrap_or_else(|| dir.clone());
                                    let name = repo.file_name().map(|name| name.to_string_lossy().into_owned());
                                    (dir, name.unwrap_or_default())
                                })
                                .collect();
                            (!found.is_empty()).then_some((tab, found))
                        })
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.links != links {
                    this.links = links;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Goes to a pane working in `folder`, or opens one there.
    fn go_to_folder(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.attempt_panes(&[folder.to_owned()], cx).into_iter().flatten().next();
        if let Some((tab, _)) = existing {
            self.go_to_tab(tab, window, cx);
            return;
        }
        if let Some(tab) = self.spawn_terminal(folder, window, cx) {
            self.place_new(tab);
            self.after_layout_change(window, cx);
        }
    }

    /// Brings into a worktree what git leaves out, before an agent starts there: the shared env
    /// files, and (once, when it was just made) what `.worktreeinclude` lists.
    fn furnish_worktree(&mut self, dir: &Path, made: bool) {
        if self.settings.share_env_files {
            shared_env::share(dir);
            self.env_shared.insert(dir.to_owned());
        }
        // After the links just made, so it copies around them.
        if made {
            worktree_include::copy_into(dir);
        }
    }

    /// Best of N: makes a worktree for each of `count` attempts at `task` (off the main thread),
    /// then opens a pane in each that sets it up and starts Claude with the task.
    pub fn start_attempts(&mut self, task: String, agents: Vec<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        // On a linked Mac's repo, they start there, each in a worktree there.
        if let Some((key, repo)) = self.remote.clone() {
            let agents =
                agents.into_iter().map(|agent| akyba_core::phone::protocol::agent_name(agent).to_owned()).collect();
            crate::machines::tell(
                key,
                &akyba_core::phone::protocol::FromPhone::StartAttempts { repo, task, agents },
                cx,
            );
            return;
        }
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        Self::start_attempts_in(repo, task, agents, window, cx);
    }

    /// Best of N in `repo` (its main checkout), whichever repo shows: a phone's or a linked Mac's.
    pub fn start_attempts_in(
        repo: PathBuf,
        task: String,
        agents: Vec<Agent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = best_of::work_names(&task, agents.len());
        let placed = repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    names.iter().map(|name| git::work_worktree(&repo, name)).collect::<Vec<_>>()
                })
                .await;
            let _ =
                this.update_in(cx, |this, window, cx| this.open_attempts(&placed, &task, &agents, made, window, cx));
        })
        .detach();
    }

    fn open_attempts(
        &mut self,
        repo: &Path,
        task: &str,
        agents: &[Agent],
        made: Vec<Result<(PathBuf, bool), String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (number, attempt) in made.into_iter().enumerate() {
            let (dir, fresh, problem) = match attempt {
                Ok((dir, fresh)) => (dir, fresh, None),
                Err(why) => (self.project.clone(), false, Some(why)),
            };
            if problem.is_some() {
                // Without its own worktree an attempt would trample the others' work.
                if let Some(tab) = self.spawn_terminal(&dir, window, cx) {
                    self.place_new_in(repo, tab);
                    let why = problem.unwrap_or_default();
                    self.note(tab, &format!("Attempt {} has no worktree, so it didn't start: {why}", number + 1), cx);
                }
                continue;
            }
            self.furnish_worktree(&dir, fresh);
            let agent = agents.get(number).copied().unwrap_or(Agent::Claude);
            self.opening_for = Some((agent, None));
            let Some(tab) = self.spawn_terminal(&dir, window, cx) else { continue };
            self.place_new_in(repo, tab);
            let mut command = agent.start(Some(task), settings::shell_quote);
            if fresh && let Some(setup) = self.setup_for(tab, &dir, cx) {
                command = format!("{setup} && {command}");
            }
            self.type_into(tab, &command, cx);
        }
        self.after_layout_change(window, cx);
    }

    /// Puts a new pane into `repo`'s grid: the one showing, to the right of the focused pane, when
    /// it's that repo's (or a checkout of it); else that repo's Ungrouped.
    fn place_new_in(&mut self, repo: &Path, tab: TabId) {
        let showing = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        if repo == self.project || repo == showing {
            self.place_new(tab);
            return;
        }
        let layout = self.pages.entry(repo.to_owned()).or_default();
        if layout.is_empty() {
            layout.add_tab(tab, None);
        } else {
            layout.split_right(tab, None);
        }
    }

    /// Puts a new pane into the grid, to the right of the focused one.
    fn place_new(&mut self, tab: TabId) {
        if self.layout.is_empty() {
            self.layout.add_tab(tab, None);
        } else {
            self.layout.split_right(tab, None);
        }
    }

    /// Where each attempt's agent is: its pane (the first working in its folder) and that pane's state.
    /// The prompts typed in a tab's agent session, in order: from Claude Code's transcript, or
    /// Codex's rollout.
    fn typed_prompts(&self, tab: TabId) -> Vec<String> {
        match self.sessions.get(&tab) {
            Some((Agent::Codex, id)) => {
                Agent::Codex.home().map(|home| akyba_core::codex_sessions::typed_prompts(&home, id)).unwrap_or_default()
            }
            _ => self
                .transcripts
                .get(&tab)
                .and_then(|path| std::fs::File::open(path).ok())
                .map(|file| {
                    akyba_core::prompts::typed_prompts(
                        std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok),
                    )
                    .into_iter()
                    .map(|asked| asked.prompt)
                    .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The agent a tab runs, as its session's hooks say, else as Akyba started it.
    pub fn agent_in(&self, tab: TabId) -> Option<Agent> {
        self.sessions.get(&tab).map(|(agent, _)| *agent).or_else(|| self.started.get(&tab).copied())
    }

    pub fn attempt_panes(&self, folders: &[PathBuf], cx: &gpui_kit::App) -> Vec<Option<(TabId, AgentState)>> {
        folders
            .iter()
            .map(|folder| {
                let folder = folder.canonicalize().unwrap_or_else(|_| folder.clone());
                self.all_tabs().into_iter().find_map(|tab| {
                    let view = self.terminals.get(&tab)?.read(cx);
                    let cwd = view.cwd.canonicalize().unwrap_or_else(|_| view.cwd.clone());
                    cwd.starts_with(&folder).then_some((tab, view.state))
                })
            })
            .collect()
    }

    /// Keeps one attempt: closes the panes working in the others and archives their worktrees, so
    /// any of them can still be restored from Worktrees.
    pub fn keep_attempt(&mut self, others: Vec<Worktree>, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        self.keep_attempt_in(repo, others, cx);
    }

    /// Keeps an attempt in `repo`: its group's `others` stop and are archived.
    pub fn keep_attempt_in(&mut self, repo: PathBuf, others: Vec<Worktree>, cx: &mut Context<Self>) {
        let folders: Vec<PathBuf> = others.iter().map(|worktree| worktree.path.clone()).collect();
        for (tab, _) in self.attempt_panes(&folders, cx).into_iter().flatten() {
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| view.kill());
            }
        }
        cx.background_spawn(async move {
            for worktree in &others {
                let _ = crate::worktrees_view::archive_now(&repo, worktree);
            }
        })
        .detach();
    }

    /// Gives `message` to the agent working in `checkout`: the focused pane when its agent works there,
    /// else another pane whose does. Only a pane running an agent: pasted into a shell, the message
    /// (and any code quoted in it) would run as commands. With none, a new pane starts Claude with the
    /// message as its first. The pane comes to the front, so you see it land.
    pub fn send_to_agent(&mut self, checkout: &Path, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = checkout.canonicalize().unwrap_or_else(|_| checkout.to_owned());
        let works_there = |view: &Entity<TerminalView>, cx: &gpui_kit::App| {
            let cwd = view.read(cx).cwd.canonicalize().unwrap_or_else(|_| view.read(cx).cwd.clone());
            cwd.starts_with(&checkout)
        };
        let runs_an_agent = |view: &Entity<TerminalView>, cx: &gpui_kit::App| {
            view.read(cx).foreground_pid().and_then(process_name).is_some_and(|name| AGENTS.contains(&name.as_str()))
        };
        let agents: Vec<TabId> = self
            .all_tabs()
            .into_iter()
            .filter(|tab| self.terminals.get(tab).is_some_and(|view| works_there(view, cx) && runs_an_agent(view, cx)))
            .collect();
        let target = self.layout.focused_tab().filter(|tab| agents.contains(tab)).or_else(|| agents.first().copied());
        if let Some(tab) = target {
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| {
                    view.paste(message);
                    view.write(b"\r".to_vec());
                });
            }
            self.go_to_tab(tab, window, cx);
        } else {
            let agent = crate::agent_choice::current(cx);
            self.opening_for = Some((agent, None));
            let Some(tab) = self.spawn_terminal(&checkout, window, cx) else { return };
            if self.layout.is_empty() {
                self.layout.add_tab(tab, None);
            } else {
                self.layout.split_right(tab, None);
            }
            self.type_into(tab, &agent.start(Some(message), settings::shell_quote), cx);
            self.after_layout_change(window, cx);
        }
    }

    /// The recipe's setup for `checkout`, saying in `tab` when it was guessed or the recipe is wrong.
    fn setup_for(&self, tab: TabId, checkout: &Path, cx: &mut Context<Self>) -> Option<String> {
        match recipe::for_checkout(checkout) {
            Ok((recipe, source)) => {
                let setup = recipe.setup_command()?;
                if source == Source::Guessed {
                    self.note(tab, &guessed(), cx);
                }
                Some(setup)
            }
            Err(problem) => {
                self.note(tab, &format!("The worktree recipe wasn't run: {problem}"), cx);
                None
            }
        }
    }

    /// Opens a pane in a worktree just restored from the archive: its shared files back in place, and
    /// its setup run, since what git ignores (`node_modules`) wasn't kept.
    pub fn open_restored(&mut self, checkout: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.share_env_files {
            shared_env::share(checkout);
            self.env_shared.insert(checkout.to_owned());
        }
        worktree_include::copy_into(checkout);
        let Some(tab) = self.spawn_terminal(checkout, window, cx) else { return };
        if self.layout.is_empty() {
            self.layout.add_tab(tab, None);
        } else {
            self.layout.split_right(tab, None);
        }
        if let Some(setup) = self.setup_for(tab, checkout, cx) {
            self.type_into(tab, &setup, cx);
        }
        self.after_layout_change(window, cx);
    }

    /// Types `command` into a new tab's shell and runs it, once the shell has drawn its prompt.
    fn type_into(&mut self, tab: TabId, command: &str, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        // The agent it starts, after any setup that runs first (`setup && codex '…'`), read before
        // it's started with the person's own command, which Akyba may not recognise.
        let agent = command.rsplit("&& ").next().and_then(Agent::of_command);
        let mut command = crate::agent_choice::as_typed(command, cx);
        let mut furnish = None;
        if let Some(agent) = agent {
            self.started.insert(tab, agent);
            self.started_at.insert(tab, crate::worktrees_view::now());
            // On the account the pane was opened for, already in its shell's environment; in a
            // pane Akyba didn't open for it, on the account New agent picked or the agent's
            // default, set for this command alone. The folder is made ready first, off the main
            // thread.
            let picked = match self.next_account.take() {
                Some((picked, account)) if picked == agent => account,
                _ => crate::accounts::default_for(agent, &self.settings),
            };
            let opened_for =
                self.pane_accounts.get(&tab).filter(|(opened, _)| *opened == agent).map(|(_, id)| id.clone());
            let account = opened_for.clone().unwrap_or(picked);
            let (typed, ready) = crate::accounts::prepare(&command, agent, &account, &self.settings);
            if opened_for.is_none() {
                command = typed;
            }
            furnish = ready;
            self.accounts.insert(tab, account);
            self.limit_offers.dismissed.remove(&tab);
        }
        cx.spawn(async move |_, cx| {
            if let Some(furnish) = furnish {
                cx.background_spawn(async move { furnish() }).await;
            }
            cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
            let () = view.update(cx, |view, _| view.write(format!("{command}\r").into_bytes()));
        })
        .detach();
    }

    /// Shows a faint line from Akyba in the pane in front, or under a linked Mac's.
    pub fn note_in_front(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            self.say_on_linked(text.to_owned(), cx);
            return;
        }
        if let Some(tab) = self.focused_tab() {
            self.note(tab, text, cx);
        }
    }

    /// Shows a faint line from Akyba in a tab.
    fn note(&self, tab: TabId, text: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.terminals.get(&tab) {
            view.update(cx, |view, cx| view.note(text, cx));
        }
    }

    /// The repo or worktree the focused pane works in.
    fn focused_checkout(&self, cx: &gpui_kit::App) -> PathBuf {
        let Some(tab) = self.focused_tab() else { return self.project.clone() };
        self.checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.terminals.get(&tab).and_then(|view| git::toplevel(&view.read(cx).cwd)))
            .unwrap_or_else(|| self.project.clone())
    }

    /// A new tab in the focused pane, at the top of `checkout`, named `name`.
    fn recipe_tab(
        &mut self,
        checkout: &Path,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let tab = self.spawn_terminal(checkout, window, cx)?;
        self.names.insert(tab, name.to_owned());
        self.layout.add_tab(tab, None);
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Runs the recipe's setup in the focused pane's checkout, in a tab of its own. Safe to run again:
    /// for a worktree made some other way, or after the recipe changed.
    fn set_up_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        worktree_include::copy_into(&checkout);
        let Some(tab) = self.recipe_tab(&checkout, "Setup", window, cx) else { return };
        match recipe::for_checkout(&checkout) {
            Ok((recipe, source)) => match (recipe.setup_command(), source) {
                (Some(setup), source) => {
                    if source == Source::Guessed {
                        self.note(tab, &guessed(), cx);
                    }
                    self.type_into(tab, &setup, cx);
                }
                (None, Source::File) => self.note(tab, &format!("{} has no \"setup\" steps.", recipe::FILE), cx),
                (None, Source::Guessed) => self.note(tab, &no_recipe(), cx),
            },
            Err(problem) => self.note(tab, &problem, cx),
        }
    }

    /// Starts each of the recipe's `run` commands in a tab of its own, named after it.
    fn start_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let note = match recipe::for_checkout(&checkout) {
            Ok((recipe, source)) if !recipe.run.is_empty() => {
                for (index, (name, command)) in recipe.run.into_iter().enumerate() {
                    let Some(tab) = self.recipe_tab(&checkout, &name, window, cx) else { continue };
                    if index == 0 && source == Source::Guessed {
                        self.note(tab, &guessed(), cx);
                    }
                    self.type_into(tab, &command, cx);
                }
                return;
            }
            Ok((_, Source::File)) => format!("{} has no \"run\" commands.", recipe::FILE),
            Ok((_, Source::Guessed)) => no_recipe(),
            Err(problem) => problem,
        };
        if let Some(tab) = self.recipe_tab(&checkout, "Start", window, cx) {
            self.note(tab, &note, cx);
        }
    }

    /// Lists the selected repo's worktrees, to see what's finished and remove it.
    fn show_worktrees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        let pane_folders = self.terminals.values().map(|view| view.read(cx).cwd.clone()).collect();
        crate::worktrees_view::open(cx.weak_entity(), repo, pane_folders, window, cx);
    }

    /// Opens Clean up worktrees for this repository: the finished ones, to remove together.
    pub fn clean_up_worktrees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        let pane_folders = self.terminals.values().map(|view| view.read(cx).cwd.clone()).collect();
        crate::cleanup_view::open(cx.weak_entity(), repo, pane_folders, window, cx);
    }

    /// Writes the focused checkout's guessed recipe to `.akyba/worktree.json`, to adjust and commit,
    /// and opens it. A recipe that's already there just opens.
    fn create_recipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let path = checkout.join(recipe::FILE);
        if !path.exists() {
            let text = recipe::guess(&checkout).to_json();
            let written =
                path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, text));
            if let Err(error) = written {
                if let Some(tab) = self.recipe_tab(&checkout, "Recipe", window, cx) {
                    self.note(tab, &format!("Couldn't write {}: {error}", path.display()), cx);
                }
                return;
            }
        }
        self.open_file(&path, window, cx);
    }

    /// Reads the branch each tab is on and the pull request each tab works on, off the main thread.
    pub fn refresh_checkouts(&mut self, cx: &mut Context<Self>) {
        if self.checkout_refresh != Refresh::Idle {
            self.checkout_refresh = Refresh::RunningStale;
            return;
        }
        self.checkout_refresh = Refresh::Running;
        let tabs: Vec<TabSources> = self
            .terminals
            .iter()
            .map(|(tab, view)| {
                let view = view.read(cx);
                let names = [self.names.get(tab), self.session_names.get(tab), view.title.as_ref()];
                TabSources {
                    tab: *tab,
                    dir: view.cwd.clone(),
                    link: view.pull_request_link.clone(),
                    ticket: names.into_iter().flatten().find_map(|name| pull_request::ticket_in(name)),
                    number: names.into_iter().flatten().find_map(|name| pull_request::number_in(name)),
                }
            })
            .collect();
        cx.spawn(async move |this, cx| {
            let (checkouts, pull_requests, notes) = cx
                .background_spawn(async move {
                    // Whether gh is signed in, asked once, so the Pull requests tab knows to show.
                    crate::github::ready();
                    let read = read_checkouts(tabs);
                    // Uploads from the phone went into the worktree once; they live in Akyba's
                    // cache now, so any left there go.
                    for checkout in read.0.values() {
                        crate::phone_upload::remove_old_folder(&checkout.root);
                    }
                    read
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let stale = this.checkout_refresh == Refresh::RunningStale;
                this.checkout_refresh = Refresh::Idle;
                this.checkouts = checkouts;
                this.share_env_files(cx);
                this.refresh_overlaps(cx);
                this.refresh_links(cx);
                // Made-up agents keep their made-up pull requests.
                if std::env::var_os("AKYBA_FAKE_AGENTS").is_none() {
                    this.pull_requests = pull_requests;
                    this.review_notes = notes;
                }
                cx.notify();
                if stale {
                    this.refresh_checkouts(cx);
                }
            });
        })
        .detach();
    }

    /// Reads the servers each tab runs and the repos' Docker services, off the main thread.
    fn refresh_servers(&mut self, cx: &mut Context<Self>) {
        if self.reading_servers {
            return;
        }
        self.reading_servers = true;
        let shells: Vec<(TabId, u32, Option<PathBuf>)> = self
            .terminals
            .iter()
            .filter_map(|(tab, view)| {
                let shell = view.read(cx).shell_pid()?;
                Some((*tab, shell, self.checkouts.get(tab).map(|checkout| checkout.root.clone())))
            })
            .collect();
        let projects = self.projects.clone();
        cx.spawn(async move |this, cx| {
            let (servers, services) = cx
                .background_spawn(async move {
                    let by_shell = servers::read(
                        &shells.iter().map(|(_, shell, root)| (*shell, root.clone())).collect::<Vec<_>>(),
                    );
                    let servers: HashMap<TabId, Vec<Server>> = shells
                        .iter()
                        .filter_map(|(tab, shell, _)| Some((*tab, by_shell.get(shell)?.clone())))
                        .collect();
                    // Only this window's repos' services, run from the repo or one of its worktrees.
                    let services: Vec<Service> = servers::docker_services()
                        .into_iter()
                        .filter(|service| {
                            projects.contains(&service.folder)
                                || git::main_worktree(&service.folder).is_some_and(|main| projects.contains(&main))
                        })
                        .collect();
                    (servers, services)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading_servers = false;
                if this.servers != servers || this.services != services {
                    this.servers = servers;
                    this.services = services;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Saves the files when a tab's agent starts a turn and when it ends it, so the turn can be undone.
    /// Asking for a permission is part of a turn; it ends when the agent is done or idle.
    fn follow_turn(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.terminals.get(&tab).map(|view| view.read(cx).state) else { return };
        let in_turn = self.turns.get(&tab).is_some_and(|turn| turn.after.is_none());
        let starts = state == AgentState::Working && !in_turn;
        let ends =
            in_turn && matches!(state, AgentState::YourTurn | AgentState::Idle | AgentState::Error | AgentState::Shell);
        if !starts && !ends {
            return;
        }
        let checkout = if starts {
            self.checkouts
                .get(&tab)
                .map(|checkout| checkout.root.clone())
                .or_else(|| self.terminals.get(&tab).and_then(|view| git::toplevel(&view.read(cx).cwd)))
        } else {
            self.turns.get(&tab).map(|turn| turn.checkout.clone())
        };
        let Some(checkout) = checkout else { return };
        if starts {
            self.turns.insert(
                tab,
                Turn {
                    checkout: checkout.clone(),
                    before: None,
                    after: None,
                    files: Vec::new(),
                    undone: false,
                    busy: false,
                    said: None,
                },
            );
        }
        let name = format!("turns/{}/{}", tab.0, if starts { "before" } else { "after" });
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn({
                    let checkout = checkout.clone();
                    async move { snapshot::take(&checkout, &name).ok() }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(turn) = this.turns.get_mut(&tab) else { return };
                if starts {
                    turn.before = saved;
                } else {
                    turn.files = match (&turn.before, &saved) {
                        (Some(before), Some(after)) => snapshot::changed_between(&turn.checkout, before, after),
                        _ => Vec::new(),
                    };
                    // A turn that ends without its start saved has nothing to go back to.
                    turn.after = saved.or_else(|| Some(Snapshot { commit: String::new(), tree: String::new() }));
                    // The agent changed files: the checks run before say nothing about them now.
                    let changed = (!turn.files.is_empty()).then(|| turn.checkout.clone());
                    if let Some(runs) = changed.and_then(|checkout| this.check_runs.get_mut(&checkout)) {
                        for run in runs.iter_mut() {
                            run.shown = false;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the files of a tab's agent's last turn back as they were before it (or, once undone, as
    /// it left them). Refused when any of them changed since, so no later work is lost.
    pub fn undo_turn(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(turn) = self.turns.get_mut(&tab) else { return };
        let (Some(before), Some(after)) = (turn.before.clone(), turn.after.clone()) else { return };
        if turn.busy || turn.files.is_empty() {
            return;
        }
        turn.busy = true;
        let (checkout, files, undoing) = (turn.checkout.clone(), turn.files.clone(), !turn.undone);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    // Where the files should be now: as the turn left them, or as the undo did.
                    let (expected, target) = if undoing { (&after, &before) } else { (&before, &after) };
                    let now = snapshot::take(&checkout, &format!("turns/{}/now", tab.0))?;
                    let moved: Vec<String> = snapshot::changed_between(&checkout, expected, &now)
                        .into_iter()
                        .filter(|file| files.contains(file))
                        .collect();
                    if !moved.is_empty() {
                        // What matters first: there's room for little more in the pane's header.
                        let name = |path: &String| path.rsplit('/').next().unwrap_or(path).to_owned();
                        let names: Vec<String> = moved.iter().map(name).collect();
                        return Err(format!("Nothing put back: {} changed since", names.join(", ")));
                    }
                    snapshot::put_back(&checkout, expected, target)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(turn) = this.turns.get_mut(&tab) else { return };
                turn.busy = false;
                turn.said = Some(match &done {
                    Ok(count) if undoing => {
                        Ok(format!("Undid the last turn: {count} file{} as before", if *count == 1 { "" } else { "s" }))
                    }
                    Ok(_) => Ok("Redid the last turn".to_owned()),
                    Err(problem) => Err(problem.clone()),
                });
                if done.is_ok() {
                    turn.undone = undoing;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The agents waiting for you, for the list: what each waits for, where it works.
    pub fn waiting_rows(&self, cx: &gpui_kit::App) -> Vec<crate::queue_view::Row> {
        let mut rows: Vec<crate::queue_view::Row> = self
            .all_tabs()
            .into_iter()
            .filter_map(|tab| {
                let view = self.terminals.get(&tab)?.read(cx);
                if !view.state.asks_for_you() {
                    return None;
                }
                // The answers the agent offers, read off its screen, while it waits for one.
                let choices = if view.state == AgentState::NeedsYou {
                    akyba_core::choices::choices(&view.terminal().screen_text())
                } else {
                    Vec::new()
                };
                Some(crate::queue_view::Row {
                    at: crate::queue_view::At::Here(tab),
                    name: self.tab_name(tab, cx),
                    place: self.place(tab, cx),
                    state: view.state,
                    waiting: self.waits.get(&tab).cloned(),
                    choices,
                })
            })
            .collect();
        rows.extend(Self::waiting_rows_there(cx));
        rows
    }

    /// Every linked Mac's agents that wait for you, after this Mac's in the list.
    fn waiting_rows_there(cx: &gpui_kit::App) -> Vec<crate::queue_view::Row> {
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return Vec::new() };
        machines
            .list
            .iter()
            .flat_map(|machine| {
                machine.panes.iter().filter(|pane| pane.state().asks_for_you()).map(|pane| {
                    let repo =
                        machine.repos.iter().find(|repo| repo.id == pane.repo).map_or("", |repo| repo.name.as_str());
                    let choices = pane
                        .waiting
                        .as_ref()
                        .map(|waiting| {
                            waiting
                                .choices
                                .iter()
                                .map(|choice| akyba_core::choices::Choice {
                                    key: choice.key.clone(),
                                    label: choice.label.clone(),
                                    moves: None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    crate::queue_view::Row {
                        at: crate::queue_view::At::There(machine.key, pane.id.clone()),
                        name: pane.name.clone(),
                        place: format!("{repo} on {}", machine.saved.name),
                        state: pane.state(),
                        waiting: pane.waiting.as_ref().map(akyba_core::phone::remote::Waiting::read),
                        choices,
                    }
                })
            })
            .collect()
    }

    /// Answers a waiting agent's permission, here or on a linked Mac.
    pub fn answer_at(&mut self, at: &crate::queue_view::At, allow: bool, cx: &mut Context<Self>) {
        match at {
            crate::queue_view::At::Here(tab) => {
                let _ = self.answer_permission(*tab, allow, cx);
            }
            crate::queue_view::At::There(key, pane) => {
                crate::machines::tell(
                    *key,
                    &akyba_core::phone::protocol::FromPhone::Answer { pane: pane.clone(), allow },
                    cx,
                );
            }
        }
    }

    /// Picks one of a waiting agent's answers, here or on a linked Mac.
    pub fn choose_at(&mut self, at: &crate::queue_view::At, key: &str, cx: &mut Context<Self>) {
        match at {
            crate::queue_view::At::Here(tab) => {
                let _ = self.choose(*tab, key, cx);
            }
            crate::queue_view::At::There(machine, pane) => {
                let choose = akyba_core::phone::protocol::FromPhone::Choose { pane: pane.clone(), key: key.to_owned() };
                crate::machines::tell(*machine, &choose, cx);
            }
        }
    }

    /// Shows a waiting agent's pane, here or on a linked Mac.
    pub fn go_to(&mut self, at: &crate::queue_view::At, window: &mut Window, cx: &mut Context<Self>) {
        match at {
            crate::queue_view::At::Here(tab) => {
                self.go_to_tab(*tab, window, cx);
            }
            crate::queue_view::At::There(key, pane) => self.show_remote_pane(*key, pane, window, cx),
        }
    }

    /// Every pane, for Send to several agents: where it works, and what a message would do there.
    pub fn broadcast_panes(&self, cx: &gpui_kit::App) -> Vec<crate::broadcast_view::Pane> {
        use crate::broadcast_view::{Pane, Reach};
        self.all_tabs()
            .into_iter()
            .filter_map(|tab| {
                let view = self.terminals.get(&tab)?.read(cx);
                let program = view.foreground_pid().and_then(process_name)?;
                // A login shell is named with a dash in front, `-zsh`.
                let program = program.trim_start_matches('-');
                let reach = if AGENTS.contains(&program) {
                    Reach::Agent
                } else if SHELLS.contains(&program) {
                    Reach::Shell
                } else {
                    Reach::Busy(program.to_owned())
                };
                Some(Pane {
                    at: crate::queue_view::At::Here(tab),
                    name: self.tab_name(tab, cx),
                    place: self.place(tab, cx),
                    reach,
                })
            })
            .chain(Self::broadcast_panes_there(cx))
            .collect()
    }

    /// Each linked Mac's panes, after this Mac's: an agent's reads the message as typed, a shell's
    /// starts the agent with it.
    fn broadcast_panes_there(cx: &gpui_kit::App) -> Vec<crate::broadcast_view::Pane> {
        use crate::broadcast_view::{Pane, Reach};
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return Vec::new() };
        machines
            .list
            .iter()
            .flat_map(|machine| {
                machine.panes.iter().map(|pane| {
                    let repo =
                        machine.repos.iter().find(|repo| repo.id == pane.repo).map_or("", |repo| repo.name.as_str());
                    Pane {
                        at: crate::queue_view::At::There(machine.key, pane.id.clone()),
                        name: pane.name.clone(),
                        place: format!("{repo} on {}", machine.saved.name),
                        reach: if pane.agent.is_some() { Reach::Agent } else { Reach::Shell },
                    }
                })
            })
            .collect()
    }

    /// Sends one message to several panes, read again now in case one changed: typed into the
    /// agent, or starting Claude with it where there's only a shell. Busy panes are left alone.
    pub fn send_to_panes(&mut self, tabs: &[crate::queue_view::At], message: &str, cx: &mut Context<Self>) {
        use crate::broadcast_view::Reach;
        for pane in self.broadcast_panes(cx) {
            if !tabs.contains(&pane.at) {
                continue;
            }
            // A linked Mac's pane gets it as typed there, or the agent's start with it.
            if let crate::queue_view::At::There(key, id) = &pane.at {
                let text = match pane.reach {
                    Reach::Agent => message.to_owned(),
                    Reach::Shell => {
                        let command = crate::agent_choice::current(cx).start(Some(message), settings::shell_quote);
                        crate::agent_choice::as_typed(&command, cx)
                    }
                    Reach::Busy(_) => continue,
                };
                crate::machines::message(*key, id, text, cx);
                continue;
            }
            let crate::queue_view::At::Here(tab) = pane.at else { continue };
            let Some(view) = self.terminals.get(&tab) else { continue };
            match pane.reach {
                Reach::Agent => view.update(cx, |view, _| {
                    view.paste(message);
                    view.write(b"\r".to_vec());
                }),
                Reach::Shell => {
                    let command = crate::agent_choice::current(cx).start(Some(message), settings::shell_quote);
                    let command = format!("{}\r", crate::agent_choice::as_typed(&command, cx));
                    view.update(cx, |view, _| view.write(command.into_bytes()));
                }
                Reach::Busy(_) => {}
            }
        }
        cx.notify();
    }

    /// Where a tab works, for lists: its folder, and its branch when known.
    fn place(&self, tab: TabId, cx: &gpui_kit::App) -> String {
        let folder = self
            .terminals
            .get(&tab)
            .and_then(|view| view.read(cx).cwd.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_default();
        match self.checkouts.get(&tab) {
            Some(checkout) => format!("{folder} · {}", checkout.branch),
            None => folder,
        }
    }

    /// Answers the permission a tab's agent asks for, by pressing what you would in the pane:
    /// Return for Claude's highlighted "Yes", Escape for "No". Only while it really asks.
    pub fn answer_permission(&mut self, tab: TabId, allow: bool, cx: &mut Context<Self>) -> bool {
        let asks = matches!(self.waits.get(&tab), Some(Waiting::Permission { .. }));
        let Some(view) = self.terminals.get(&tab).cloned() else { return false };
        let program = view.read(cx).foreground_pid().and_then(process_name);
        // Claude Code and Codex answer with their own keys; another agent isn't pressed for.
        let Some(agent) = program.as_deref().and_then(Agent::of_program) else { return false };
        if !asks || view.read(cx).state != AgentState::NeedsYou {
            return false;
        }
        view.update(cx, |view, _| view.write(agent.answer_keys(allow).to_vec()));
        self.waits.remove(&tab);
        cx.notify();
        true
    }

    /// Picks one of the answers the tab's agent shows on its screen, by its key, while it waits for
    /// you: what typing it there would do. False when the answer isn't on the screen any more.
    pub fn choose(&mut self, tab: TabId, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.terminals.get(&tab).cloned() else { return false };
        let waiting = view.read(cx).state == AgentState::NeedsYou;
        let screen = view.read(cx).terminal().screen_text();
        let Some(choice) = akyba_core::choices::offered(&screen, waiting, key) else { return false };
        view.update(cx, |view, _| view.write(choice.bytes()));
        self.waits.remove(&tab);
        cx.notify();
        true
    }

    /// Whether a tab shows its agent's conversation: in conversation mode, or switched to it by hand,
    /// while an agent runs there. A shell, or a pane whose agent has ended, shows its terminal.
    pub fn shows_conversation(&self, tab: TabId, cx: &gpui_kit::App) -> bool {
        let agent = self.agent_in(tab).is_some()
            && self.terminals.get(&tab).is_some_and(|view| view.read(cx).state != AgentState::Shell);
        self.settings.pane_view.shown(self.switched.contains(&tab), agent) == PaneView::Conversation
    }

    /// What a pane in conversation mode asks of you under its conversation, as phones see it.
    pub fn conversation_ask(&self, tab: TabId, cx: &gpui_kit::App) -> akyba_core::conversation_view::Ask {
        use akyba_core::conversation_view::Ask;
        let Some(view) = self.terminals.get(&tab) else { return Ask::Nothing };
        let view = view.read(cx);
        let (needs_you, failed) = (view.state == AgentState::NeedsYou, view.state == AgentState::Error);
        akyba_core::conversation_view::ask_for(self.waits.get(&tab), needs_you, failed, &view.terminal().screen_text())
    }

    /// Switches a pane with an agent between its terminal and its conversation (its ⋯, ⌥⌘T), and
    /// gives the keyboard to what shows.
    pub fn switch_view(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent_in(tab).is_none() {
            return;
        }
        if !self.switched.remove(&tab) {
            self.switched.insert(tab);
        }
        self.sync_conversations(window, cx);
        self.focus_pane_view(tab, window, cx);
        cx.notify();
    }

    /// Gives a pane's keyboard to what it shows: its conversation's message box, or its terminal.
    fn focus_pane_view(&self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(conversation) = self.conversations.get(&tab).filter(|_| self.shows_conversation(tab, cx)) {
            window.focus(&conversation.read(cx).composer_focus(cx), cx);
        } else if let Some(view) = self.terminals.get(&tab) {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    /// Makes a conversation view for each pane in front that shows one, and lets go of the rest.
    /// The keyboard follows: a terminal that had it while its conversation shows hands it to the
    /// message box, and a message box that had it hands it back to the terminal.
    fn sync_conversations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing: HashSet<TabId> = self
            .layout
            .rows
            .iter()
            .flat_map(|row| row.cells.iter().map(|cell| cell.active))
            .filter(|tab| self.shows_conversation(*tab, cx))
            .collect();
        let mut focus = None;
        for (tab, view) in &self.conversations {
            if !showing.contains(tab)
                && view.read(cx).composer_focus(cx).contains_focused(window, cx)
                && let Some(terminal) = self.terminals.get(tab)
            {
                focus = Some(terminal.focus_handle(cx));
            }
        }
        self.conversations.retain(|tab, _| showing.contains(tab));
        for tab in showing {
            let Some(terminal) = self.terminals.get(&tab).cloned() else { continue };
            let view = if let Some(view) = self.conversations.get(&tab) {
                view.clone()
            } else {
                let workspace = cx.weak_entity();
                let view = cx.new(|cx| {
                    crate::conversation_view::ConversationView::new(tab, terminal.clone(), workspace, window, cx)
                });
                self.conversations.insert(tab, view.clone());
                view
            };
            // A screen shown in place in the conversation keeps the keys it was given.
            if terminal.focus_handle(cx).contains_focused(window, cx) && !view.read(cx).shows_screen() {
                focus = Some(view.read(cx).composer_focus(cx));
            }
        }
        if let Some(focus) = focus {
            cx.defer_in(window, move |_, window, cx| window.focus(&focus, cx));
        }
    }

    /// Makes a conversation view for each of the showing linked Mac's panes whose agent runs, in
    /// conversation mode, and lets go of the rest (which stops following them).
    fn sync_remote_conversations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing: Vec<(u64, String)> = match &self.remote {
            Some((key, repo)) if self.settings.pane_view == PaneView::Conversation => crate::machines::get(*key, cx)
                .map_or_else(Vec::new, |machine| {
                    machine
                        .panes
                        .iter()
                        .filter(|pane| pane.repo == *repo && pane.group == self.remote_group)
                        .filter(|pane| pane.agent.is_some() && pane.state() != AgentState::Shell)
                        .map(|pane| (*key, pane.id.clone()))
                        .collect()
                }),
            _ => Vec::new(),
        };
        self.remote_conversations.retain(|shown, _| showing.contains(shown));
        for (key, pane) in showing {
            if !self.remote_conversations.contains_key(&(key, pane.clone())) {
                let workspace = cx.weak_entity();
                let id = pane.clone();
                let view =
                    cx.new(|cx| crate::conversation_view::ConversationView::linked(key, id, workspace, window, cx));
                self.remote_conversations.insert((key, pane), view);
            }
        }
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

    /// Reads what each tab's session used in the plan's current 5-hour window, off the main thread.
    fn refresh_spent(&mut self, cx: &mut Context<Self>) {
        // One read at a time: the next turn's end finds the transcripts read and starts another.
        let Some(mut tallies) = self.tallies.take() else { return };
        let since = crate::usage::window_start(cx);
        let transcripts: Vec<(TabId, PathBuf)> =
            self.transcripts.iter().map(|(tab, path)| (*tab, path.clone())).collect();
        cx.spawn(async move |this, cx| {
            let (spent, tallies) = cx
                .background_spawn(async move {
                    tallies.retain(|tab, _| transcripts.iter().any(|(open, _)| open == tab));
                    let spent = transcripts
                        .into_iter()
                        .map(|(tab, path)| {
                            let tally = tallies.entry(tab).or_default();
                            tally.read_new(&path);
                            tally.forget_before(since);
                            (tab, tally.since(since))
                        })
                        .collect::<HashMap<TabId, Tokens>>();
                    (spent, tallies)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.spent = spent;
                this.tallies = Some(tallies);
                this.write_shares(cx);
            });
        })
        .detach();
    }

    /// Writes each pane's session's share of the 5-hour limit, estimated from its part of what all
    /// the panes' sessions used (or its tokens when the plan has no limits to share), for Akyba's
    /// status line to show under Claude's prompt. Off the main thread.
    fn write_shares(&self, cx: &mut Context<Self>) {
        let Some(path) = crate::status_line::shares_path() else { return };
        let all: u64 = self.spent.values().map(Tokens::counted).sum();
        let percent = crate::usage::session_percent(cx);
        let shares: Vec<(String, String)> = self
            .spent
            .iter()
            .filter(|(_, tokens)| tokens.counted() > 0)
            .filter_map(|(tab, tokens)| {
                // Only Claude Code runs Akyba's status line.
                let session = self.sessions.get(tab).filter(|(agent, _)| *agent == Agent::Claude)?.1.clone();
                #[expect(clippy::cast_precision_loss, reason = "a share shown as a whole percentage")]
                let share = tokens.counted() as f64 / all.max(1) as f64;
                let label = match percent {
                    Some(percent) => format!("≈{:.0}%", (share * percent).max(1.)),
                    None => format!("{} tokens", session_usage::short(tokens.counted())),
                };
                Some((session, label))
            })
            .collect();
        let now = crate::worktrees_view::now();
        cx.background_spawn(async move {
            let _ = std::fs::write(path, akyba_core::status_line::shares_file(&shares, now));
        })
        .detach();
    }

    /// Finds the panes' checkouts that change the same files as another of their repository's, off the
    /// main thread: after the branches are read, and when an agent finishes a turn.
    fn refresh_overlaps(&mut self, cx: &mut Context<Self>) {
        if self.reading_overlaps {
            return;
        }
        let roots: std::collections::BTreeSet<PathBuf> =
            self.checkouts.values().map(|checkout| checkout.root.clone()).collect();
        if roots.len() < 2 {
            if !self.overlaps.is_empty() {
                self.overlaps.clear();
                cx.notify();
            }
            return;
        }
        self.reading_overlaps = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let changed = roots.into_iter().map(|root| (root.clone(), overlap::changed_files(&root))).collect();
                    overlap::overlaps(&changed, git::main_worktree)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading_overlaps = false;
                if this.overlaps != found {
                    this.overlaps = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The repos' Docker Compose services running with ports, for the bottom bar.
    pub fn services(&self) -> &[Service] {
        &self.services
    }

    /// Links the main checkout's env files into each worktree a tab is in, once a session, also
    /// worktrees an agent or a script made.
    fn share_env_files(&mut self, cx: &mut Context<Self>) {
        if !self.settings.share_env_files {
            return;
        }
        let new: Vec<PathBuf> = self
            .checkouts
            .values()
            .map(|checkout| checkout.root.clone())
            .filter(|root| self.env_shared.insert(root.clone()))
            .collect();
        if !new.is_empty() {
            cx.background_spawn(async move {
                for root in new {
                    shared_env::share(&root);
                }
            })
            .detach();
        }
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

    /// Opens or closes the Tickets panel, reading the tickets again as it opens. A maximised pane
    /// covers it, so the pane is restored and the panel shows.
    pub fn toggle_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.uncover() || !self.panels.tickets {
            self.open_tickets(window, cx);
        } else {
            self.panels.tickets = false;
        }
        self.remember_panels(cx);
        cx.notify();
    }

    /// Shows the Tickets panel, made the first time, and reads the tickets again.
    fn open_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.tickets = true;
        if self.tickets_view.is_none() {
            let workspace = cx.weak_entity();
            self.tickets_view = Some(cx.new(|cx| TicketsView::new(workspace, window, cx)));
        }
        self.refresh_tickets(cx);
        cx.notify();
    }

    /// The tickets that have a pane working on them, by key.
    pub fn tickets_with_agents(&self, cx: &gpui_kit::App) -> HashSet<String> {
        self.all_tabs()
            .into_iter()
            .filter_map(|tab| self.ticket_of(tab, cx).map(|ticket| ticket.key().to_owned()))
            .collect()
    }

    /// The pull request a tab works on.
    fn pull_request_of(&self, tab: TabId) -> Option<&PullRequest> {
        self.pull_requests.get(&tab)
    }

    /// A new file or folder in the sidebar's tree, beside what's selected there.
    fn ask_new(&mut self, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(linked) = &self.linked {
            linked.files.clone().update(cx, |files, cx| files.ask_new(None, is_dir, window, cx));
            return;
        }
        if let Some(views) = self.roots.get(&self.root) {
            views.files.update(cx, |files, cx| files.ask_new(None, is_dir, window, cx));
        }
    }

    /// What the pane's ⋯ menu says about its work before its actions, as the iPhone's does: the
    /// ticket, the pull request with its checks in words, the preview, review comments, shared
    /// files, the team, the attempt, the same work in other repos, the servers and the checks run
    /// here. Each opens what it names.
    fn work_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let mut facts = Vec::new();
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return facts };
        // The account the agent runs on, once the agent has more than one to tell apart.
        if let Some((agent, account)) = self.account_in(tab)
            && let Some(name) = crate::accounts::shown_name(agent, &account, &self.settings)
        {
            let mark = chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED));
            facts.push(menu::Fact::new(mark, name).detail(format!("The {} account it runs on", agent.name())));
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
    /// team, the attempt, linked repos, servers and the checks run here.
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
                    format!("{count} shared file{s}"),
                )
                .detail(format!("Also changed in {}: they'll meet at merge time", names.join(", "))),
            );
        }
        if let Some(team) = self.teams.get(&tab) {
            let (done, all) = team.progress();
            let mut words = format!("Team of {}", team.members.len());
            if all > 0 {
                let _ = write!(words, " · {done}/{all} tasks");
            }
            let unread = team.unread();
            if unread > 0 {
                let _ = write!(words, " · {unread} unread");
            }
            let (workspace, title) = (cx.weak_entity(), team.name.clone());
            facts.push(menu::Fact::new(faint("users"), words).open(move |window, cx| {
                crate::team_view::open(workspace.clone(), tab, title.clone(), window, cx);
            }));
        }
        if let Some((_, number)) = checkout.and_then(|checkout| best_of::attempt_of(&checkout.branch)) {
            facts.push(
                menu::Fact::new(faint("git-fork"), format!("Attempt {number}"))
                    .detail("One of several agents on the same task")
                    .open(|window, cx| window.dispatch_action(Box::new(CompareAttempts), cx)),
            );
        }
        for (folder, repo) in self.links.get(&tab).into_iter().flatten() {
            let (workspace, folder) = (cx.weak_entity(), folder.clone());
            facts.push(
                menu::Fact::new(faint("link-2"), repo.clone()).detail("The same work in another repository").open(
                    move |window, cx| {
                        let _ = workspace.update(cx, |this, cx| this.go_to_folder(&folder, window, cx));
                    },
                ),
            );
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

    /// Checks run, a line each: how it went, opening its log, and for a failed one a line that
    /// sends what it failed on to the agent in `tab`.
    fn check_facts<'a>(
        tab: TabId,
        runs: impl Iterator<Item = &'a CheckRun>,
        cx: &mut Context<Self>,
    ) -> Vec<menu::Fact> {
        let mut facts = Vec::new();
        for run in runs {
            let (name, tint, words) = match &run.outcome {
                None => ("circle-dot", color::BLUE, "running".to_owned()),
                Some(outcome) if outcome.passed() => {
                    ("circle-check", color::TERM_GREEN, format!("passed in {} s", outcome.seconds))
                }
                Some(outcome) if outcome.no_tests => ("circle-x", color::RED, "ran no tests".to_owned()),
                Some(outcome) => ("circle-x", color::RED, format!("failed after {} s", outcome.seconds)),
            };
            let (workspace, log) = (cx.weak_entity(), run.log.clone());
            facts.push(
                menu::Fact::new(chrome::icon(name, icon::SM, theme::color(tint)), format!("{} {words}", run.name))
                    .detail(run.command.clone())
                    .open(move |window, cx| {
                        let _ = workspace.update(cx, |this, cx| {
                            if log.is_file() {
                                this.open_file(&log, window, cx);
                            }
                        });
                    }),
            );
            if run.outcome.as_ref().is_some_and(|outcome| !outcome.passed()) {
                let (workspace, name) = (cx.weak_entity(), run.name.clone());
                facts.push(
                    menu::Fact::new(faint("wrench"), format!("Send what {} failed on to the agent", run.name)).open(
                        move |window, cx| {
                            let _ = workspace.update(cx, |this, cx| this.send_check_failure(tab, &name, window, cx));
                        },
                    ),
                );
            }
        }
        facts
    }

    /// The menu of a pane, as it stands: maximised or not, with a pull request or not.
    fn menu_for_pane(&self, cell: CellId, cx: &gpui_kit::App) -> Vec<menu::Item> {
        let tab = self.layout.cell(cell).map(|cell| cell.active);
        let view = tab
            .filter(|tab| self.agent_in(*tab).is_some())
            .map(|tab| if self.shows_conversation(tab, cx) { PaneView::Conversation } else { PaneView::Terminal });
        pane_menu(self.layout.maximized == Some(cell), tab.and_then(|tab| self.pull_request_of(tab)).is_some(), view)
    }

    /// The ticket a tab works on: a ticket whose key is the tab's name, its Claude session's name
    /// or its branch.
    pub fn ticket_of(&self, tab: TabId, cx: &gpui_kit::App) -> Option<&Ticket> {
        if self.tracker.tickets.is_empty() {
            return None;
        }
        let view = self.terminals.get(&tab)?.read(cx);
        let mut names: Vec<String> = Vec::new();
        names.extend(self.names.get(&tab).cloned());
        names.extend(self.session_names.get(&tab).cloned());
        names.extend(view.title.clone());
        names.extend(self.checkouts.get(&tab).map(|checkout| checkout.branch.clone()));
        // Compared as branches are named, so #12 is found on branch 12-filter-on-every-list-page.
        self.tracker.tickets.iter().find(|ticket| names.iter().any(|name| git::names_ticket(name, ticket.key())))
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

    /// Made-up tickets from a made-up tracker, and the Tickets panel open (`pnpm demo`, spikes, screenshots).
    pub fn fake_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
        let day = 24 * 60 * 60 * 1000;
        let ticket =
            |id: &str, key: &str, title: &str, status: &str, colour: &str, more: (&str, &str, &str, Option<i64>)| {
                let (list, priority, tag, due) = more;
                let space = if list == "API" { "Platform" } else { "Shop" };
                Ticket {
                    id: id.to_owned(),
                    key: key.to_owned(),
                    title: title.to_owned(),
                    status: status.to_owned(),
                    status_color: Some(colour.to_owned()),
                    source: "Made-up issues".to_owned(),
                    stage: None,
                    url: format!("https://tickets.example.com/{key}"),
                    group: Some(space.to_owned()),
                    list: Some(list.to_owned()),
                    priority: Some(priority.to_owned()),
                    tags: vec![tag.to_owned()],
                    due: due.map(|days| now + days * day),
                }
            };
        self.tracker.tickets = vec![
            ticket(
                "a1",
                "AKY-44",
                "Tour skips stops that aren't on screen",
                "in progress",
                "#5f55ee",
                ("Mac", "high", "onboarding", Some(2)),
            ),
            ticket(
                "a2",
                "AKY-47",
                "Release notes from docs/releases",
                "in progress",
                "#5f55ee",
                ("Mac", "urgent", "release", Some(-1)),
            ),
            ticket(
                "a3",
                "AKY-45",
                "Taps reach a linked Mac's simulator",
                "review",
                "#f8ae00",
                ("Mac", "normal", "other-macs", Some(5)),
            ),
            ticket(
                "a4",
                "AKY-46",
                "Dock badge counts agents that need you",
                "review",
                "#f8ae00",
                ("Mac", "normal", "mac", None),
            ),
            ticket(
                "a5",
                "AKY-41",
                "Remember the last account per repo",
                "to do",
                "#87909e",
                ("Mac", "low", "accounts", None),
            ),
            ticket(
                "a6",
                "AKY-42",
                "Pair a phone by scanning a code",
                "to do",
                "#87909e",
                ("Phone", "high", "phone", Some(12)),
            ),
            ticket(
                "a7",
                "AKY-43",
                "Download button picks the Mac's chip",
                "to do",
                "#87909e",
                ("Site", "normal", "site", None),
            ),
            ticket(
                "a8",
                "AKY-48",
                "Relay reconnects after sleep",
                "to do",
                "#87909e",
                ("Relay", "normal", "relay", None),
            ),
        ];
        // The tickets come through a tracker like any other's, so everything that shows them is
        // shown working without reaching a real one.
        let made_up = Arc::new(tracker::MadeUp(self.tracker.tickets.clone()));
        let connection = self.tracker.entry(tracker::Kind::MadeUp);
        connection.tracker = Some(made_up);
        connection.account = Some("the demo".to_owned());
        let workspace = cx.weak_entity();
        self.tickets_view = Some(cx.new(|cx| TicketsView::new(workspace, window, cx)));
        self.panels.tickets = true;
        cx.notify();
    }

    /// Made-up groups for screenshots, each with the panes named by their number
    /// (`AKYBA_FAKE_GROUPS=Onboarding:1+4,Release 0.7:2`); `AKYBA_SHOW_GROUP=Onboarding` shows one.
    /// A spike's account login, as Settings shows it (`AKYBA_FAKE_LOGIN=Work:waiting` or `Work:done`):
    /// waiting on the first pane, or just landed.
    pub fn fake_login(&mut self, cx: &mut Context<Self>) {
        let Ok(wanted) = std::env::var("AKYBA_FAKE_LOGIN") else { return };
        let Some((name, how)) = wanted.split_once(':') else { return };
        let agent = Agent::Claude;
        let Some(id) = crate::accounts::of(agent, &self.settings)
            .into_iter()
            .find(|choice| choice.name == name)
            .map(|choice| choice.id)
        else {
            return;
        };
        match how {
            "waiting" => {
                if let Some(tab) = self.terminals.keys().min().copied() {
                    self.logging_in.insert((agent, id), tab);
                }
            }
            _ => self.just_logged_in = Some((agent, id)),
        }
        cx.notify();
    }

    pub fn fake_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(groups) = std::env::var("AKYBA_FAKE_GROUPS") else { return };
        for entry in groups.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
            let (name, panes) = entry.split_once(':').unwrap_or((entry, ""));
            let key = self.new_group(name.trim().to_owned(), cx);
            for pane in panes.split('+').filter_map(|pane| pane.trim().parse::<u64>().ok()) {
                self.move_to_group(TabId(pane), key.clone(), window, cx);
            }
            // In rows of two, as someone would arrange four agents, not one narrow row.
            if let Some(grid) = self.pages.get_mut(&key)
                && grid.tabs().count() > 2
            {
                let tabs: Vec<TabId> = grid.tabs().collect();
                let mut rows = Layout::default();
                for (index, tab) in tabs.into_iter().enumerate() {
                    match index {
                        0 => rows.add_tab(tab, None),
                        _ if index % 2 == 1 => rows.split_right(tab, None),
                        _ => rows.split_down(tab, None),
                    }
                }
                rows.even_out();
                *grid = rows;
            }
        }
        if let Ok(shown) = std::env::var("AKYBA_SHOW_GROUP")
            && let Some(group) = self.groups.iter().find(|group| group.name == shown).map(|group| group.key.clone())
        {
            self.show_group(group, window, cx);
        }
    }

    /// Gives the panes made-up agents, so screenshots show agents in every state without running Claude.
    pub fn fake_agents(&mut self, cx: &mut Context<Self>) {
        // As agents reporting their states would, made-up ones sort the panes when that's on.
        self.sort_soon(cx);
        let samples = [
            (AgentState::Working, Some(40), "Running cargo test", None),
            (AgentState::NeedsYou, None, "Which notes go in 0.7?", Some((214, PrState::Open))),
            (AgentState::YourTurn, None, "Done: taps reach Studio's simulator", Some((216, PrState::Draft))),
            (AgentState::Working, Some(72), "Counting the panes that need you", None),
        ];
        // `AKYBA_FAKE_STATES=working,needs-you,…` sets the panes' states in order, so the frames of
        // a demo clip can show agents moving from one to the next.
        let states: Vec<Option<AgentState>> = std::env::var("AKYBA_FAKE_STATES")
            .map(|states| {
                states
                    .split(',')
                    .map(|state| match state.trim() {
                        "working" => Some(AgentState::Working),
                        "needs-you" => Some(AgentState::NeedsYou),
                        "your-turn" => Some(AgentState::YourTurn),
                        "error" => Some(AgentState::Error),
                        "idle" => Some(AgentState::Idle),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Every tab's, in every task's grid, the samples over again past the fourth.
        let mut put_aside: Vec<(&PathBuf, &Layout)> = self.pages.iter().collect();
        put_aside.sort_by_key(|(task, _)| (*task).clone());
        let tabs: Vec<TabId> =
            self.layout.tabs().chain(put_aside.into_iter().flat_map(|(_, grid)| grid.tabs())).collect();
        // `shell` leaves that pane a plain terminal, as a dev server's would be.
        let shells: Vec<bool> = std::env::var("AKYBA_FAKE_STATES")
            .map(|states| states.split(',').map(|state| state.trim() == "shell").collect())
            .unwrap_or_default();
        let mut pull_requests = 0;
        for (index, (tab, (state, progress, message, pull_request))) in
            tabs.into_iter().zip(samples.into_iter().cycle()).enumerate()
        {
            if shells.get(index).copied().unwrap_or(false) {
                continue;
            }
            let state = states.get(index).copied().flatten().unwrap_or(state);
            if let Some((number, state)) = pull_request {
                let number = number + 10 * (index as u64 / 4);
                let url = format!("https://github.com/akyba-demo/akyba/pull/{number}");
                let title = FAKE_SESSIONS[index % FAKE_SESSIONS.len()].to_owned();
                // Made-up checks too: one pane's failed, one's running, the rest passed.
                pull_requests += 1;
                let checks = match pull_requests {
                    1 => pull_request::Checks {
                        passed: 3,
                        running: Vec::new(),
                        failed: vec![pull_request::Check { name: "test".to_owned(), url: None }],
                    },
                    2 => pull_request::Checks { passed: 2, running: vec!["e2e".to_owned()], failed: Vec::new() },
                    _ => pull_request::Checks { passed: 4, ..Default::default() },
                };
                let preview = (pull_requests == 2).then(|| pull_request::Preview {
                    url: Some(format!("https://pr-{number}.akyba-demo.dev")),
                    name: format!("pr-{number}"),
                    ready: true,
                });
                self.pull_requests.insert(tab, PullRequest { number, title, url, state, checks, head: None, preview });
                if pull_requests == 2 {
                    let thread = |path: &str, line, said: &str| pull_request::Thread {
                        path: path.to_owned(),
                        line: Some(line),
                        comments: vec![("reviewer".to_owned(), said.to_owned())],
                    };
                    self.review_notes.insert(
                        tab,
                        ReviewNotes {
                            threads: vec![
                                thread("crates/akyba/src/simulator.rs", 112, "Scale the tap to the screen's points."),
                                thread("crates/akyba/src/simulator.rs", 140, "Add a test for a rotated screen."),
                            ],
                            changes_requested: Vec::new(),
                        },
                    );
                }
            }
            // Each its own made-up session name, as Claude Code titles its terminal; another Mac's
            // spike starts further down the list (`AKYBA_FAKE_SESSIONS_FROM=5`).
            let from =
                std::env::var("AKYBA_FAKE_SESSIONS_FROM").ok().and_then(|from| from.parse::<usize>().ok()).unwrap_or(0);
            let session = FAKE_SESSIONS[(index + from) % FAKE_SESSIONS.len()];
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| {
                    view.title = Some(format!("✳ {session}"));
                    view.set_reported(state);
                    view.progress = progress;
                    view.message = Some(message.to_owned());
                });
            }
            self.fake_conversation(tab, index, state, cx);
            // Not looked at yet, so the panes ring as they would.
            if matches!(state, AgentState::NeedsYou | AgentState::YourTurn) {
                self.unseen.insert(tab);
            }
        }
        cx.notify();
    }

    /// A spike's made-up session for a pane (`AKYBA_FAKE_CONVERSATION`), and what it asks.
    fn fake_conversation(&mut self, tab: TabId, index: usize, state: AgentState, cx: &mut Context<Self>) {
        // `AKYBA_FAKE_CONVERSATION=<transcript.jsonl>` gives each a made-up Claude session, for
        // conversation mode's pictures; one that needs you asks to run the tests.
        // Several, comma-separated, go to the panes in turn. `codex:<rollout>` makes one a Codex
        // session (its rollout under the Codex home, `rollout-<id>.jsonl`), `antigravity:<transcript>`
        // an Antigravity one. `AKYBA_FAKE_PROMPT` is typed into those that need you, to draw what
        // they ask (an agent's menu, say).
        if let Ok(transcripts) = std::env::var("AKYBA_FAKE_CONVERSATION") {
            let transcripts: Vec<&str> = transcripts.split(',').collect();
            let transcript = transcripts[index % transcripts.len()];
            if let Some(rollout) = transcript.strip_prefix("codex:") {
                let id = Path::new(rollout)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| stem.strip_prefix("rollout-"))
                    .unwrap_or(rollout)
                    .to_owned();
                self.sessions.insert(tab, (Agent::Codex, id));
            } else if let Some(path) = transcript.strip_prefix("antigravity:") {
                self.sessions.insert(tab, (Agent::Antigravity, format!("fake-{index}")));
                self.transcripts.insert(tab, PathBuf::from(path));
            } else {
                self.sessions.insert(tab, (Agent::Claude, format!("fake-{index}")));
                self.transcripts.insert(tab, PathBuf::from(transcript));
            }
            if state == AgentState::NeedsYou
                && let Ok(prompt) = std::env::var("AKYBA_FAKE_PROMPT")
                && let Some(view) = self.terminals.get(&tab)
            {
                view.update(cx, |view, _| view.write(format!("{prompt}\r").into_bytes()));
            }
            // `AKYBA_FAKE_ASKS=terminal`: it waits on something only its terminal shows.
            if state == AgentState::NeedsYou && std::env::var("AKYBA_FAKE_ASKS").as_deref() != Ok("terminal") {
                let detail = "pnpm test src/login".to_owned();
                self.waits.insert(tab, Waiting::Permission { tool: "Bash".to_owned(), detail });
            }
        }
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

    /// Files / Changes, at the top of the sidebar's folder: a right click on Files offers the
    /// repo's actions.
    fn render_sidebar_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = |label: &'static str, target: SidebarTab, cx: &mut Context<Self>| {
            chrome::tab(label, self.sidebar_tab == target).flex_1().px(len(space::SPACE_4)).child(label).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.sidebar_tab = target;
                    cx.notify();
                }),
            )
        };
        chrome::tab_row()
            .child(tab("Files", SidebarTab::Files, cx).on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.repo_menu_at = Some(event.position);
                    cx.notify();
                }),
            ))
            .child(tab("Changes", SidebarTab::Changes, cx))
            .into_any_element()
    }

    /// The sidebar's header: the folder it shows (the selected repo, or a ticket's worktree when
    /// following a pane in one), and the follow switch.
    fn render_sidebar_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let short = match home.as_deref().and_then(|home| self.root.strip_prefix(home).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => self.root.display().to_string(),
        };
        let name = self.root.file_name().map_or_else(|| "/".to_owned(), |name| name.to_string_lossy().into_owned());
        let branch = self.roots.get(&self.root).and_then(|views| views.branch.clone());
        let ports = self
            .ports
            .get(&self.root)
            .map(|port| format!("Dev server ports {port}–{}", port + akyba_core::ports::BLOCK - 1));
        // The branch alone under the name; where it is and its ports over the name, on a hover.
        let detail = branch.unwrap_or_default();
        let tip = [Some(short.clone()), ports].into_iter().flatten().collect::<Vec<_>>().join("\n");
        let follow = chrome::icon_button("follow-pane", if self.follow_pane { "locate-fixed" } else { "locate" }, true)
            .when(self.follow_pane, |button| button.bg(theme::fill_pressed()))
            .tooltip(chrome::tip("Follow the focused terminal: the sidebar shows the folder it works in"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.follow_pane = !this.follow_pane;
                this.sync_root(window, cx);
                cx.notify();
            }));
        // The database diagram, when this folder describes a database.
        let schema = self.roots.get(&self.root).is_some_and(|views| views.has_schema).then(|| {
            chrome::icon_button("show-schema", "database", true)
                .tooltip(chrome::tip("Database diagram: the tables and how they connect"))
                .on_click(cx.listener(|this, _, _, cx| this.show_schema(cx)))
        });
        // The dbt lineage graph, when this folder holds a dbt project.
        let lineage = self.roots.get(&self.root).is_some_and(|views| views.dbt_project.is_some()).then(|| {
            chrome::icon_button("show-lineage", "workflow", true)
                .tooltip(chrome::tip_for("dbt lineage: which models build on which", ShowLineage))
                .on_click(cx.listener(|this, _, _, cx| this.show_lineage(cx)))
        });
        chrome::sidebar_header(
            &name,
            &detail,
            Some(tip),
            div().flex().items_center().children(lineage).children(schema).child(follow).child(
                self.with_menu(
                    OpenMenu::Repo,
                    chrome::corner_button("repo-menu", "ellipsis", self.open_menu == Some(OpenMenu::Repo))
                        .tooltip(chrome::tip("This repository: worktrees, attempts, history"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::Repo, cx))),
                    cx,
                ),
            ),
        )
        .into_any_element()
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

    /// Opens the repo's actions at `position`, as a right click would, for spikes.
    pub fn open_repo_menu_at(&mut self, position: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        self.repo_menu_at = Some(position);
        cx.notify();
    }

    /// The repo's actions where a right click on its tab, or on Files, asked for them: its
    /// worktrees, attempts and history, and its database diagram and dbt lineage when it has them.
    fn render_repo_menu_at(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.repo_menu_at?;
        let items = self.menu_items(OpenMenu::Repo, cx);
        let this = cx.weak_entity();
        Some(menu::render_at(
            "repo-menu-at",
            items,
            position,
            |action, window, cx| window.dispatch_action(action, cx),
            move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.repo_menu_at = None;
                    cx.notify();
                });
            },
            cx,
        ))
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
            cx.background_spawn(async { crate::agent_choice::install_codex_profile() }).detach();
        }
        if self.settings.antigravity_simulator_tools != antigravity_tools {
            crate::agent_choice::set_antigravity_tools(self.settings.antigravity_simulator_tools, cx);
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

    /// Takes the bridge's calls as they come: agents' hooks, and their simulator tools' calls.
    fn listen(calls: async_channel::Receiver<HookCall>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(call) = calls.recv().await {
                let handled =
                    this.update(
                        cx,
                        |this, cx| {
                            if call.tool { this.handle_tool(call, cx) } else { this.handle_hook(call, cx) }
                        },
                    );
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// A call from an agent's simulator tools (Akyba's MCP server, `akyba-mcp`): the list of tools,
    /// or one used on the simulator the person chose for the agent's pane, off the main thread. A
    /// pane without one gets told where to choose it; nothing else is ever touched.
    fn handle_tool(&mut self, call: HookCall, cx: &mut Context<Self>) {
        use akyba_core::simulator as tools;
        let method = call.input.get("method").and_then(serde_json::Value::as_str).unwrap_or_default();
        if method == "tools/list" {
            return call.answer(&tools::tools());
        }
        let params = call.input.get("params").cloned().unwrap_or_default();
        let name = params.get("name").and_then(serde_json::Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({}));
        let tool = match tools::parse(name, &arguments) {
            Ok(tool) => tool,
            Err(why) => return call.answer(&tools::said(&why, true)),
        };
        let Some(tab) = call.pane.parse().ok().map(TabId) else {
            return call.answer(&tools::said("This session isn't in an Akyba pane.", true));
        };
        let Some((udid, _)) = self.simulators.get(&tab).cloned() else {
            return call.answer(&tools::said(
                "No simulator is chosen for this pane. Ask the person to choose one in the pane's ⋯ menu, under Simulator.",
                true,
            ));
        };
        if let Some((machine, _)) =
            crate::machines::simulators_there(cx).into_iter().find(|(_, simulator)| simulator.udid == udid)
        {
            return call.answer(&tools::said(
                &format!("This pane's simulator is on {machine}: only agents on {machine} can use it. Ask the person to choose one on this Mac."),
                true,
            ));
        }
        let folder = self.terminals.get(&tab).map_or_else(|| self.root.clone(), |view| view.read(cx).cwd.clone());
        *self.simulator_busy.entry(tab).or_default() += 1;
        cx.notify();
        let used = cx.background_spawn({
            let udid = udid.clone();
            async move { crate::simulator::use_tool(&udid, &tool, &folder) }
        });
        cx.spawn(async move |this, cx| {
            let (answer, mark) = used.await;
            call.answer(&answer);
            if let Some(mark) = mark {
                let _ = this.update(cx, |this, cx| this.simulator_marked(&udid, mark, cx));
            }
            // Blue a moment longer, so a quick tap is seen too.
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(count) = this.simulator_busy.get_mut(&tab) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        this.simulator_busy.remove(&tab);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Where an agent's finger went on `udid`, for whoever shows that simulator.
    fn simulator_marked(&mut self, udid: &str, mark: akyba_core::simulator::Mark, cx: &mut Context<Self>) {
        if let Some(view) = self.sidebar_simulator.view.clone().filter(|view| view.read(cx).udid() == Some(udid)) {
            view.update(cx, |view, cx| view.mark(mark, cx));
        }
        crate::phone::simulator_touched(udid, mark, cx);
    }

    /// Each chosen simulator's tab, for phones.
    pub fn simulator_tabs(&self) -> Vec<(String, TabId)> {
        self.simulators.iter().map(|(tab, (udid, _))| (udid.clone(), *tab)).collect()
    }

    /// Opens the Simulator menu of the pane in front: which simulator its agent may use.
    fn choose_simulator(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.layout.focused else { return };
        self.read_simulators(cx);
        self.open_menu = Some(OpenMenu::Simulator(cell));
        cx.notify();
    }

    /// Reads which simulators are booted, for the Simulator menu, off the main thread.
    fn read_simulators(&mut self, cx: &mut Context<Self>) {
        self.booted_simulators = None;
        // Linked Macs' come with their answers; the menu lists them as they're heard.
        crate::machines::ask_all_simulators(cx);
        let read = cx.background_spawn(async { crate::simulator::list() });
        cx.spawn(async move |this, cx| {
            let booted = read.await;
            let _ = this.update(cx, |this, cx| {
                this.booted_simulators = Some(booted);
                cx.notify();
            });
        })
        .detach();
    }

    /// Deletes the simulators Akyba made, as it quits; a crash leaves them to the next start.
    fn delete_made_simulators(&mut self) {
        for udid in self.made_simulators.drain() {
            crate::simulator::delete_owned(&udid);
        }
    }

    /// Makes a fresh simulator for `tab` and gives it to its agent once it has booted; it's deleted
    /// when the pane closes.
    fn new_simulator(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if !self.making_simulator.insert(tab) {
            return;
        }
        self.open_menu = None;
        let checkout = self.checkouts.get(&tab).map(|checkout| checkout.root.clone());
        let folder = checkout.unwrap_or_else(|| self.root.clone());
        let repo = git::main_worktree(&folder).unwrap_or(folder);
        let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let made = cx.background_spawn(async move { crate::simulator::create_fresh(&name) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making_simulator.remove(&tab);
                match made {
                    Ok((udid, name)) => {
                        this.made_simulators.insert(udid.clone());
                        if this.terminals.contains_key(&tab) {
                            this.set_simulator(tab, Some((udid, name)), cx);
                        } else {
                            // The pane closed while it booted.
                            this.made_simulators.remove(&udid);
                            cx.background_spawn(async move { crate::simulator::delete_owned(&udid) }).detach();
                        }
                    }
                    Err(why) => this.note(tab, &why, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Gives `tab`'s agent `chosen` (a UDID and name), taking it from any other tab, or none.
    fn set_simulator(&mut self, tab: TabId, chosen: Option<(String, String)>, cx: &mut Context<Self>) {
        // A simulator Akyba made for this pane, given up for another, is deleted.
        if let Some((held, _)) = self.simulators.get(&tab).cloned()
            && chosen.as_ref().map(|(udid, _)| udid) != Some(&held)
            && self.made_simulators.remove(&held)
        {
            cx.background_spawn(async move { crate::simulator::delete_owned(&held) }).detach();
        }
        if let Some((udid, name)) = chosen {
            self.simulators.retain(|_, (held, _)| *held != udid);
            self.simulators.insert(tab, (udid, name));
            // Chosen to be seen: it shows beside the pane.
            self.show_simulator_of(tab, cx);
        } else {
            self.simulators.remove(&tab);
            if self.sidebar_simulator.tab == Some(tab) {
                self.sidebar_simulator.view = None;
            }
        }
        self.open_menu = None;
        cx.notify();
    }

    /// Shows the pane in front's simulator in the right panel, or brings back the one put away when
    /// that pane has none.
    /// The simulator the right panel shows, when it shows one with a screen: what the simulator's
    /// controls and their shortcuts act on.
    fn shown_simulator(&self, cx: &gpui_kit::App) -> Option<Entity<crate::simulator_view::SimulatorView>> {
        let shown = &self.sidebar_simulator;
        let view = shown.view.clone().filter(|_| !shown.hidden && self.on_simulator_tab())?;
        view.read(cx).has_screen().then_some(view)
    }

    /// Does `act` on the simulator shown, when there is one.
    fn on_simulator(
        &mut self,
        cx: &mut Context<Self>,
        act: fn(&mut crate::simulator_view::SimulatorView, &mut Context<crate::simulator_view::SimulatorView>),
    ) {
        if let Some(view) = self.shown_simulator(cx) {
            view.update(cx, act);
        }
    }

    fn show_simulator(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.focused_tab().filter(|tab| self.simulators.contains_key(tab)) {
            self.show_simulator_of(tab, cx);
        } else if !self.simulators.is_empty() {
            self.open_simulator_tab(cx);
        }
    }

    /// Shows `tab`'s simulator in the right panel's Simulator tab, pinned or not: asked for, it's what
    /// the person wants to see.
    fn show_simulator_of(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.open_simulator_tab(cx);
        self.sidebar_simulator.tab = Some(tab);
        self.load_sidebar_simulator(cx);
        cx.notify();
    }

    /// Follows focus: the sidebar switches to the focused pane's simulator when it has one and the
    /// shown one isn't pinned. A pane without one leaves the shown one in place.
    fn follow_simulator(&mut self, cx: &mut Context<Self>) {
        let shown = &self.sidebar_simulator;
        if shown.pinned || shown.hidden {
            return;
        }
        if let Some(tab) = self.focused_tab().filter(|tab| self.simulators.contains_key(tab))
            && shown.tab != Some(tab)
        {
            self.sidebar_simulator.tab = Some(tab);
        }
        self.load_sidebar_simulator(cx);
    }

    /// Reads the shown pane's simulator (its name, iOS and screen size) and puts it in the view, unless
    /// the view already shows it or it's being read.
    fn load_sidebar_simulator(&mut self, cx: &mut Context<Self>) {
        let Some(udid) =
            self.sidebar_simulator.tab.and_then(|tab| self.simulators.get(&tab)).map(|(udid, _)| udid.clone())
        else {
            return;
        };
        let showing = self.sidebar_simulator.view.as_ref().and_then(|view| view.read(cx).udid().map(str::to_owned));
        if showing.as_deref() == Some(udid.as_str()) || self.sidebar_simulator.reading.as_deref() == Some(udid.as_str())
        {
            return;
        }
        // A linked Mac's is known from what it last said; no need to read this Mac's.
        if let Some((_, simulator)) =
            crate::machines::simulators_there(cx).into_iter().find(|(_, simulator)| simulator.udid == udid)
        {
            self.put_sidebar_simulator(Some(simulator), cx);
            return;
        }
        self.sidebar_simulator.reading = Some(udid.clone());
        let read = cx.background_spawn(async move {
            crate::simulator::list().into_iter().find(|simulator| simulator.udid == udid)
        });
        cx.spawn(async move |this, cx| {
            let simulator = read.await;
            let _ = this.update(cx, |this, cx| {
                this.sidebar_simulator.reading = None;
                this.put_sidebar_simulator(simulator, cx);
            });
        })
        .detach();
    }

    /// Shows `simulator` in the right panel's view, made when there's none yet.
    fn put_sidebar_simulator(&mut self, simulator: Option<Simulator>, cx: &mut Context<Self>) {
        if let Some(view) = self.sidebar_simulator.view.clone() {
            view.update(cx, |view, cx| view.show(simulator, cx));
        } else {
            let view = cx.new(|cx| crate::simulator_view::SimulatorView::new(simulator, cx));
            self.sidebar_simulator.view = Some(view);
        }
        cx.notify();
    }

    /// Opens the right panel on its Simulator tab, the simulator back in view; a maximised pane would
    /// cover the panel, so it's restored.
    fn open_simulator_tab(&mut self, cx: &mut Context<Self>) {
        self.sidebar_simulator.hidden = false;
        self.layout.maximized = None;
        self.panels.tickets = true;
        self.remember_panels(cx);
        self.choose_right_tab(true, cx);
    }

    /// Picks the right panel's tab, remembered for next time.
    pub fn choose_right_tab(&mut self, simulator: bool, cx: &mut Context<Self>) {
        if self.settings.simulator_tab != simulator {
            self.change_settings(|settings| settings.simulator_tab = simulator, cx);
        }
        if let Some(tickets) = &self.tickets_view {
            tickets.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Whether the right panel has a Simulator tab: a simulator is chosen for some pane and not put
    /// away.
    pub fn simulator_tab_applies(&self) -> bool {
        !self.simulators.is_empty() && !self.sidebar_simulator.hidden
    }

    /// Whether the right panel has its tickets: a tracker is connected, or there's nothing else to
    /// show (it then says how to connect one).
    fn tickets_tab_apply(&self) -> bool {
        self.tracker.connected() || !self.simulator_tab_applies()
    }

    /// Whether the right panel is on its Simulator tab: the one remembered when both apply.
    pub fn on_simulator_tab(&self) -> bool {
        self.simulator_tab_applies() && (self.settings.simulator_tab || !self.tickets_tab_apply())
    }

    /// The right panel's two tabs, Your issues and Simulator, when both apply.
    pub fn render_right_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !(self.simulator_tab_applies() && self.tickets_tab_apply()) {
            return None;
        }
        let on_simulator = self.on_simulator_tab();
        let tab = |label: &'static str, simulator: bool, cx: &mut Context<Self>| {
            // As the sidebar's Files | Changes: equal halves of the row, labels centred.
            chrome::tab(label, on_simulator == simulator)
                .flex_1()
                .px(len(space::SPACE_4))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_right_tab(simulator, cx)))
        };
        Some(
            // As far under the card's 1pt edge as the sidebar's row stands under its 1pt section
            // line: the card's padding counts its edge, the sidebar's gap doesn't.
            chrome::tab_row()
                .w_full()
                .mt(px(1.)) // off-scale: the 1pt card edge the sidebar's section line matches
                .child(tab("Your issues", false, cx))
                .child(tab("Simulator", true, cx))
                .into_any_element(),
        )
    }

    /// The right panel: the tickets, or the simulator on its tab, measured as it's drawn for the
    /// simulator's screen.
    fn render_right_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content = if self.on_simulator_tab() {
            self.render_simulator_card(window, cx)?
        } else {
            self.tickets_view.clone()?.into_any_element()
        };
        Some(content)
    }

    /// The right panel's top: its two tabs when both apply, nothing else on their row; else, for the
    /// tickets alone, their title.
    pub fn render_right_head(&self, title: Option<&'static str>, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.render_right_tabs(cx).or_else(|| {
            title.map(|title| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(len(chrome::CONTROL_HEIGHT))
                    .pl(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .child(title)
                    .into_any_element()
            })
        })
    }

    /// The Simulator tab: the tabs when the tickets have one too, a row with the simulator's name and
    /// the pane it belongs to as a tag (its iOS in a tooltip), Home, the pin and ×, then the screen
    /// centred in the room under it at the phone's proportions, as large as fits.
    /// What the Simulator tab tags its simulator with: the linked Mac it's on, else the pane it's for.
    fn simulator_tag(
        &self,
        tab: TabId,
        view: &Entity<crate::simulator_view::SimulatorView>,
        cx: &mut Context<Self>,
    ) -> String {
        let machine = view.read(cx).simulator().and_then(|simulator| simulator.machine);
        match machine.and_then(|key| crate::machines::name_of(key, cx)) {
            Some(machine) => machine,
            None => self.tab_name(tab, cx),
        }
    }

    /// Under the simulator's screen, its buttons in one track, as on the phone: Home, Lock, a
    /// screenshot and typing, each with its words when the panel has room for all of them, else its
    /// icon alone (its tooltip says it then). They wait for the screen.
    fn render_simulator_controls(
        view: &Entity<crate::simulator_view::SimulatorView>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const BUTTONS: [(&str, &str, &str); 4] = [
            ("simulator-home", "house", "Home"),
            ("simulator-lock", "lock", "Lock"),
            ("simulator-screenshot", "camera", "Screenshot"),
            ("simulator-type", "keyboard", "Type"),
        ];
        let (enabled, typing, room) = {
            let read = view.read(cx);
            (read.has_screen(), read.is_typing(window), read.room())
        };
        // The track's own padding and its edge's from the card's.
        let needed: Pixels = BUTTONS.iter().map(|(_, _, words)| chrome::track_button_width(words, cx)).sum::<Pixels>()
            + px(space::SPACE_1 * 4.);
        let words = room.is_none_or(|room| room >= needed);
        let button = |(id, name, label): (&'static str, &'static str, &'static str), pressed: bool| {
            chrome::track_button(id, name, words.then_some(label), pressed, enabled).flex_grow(1.)
        };
        let (home, lock, shot) = (view.clone(), view.clone(), view.clone());
        let typed = view.clone();
        chrome::track()
            .mx(len(space::SPACE_1))
            .child(button(BUTTONS[0], false).tooltip(chrome::tip_for("Home", SimulatorHome)).when(enabled, |button| {
                button.on_click(move |_, _, cx| home.update(cx, crate::simulator_view::SimulatorView::home))
            }))
            .child(
                button(BUTTONS[1], false).tooltip(chrome::tip_for("Lock or wake", SimulatorLock)).when(
                    enabled,
                    |button| {
                        button.on_click(move |_, _, cx| lock.update(cx, crate::simulator_view::SimulatorView::lock))
                    },
                ),
            )
            .child(
                button(BUTTONS[2], false)
                    .tooltip(chrome::tip_for("Screenshot to Downloads and the clipboard", SimulatorScreenshot))
                    .when(enabled, |button| {
                        button
                            .on_click(move |_, _, cx| shot.update(cx, crate::simulator_view::SimulatorView::screenshot))
                    }),
            )
            .child(
                button(BUTTONS[3], typing)
                    .tooltip(chrome::tip("Type into the app: your keys go to the simulator"))
                    .when(enabled, |button| {
                        button.on_click(move |_, window, cx| typed.update(cx, |view, cx| view.type_into(window, cx)))
                    }),
            )
    }

    /// Where the screenshot went, for a while, and the way to it.
    fn render_screenshot_notice(path: std::path::PathBuf) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(len(chrome::CONTROL_HEIGHT))
            .pl(len(space::SPACE_2))
            .pr(len(space::SPACE_1))
            .text_scale(text::LABEL)
            .text_color(theme::color(color::INK))
            .child(chrome::icon("check", icon::SM, theme::color(color::GREEN)))
            .child(div().flex_1().min_w_0().truncate().child("Saved to Downloads"))
            .child(chrome::quiet_button("simulator-shot-finder", "Show in Finder").on_click(move |_, _, _| {
                let _ = std::process::Command::new("open").arg("-R").arg(&path).spawn();
            }))
    }

    fn render_simulator_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = &self.sidebar_simulator;
        let tab = shown.tab?;
        let view = shown.view.clone()?;
        let (name, runtime, said) = {
            let read = view.read(cx);
            let simulator = read.simulator()?;
            (simulator.name.clone(), simulator.runtime.clone(), read.said().map(str::to_owned))
        };
        let tag = self.simulator_tag(tab, &view, cx);
        let pinned = shown.pinned;
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(chrome::CONTROL_HEIGHT))
            .pl(len(space::SPACE_2))
            .child(
                div()
                    .id("simulator-name")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .text_color(theme::color(color::INK))
                    // The device's name whole; the pane's tag is what's cut when the panel is narrow.
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(len(space::SPACE_2))
                            .min_w_0()
                            .child(div().flex_none().child(name))
                            .child(chrome::tag(tag).flex_shrink(1.).min_w_0().truncate()),
                    )
                    .tooltip(crate::chrome::tip_saying(runtime)),
            )
            .child(
                chrome::icon_button("simulator-pin", "pin", true)
                    .when(pinned, |button| button.bg(theme::fill_pressed()))
                    .tooltip(chrome::tip(if pinned { "Follow the focused agent" } else { "Keep this simulator" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_simulator.pinned = !this.sidebar_simulator.pinned;
                        cx.notify();
                    })),
            )
            .child(
                chrome::corner_button("simulator-hide", "x", false)
                    .tooltip(chrome::tip_for("Close the simulator view (it keeps running)", ShowSimulator))
                    .on_click(cx.listener(|this, _, _, cx| this.close_simulator_tab(cx))),
            );
        let saved = view.read(cx).saved().map(std::path::Path::to_path_buf);
        let shape = view.read(cx).simulator().map(|simulator| (simulator.width, simulator.height));
        let controls = Self::render_simulator_controls(&view, window, cx);
        // The screen as tall as its width asks, with the room the view keeps round it, shrinking when
        // the panel is shorter; the screen and its controls stay together, centred in what's left.
        let around = f64::from(2. * (space::SPACE_1 + 1.));
        let ratio = shape.map_or(1., |(width, height)| to_f32((width + around) / (height + around).max(1.)));
        let body = div().w_full().aspect_ratio(ratio).flex_shrink(1.).min_h_0().child(view);
        let stage = div()
            .flex()
            .flex_col()
            .justify_center()
            .flex_1()
            .min_h_0()
            .gap(len(space::SPACE_1))
            .child(body)
            .children(saved.map(Self::render_screenshot_notice))
            .child(controls);
        let card = chrome::panel()
            .pb(len(space::SPACE_1))
            .gap(len(space::SPACE_1))
            .children(self.render_right_head(None, cx))
            .child(row)
            .children(said.map(|said| chrome::problem(said).px(len(space::SPACE_2)).text_scale(text::META)))
            .child(stage);
        Some(card.into_any_element())
    }

    /// × on the Simulator tab: the view closes (the simulator keeps running), back to the tickets, or
    /// the panel closes when they have no tab.
    fn close_simulator_tab(&mut self, cx: &mut Context<Self>) {
        self.sidebar_simulator.hidden = true;
        if !self.tracker.connected() {
            self.panels.tickets = false;
            self.remember_panels(cx);
        }
        self.choose_right_tab(false, cx);
    }

    /// For a spike: draws marks (`tap:x,y;swipe:x,y,x2,y2`) on the simulator shown, as an
    /// agent's touches would.
    pub fn spike_marks(&mut self, marks: &str, cx: &mut Context<Self>) {
        use akyba_core::simulator::Mark;
        let Some(udid) = self.sidebar_simulator.view.as_ref().and_then(|view| view.read(cx).udid().map(str::to_owned))
        else {
            return;
        };
        for mark in marks.split(';') {
            let (kind, numbers) = mark.split_once(':').unwrap_or_default();
            let n: Vec<f64> = numbers.split(',').filter_map(|number| number.trim().parse().ok()).collect();
            let mark = match (kind, n.as_slice()) {
                ("tap", [x, y]) => Mark::Tap { x: *x, y: *y },
                ("swipe", [x, y, x2, y2]) => Mark::Swipe { x: *x, y: *y, x2: *x2, y2: *y2 },
                _ => continue,
            };
            self.simulator_marked(&udid, mark, cx);
        }
    }

    /// For a spike: makes a fresh simulator for the pane in front, as New simulator would.
    pub fn spike_new_simulator(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.focused_tab() {
            self.new_simulator(tab, cx);
        }
    }

    /// For a spike: gives the pane in front the booted simulator `udid`, once it's read, when it
    /// has none.
    pub fn spike_simulator(&mut self, udids: &str, cx: &mut Context<Self>) {
        let tabs: Vec<TabId> = self.layout.tabs().filter(|tab| !self.simulators.contains_key(tab)).collect();
        let free: Vec<String> = udids
            .split(',')
            .filter(|udid| !self.simulators.values().any(|(held, _)| held == udid))
            .map(str::to_owned)
            .collect();
        if tabs.is_empty() || free.is_empty() {
            return;
        }
        let read = cx.background_spawn(async { crate::simulator::list() });
        let there: Vec<Simulator> =
            crate::machines::simulators_there(cx).into_iter().map(|(_, simulator)| simulator).collect();
        cx.spawn(async move |this, cx| {
            let mut found = read.await;
            found.extend(there);
            let _ = this.update(cx, |this, cx| {
                for (tab, udid) in tabs.into_iter().zip(free) {
                    if let Some(simulator) = found.iter().find(|simulator| simulator.udid == udid) {
                        this.set_simulator(tab, Some((simulator.udid.clone(), simulator.name.clone())), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// For a spike: pins the simulator shown, or closes its view.
    pub fn spike_sidebar_simulator(&mut self, pinned: bool, hidden: bool, cx: &mut Context<Self>) {
        self.sidebar_simulator.pinned = pinned;
        self.sidebar_simulator.hidden = hidden;
        cx.notify();
    }

    /// The pane's simulator, when one is chosen: its name, blue while the agent uses it. A click
    /// opens the Simulator menu.
    fn render_simulator_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let making = self.making_simulator.contains(&cell.active).then(|| "Making a simulator…".to_owned());
        let name = self.simulators.get(&cell.active).map(|(_, name)| name.clone()).or(making)?;
        let which = OpenMenu::Simulator(cell.id);
        let busy = self.simulator_busy.contains_key(&cell.active) || self.making_simulator.contains(&cell.active);
        let tint = if busy { color::BLUE } else { color::INK_MUTED };
        Some(
            div()
                .id(("simulator-chip", cell.id.key()))
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_1))
                .h(len(TAB_HEIGHT))
                .px(len(space::SPACE_2))
                .rounded(theme::corner(radius::RADIUS_SM))
                .cursor_pointer()
                .text_scale(text::META)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if busy { theme::word(color::BLUE) } else { theme::color(color::INK_MUTED) })
                .hover(|s| s.bg(theme::fill_hover()))
                .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
                .child(chrome::icon("smartphone", icon::SM, theme::color(tint)))
                .child(name)
                .tooltip(chrome::tip_for("The simulator this pane's agent can use", ChooseSimulator))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.open_menu != Some(which) {
                        this.read_simulators(cx);
                    }
                    this.toggle_menu(which, cx);
                }))
                .into_any_element(),
        )
    }

    /// The Simulator menu's lines: the booted simulators, the one chosen ticked, and none.
    fn simulator_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let chosen = self.simulators.get(&tab).map(|(udid, _)| udid.clone());
        let tick = || chrome::icon("circle-check", icon::SM, theme::color(color::BLUE));
        let mut facts = Vec::new();
        // This Mac's, then each linked Mac's with its name.
        let there = crate::machines::simulators_there(cx);
        let listed: Option<Vec<(Option<String>, Simulator)>> = self.booted_simulators.as_ref().map(|booted| {
            let here = booted.iter().map(|simulator| (None, simulator.clone()));
            here.chain(there.into_iter().map(|(machine, simulator)| (Some(machine), simulator))).collect()
        });
        match &listed {
            None => facts.push(menu::Fact::new(faint("smartphone"), "Looking for simulators…")),
            Some(booted) if booted.is_empty() => facts.push(
                menu::Fact::new(faint("smartphone"), "No simulator is running")
                    .detail("Start one in Xcode or Simulator, then choose it here"),
            ),
            Some(booted) => {
                for (machine, simulator) in booted {
                    let on = chosen.as_deref() == Some(simulator.udid.as_str());
                    let elsewhere = !on && self.simulators.values().any(|(udid, _)| *udid == simulator.udid);
                    let mut detail = simulator.runtime.clone();
                    if let Some(machine) = machine {
                        detail = format!("{detail} · {machine}");
                    }
                    if elsewhere {
                        detail = format!("{detail} · another pane's");
                    }
                    let mark = if on { tick().into_any_element() } else { faint("smartphone").into_any_element() };
                    let (workspace, picked) = (cx.weak_entity(), (simulator.udid.clone(), simulator.name.clone()));
                    facts.push(menu::Fact::new(mark, simulator.name.clone()).detail(detail).act(move |_, cx| {
                        let _ = workspace.update(cx, |this, cx| this.set_simulator(tab, Some(picked.clone()), cx));
                    }));
                }
            }
        }
        // A crossed square, the size the tick and the phone read at (a bare × reads smaller).
        let workspace = cx.weak_entity();
        let making = self.making_simulator.contains(&tab);
        facts.push(
            menu::Fact::new(faint("square-plus"), if making { "Making a simulator…" } else { "New simulator" })
                .detail("A fresh iPhone, deleted when the pane closes")
                .act(move |_, cx| {
                    let _ = workspace.update(cx, |this, cx| this.new_simulator(tab, cx));
                }),
        );
        let mark = if chosen.is_none() { tick().into_any_element() } else { faint("circle-x").into_any_element() };
        let workspace = cx.weak_entity();
        facts.push(menu::Fact::new(mark, "None").detail("The agent can't touch a simulator").act(move |_, cx| {
            let _ = workspace.update(cx, |this, cx| this.set_simulator(tab, None, cx));
        }));
        facts
    }

    /// A hook from an agent's session in one of the panes: Claude Code's, or the end of a Codex turn
    /// (its `notify`), read as Claude Code's `Stop`.
    fn handle_hook(&mut self, mut call: HookCall, cx: &mut Context<Self>) {
        if Agent::of_program(&call.agent) == Some(Agent::Codex) {
            match akyba_core::agents::codex_turn_as_hook(&call.input) {
                Some(input) => call.input = input,
                None => return call.done(),
            }
        }
        if Agent::of_program(&call.agent) == Some(Agent::Antigravity) {
            let field = |name: &str| call.input.get(name).and_then(serde_json::Value::as_str).unwrap_or_default();
            let (conversation, folder) = (field("conversation_id").to_owned(), field("cwd").to_owned());
            if !conversation.is_empty() && !folder.is_empty() {
                // Off the main thread: a small file, but a file.
                cx.background_spawn(async move {
                    crate::sessions_view::remember_antigravity_folder(&conversation, Path::new(&folder));
                })
                .detach();
            }
            let home = Agent::Antigravity.home();
            match akyba_core::agents::antigravity_state_as_hook(&call.input, home.as_deref()) {
                Some(input) => call.input = input,
                None => return call.done(),
            }
        }
        let Some(tab) = call.pane.parse().ok().map(TabId) else { return call.done() };
        let Some(view) = self.terminals.get(&tab).cloned() else { return call.done() };
        let session_before = self.sessions.get(&tab).cloned();
        match (call.event(), call.field("session_id")) {
            ("SessionEnd", _) => {
                self.sessions.remove(&tab);
            }
            (_, Some(session)) => {
                self.sessions
                    .insert(tab, (Agent::of_program(&call.agent).unwrap_or(Agent::Claude), session.to_owned()));
                if let Some((routine, due, tied, _)) = self.routine_tabs.get_mut(&tab)
                    && !*tied
                {
                    *tied = true;
                    crate::routines_view::tie_session(routine.clone(), *due, session.to_owned(), cx);
                }
            }
            _ => {}
        }
        if self.sessions.get(&tab) != session_before.as_ref() {
            self.save_session(cx);
            self.remember_session_account(tab, cx);
        }
        if matches!(call.event(), "SessionStart" | "TaskCreated" | "TaskCompleted" | "TeammateIdle") {
            self.refresh_teams(cx);
        }
        match waiting::from_hook(call.event(), &call.input) {
            Some(Some(waiting)) => {
                let blocked = view.read(cx).state == AgentState::NeedsYou;
                if waiting::replaces(self.waits.get(&tab), &waiting, blocked) {
                    self.waits.insert(tab, waiting);
                }
            }
            Some(None) => {
                self.waits.remove(&tab);
            }
            None => {}
        }
        if let Some(path) = call.field("transcript_path").filter(|path| !path.is_empty()) {
            self.transcripts.insert(tab, PathBuf::from(path));
        }
        if call.event() == "Stop" {
            // A turn used some of the plan.
            crate::usage::refresh(false, cx);
            self.refresh_spent(cx);
        }
        log_hook(&call);
        let state = match call.event() {
            "UserPromptSubmit" | "PostToolUse" => Some(AgentState::Working),
            // Antigravity's session before its first turn (Claude Code says so itself).
            "SessionStart" => Some(AgentState::Idle),
            "PermissionRequest" => Some(AgentState::NeedsYou),
            "Stop" => Some(AgentState::YourTurn),
            "StopFailure" => Some(AgentState::Error),
            "SessionEnd" => Some(AgentState::Shell),
            "Notification" if call.field("notification_type") == Some("idle_prompt") => Some(AgentState::YourTurn),
            _ => None,
        };
        if let Some(state) = state {
            view.update(cx, |view, cx| view.hook_state(state, cx));
        }
        self.hook_of_limit(tab, &call, cx);
        if call.event() == "CwdChanged"
            && let Some(cwd) = call.field("new_cwd").map(PathBuf::from)
        {
            view.update(cx, |view, _| view.cwd = cwd);
        }
        if call.event() == "UserPromptSubmit" && self.settings.rename_sessions_from_commands {
            let current = call.field("session_title");
            if let Some(name) = rename_for_prompt(
                call.field("prompt").unwrap_or_default(),
                current,
                self.session_names.get(&tab).map(String::as_str),
            ) {
                self.session_names.insert(tab, name.clone());
                return call.answer(&serde_json::json!({
                    "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "sessionTitle": name }
                }));
            }
        }
        call.done();
    }

    /// Starts a shell, in the focused terminal's folder or the project's, and places its tab.
    pub fn open_terminal(
        &mut self,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        // In the focused pane's folder when it's in the repo the sidebar shows, else at that repo's top.
        let pane_folder = self
            .layout
            .focused_tab()
            .and_then(|focused| self.terminals.get(&focused))
            .map(|view| view.read(cx).cwd.clone());
        let cwd = pane_folder.filter(|folder| folder.starts_with(&self.root)).unwrap_or_else(|| self.root.clone());
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        match placement {
            Placement::New => self.layout.add_tab(tab, None),
            Placement::Right => self.layout.split_right(tab, None),
            Placement::Down => self.layout.split_down(tab, None),
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Starts a shell in `cwd` in a new tab that is not in the grid yet.
    fn spawn_terminal(&mut self, cwd: &Path, window: &mut Window, cx: &mut Context<Self>) -> Option<TabId> {
        self.next_tab += 1;
        let tab = TabId(self.next_tab);
        let opening = self.opening_for.take();
        let mut env: Vec<(String, String)> = vec![
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "Akyba".into()),
            // Programs don't know Akyba by name; this tells them it can open links they mark
            // (OSC 8), so Claude Code's links work even where the text wraps or hides the address.
            ("FORCE_HYPERLINK".into(), "1".into()),
            ("AKYBA_PANE_ID".into(), tab.0.to_string()),
            // The oldest way to tell programs whether the background is light or dark ("text;
            // background" as ANSI colours); they ask the terminal itself for anything newer.
            ("COLORFGBG".into(), if akyba_terminal::palette::is_dark() { "15;0" } else { "0;15" }.into()),
        ];
        // The checkout's own block of ports, the same in every terminal of it and across restarts.
        let checkout = git::toplevel(cwd).unwrap_or_else(|| cwd.to_owned());
        if let Some(port) = settings::data_dir().and_then(|dir| ports::block_for(&dir.join("ports.json"), &checkout)) {
            env.push(("AKYBA_PORT".into(), port.to_string()));
            // Its name before Akyba, for repositories that already read it.
            env.push(("SATURN_PORT".into(), port.to_string()));
            self.ports.insert(checkout, port);
        }
        // A pane opened for an agent on an added account has the account's folder in its shell's
        // environment, so the agent finds its login there without anything typed.
        if let Some((agent, account)) = opening {
            // An account removed since (an automation's, a restored pane's) starts on the default.
            let known = |id: &String| crate::accounts::of(agent, &self.settings).iter().any(|choice| &choice.id == id);
            let account = account.filter(known).unwrap_or_else(|| self.next_account(agent));
            if let (Some(folder), Some(variable)) =
                (crate::accounts::folder(agent, &account, &self.settings), akyba_core::accounts::variable(agent))
            {
                env.push((variable.into(), folder.display().to_string()));
            }
            self.pane_accounts.insert(tab, (agent, account));
        }
        // Claude sessions in this pane load the Akyba plugin and report to this window only.
        if let (Some(bridge), Some(plugin)) = (&self.bridge, plugin_dir()) {
            env.push(("AKYBA_SOCKET".into(), bridge.path().display().to_string()));
            let plugin = plugin.display().to_string();
            let dirs =
                std::env::var("CLAUDE_CODE_PLUGIN_DIRS").map_or(plugin.clone(), |dirs| format!("{dirs}:{plugin}"));
            env.push(("CLAUDE_CODE_PLUGIN_DIRS".into(), dirs));
        }
        // The plugin's simulator tools start Akyba's MCP server from here (plugin/bin/simulator).
        if let Some(mcp) = crate::simulator::mcp_path() {
            env.push(("AKYBA_MCP".into(), mcp.display().to_string()));
        }
        let env: Vec<(&str, &str)> = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        let (terminal, output) = match TerminalView::spawn(cwd, &env) {
            Ok(started) => started,
            Err(error) => {
                eprintln!("akyba: could not start a shell in {}: {error:#}", cwd.display());
                return None;
            }
        };
        let view = cx.new(|cx| TerminalView::new(terminal, output, cwd, cx));
        cx.subscribe_in(&view, window, move |this, _view, event, window, cx| {
            this.terminal_event(tab, event, window, cx);
        })
        .detach();
        self.terminals.insert(tab, view);
        self.refresh_checkouts(cx);
        Some(tab)
    }

    /// Opens the grid as it was: each tab in its folder, with its name, and a Claude session's
    /// agent's session resumed where one was running. False when nothing was saved.
    pub fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(saved) = session::load(&self.project) else { return false };
        for project in &saved.projects {
            if project.is_dir() && !self.projects.contains(project) {
                self.projects.push(project.clone());
                let views = Self::root_views(project, window, cx);
                self.roots.insert(project.clone(), views);
            }
        }
        let home = self.project.clone();
        let tabs = self.restore_tabs(&saved.tabs, &home, window, cx);
        let mut restored = !tabs.is_empty();
        if restored {
            self.layout = Layout::from_shape(&saved.shape, &tabs);
        }
        // The groups made here, of the repos still here.
        for group in &saved.groups {
            if self.projects.contains(&group.repo) && !self.groups.iter().any(|known| known.key == group.key) {
                self.groups.push(Group { key: group.key.clone(), repo: group.repo.clone(), name: group.name.clone() });
            }
        }
        for page in &saved.pages {
            // A repo's grid, or one of its groups'.
            if !self.projects.contains(&page.project) && !self.groups.iter().any(|known| known.key == page.project) {
                continue;
            }
            let tabs = self.restore_tabs(&page.tabs, &page.project, window, cx);
            if !tabs.is_empty() {
                restored = true;
                self.pages.insert(page.project.clone(), Layout::from_shape(&page.shape, &tabs));
            }
        }
        if !restored {
            return false;
        }
        if let Some(shown) = saved
            .shown
            .filter(|shown| self.projects.contains(shown) || self.groups.iter().any(|known| known.key == *shown))
        {
            self.show_group(shown, window, cx);
        }
        self.after_layout_change(window, cx);
        true
    }

    /// Starts a grid's saved tabs again, each in its folder (or `fallback`, when that's gone).
    fn restore_tabs(
        &mut self,
        saved: &[SavedTab],
        fallback: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<TabId> {
        let mut tabs = Vec::new();
        for saved_tab in saved {
            let cwd = if saved_tab.cwd.is_dir() { saved_tab.cwd.clone() } else { fallback.to_owned() };
            // A session to resume resumes on the account it ran on.
            let agent = saved_tab.agent.unwrap_or(Agent::Claude);
            if saved_tab.session.is_some() {
                let account = saved_tab.account.clone().unwrap_or_else(|| akyba_core::accounts::MAIN.to_owned());
                self.opening_for = Some((agent, Some(account)));
            }
            let Some(tab) = self.spawn_terminal(&cwd, window, cx) else { continue };
            if let Some(name) = &saved_tab.name {
                self.names.insert(tab, name.clone());
            }
            // The session stays the tab's until another starts there, so a tab not resumed this
            // time still offers it after the next start.
            if let Some(id) = saved_tab.session.clone() {
                self.sessions.insert(tab, (agent, id));
            }
            // The agent picks up where it was, as the person left it, with their own command.
            if let Some(command) = saved_tab.session.as_deref().and_then(|id| session::resume_command(agent, id)) {
                self.type_into(tab, &command, cx);
            }
            tabs.push(tab);
        }
        tabs
    }

    /// Remembers every repo's grid for the next start, and which one showed.
    fn save_session(&self, cx: &gpui_kit::App) {
        let home = &self.projects[0];
        let empty = Layout::default();
        let home_grid = if self.page == *home { &self.layout } else { self.pages.get(home).unwrap_or(&empty) };
        // Every other group's grid, the other repos' Ungrouped included.
        let pages: Vec<SavedPage> = self
            .group_grids()
            .into_iter()
            .filter(|(group, grid)| group != home && !grid.is_empty())
            .map(|(group, grid)| SavedPage {
                shape: grid.shape(),
                tabs: self.saved_tabs(grid, &self.repo_of_group(&group), cx),
                project: group,
            })
            .collect();
        let groups: Vec<SavedGroup> = self
            .groups
            .iter()
            .map(|group| SavedGroup { key: group.key.clone(), repo: group.repo.clone(), name: group.name.clone() })
            .collect();
        let grid = (!home_grid.is_empty() || !pages.is_empty() || !groups.is_empty()).then(|| SavedGrid {
            projects: self.projects[1..].to_vec(),
            shape: home_grid.shape(),
            tabs: self.saved_tabs(home_grid, home, cx),
            pages,
            shown: (self.page != *home).then(|| self.page.clone()),
            groups,
        });
        session::save(home, grid);
    }

    fn saved_tabs(&self, grid: &Layout, project: &Path, cx: &gpui_kit::App) -> Vec<SavedTab> {
        grid.tabs()
            .map(|tab| SavedTab {
                cwd: self.terminals.get(&tab).map_or_else(|| project.to_owned(), |view| view.read(cx).cwd.clone()),
                name: self.names.get(&tab).cloned(),
                session: self.sessions.get(&tab).map(|(_, id)| id.clone()),
                agent: self.sessions.get(&tab).map(|(agent, _)| *agent),
                account: self.accounts.get(&tab).cloned(),
            })
            .collect()
    }

    pub fn terminal(&self, tab: TabId) -> Option<&Entity<TerminalView>> {
        self.terminals.get(&tab)
    }

    /// Whether the keyboard is in `tab`'s terminal, in the window in front: the pane in front of a
    /// repo out of sight, or one left while you read a file, isn't looked at.
    fn is_looking_at(&self, tab: TabId, window: &Window, cx: &gpui_kit::App) -> bool {
        (window.is_window_active() || crate::spike::in_front())
            && self.layout.focused_tab() == Some(tab)
            && (self.terminals.get(&tab).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx))
                || self.conversations.get(&tab).is_some_and(|view| view.read(cx).holds_focus(window, cx)))
    }

    fn terminal_event(&mut self, tab: TabId, event: &TerminalViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TerminalViewEvent::Exited => self.forget(tab, window, cx),
            TerminalViewEvent::StateChanged => {
                if self.heard_of_limit(tab, cx) {
                    return cx.notify();
                }
                // A turn that ends in the pane you're looking at (Akyba in front, the pane focused)
                // is seen as it ends: grey at once. Seeing it says so again, as idle.
                if self.tab_state(tab, cx) == AgentState::YourTurn
                    && self.is_looking_at(tab, window, cx)
                    && let Some(view) = self.terminals.get(&tab)
                {
                    view.update(cx, akyba_terminal::view::TerminalView::look);
                    return;
                }
                let shown = self.terminals.get(&tab).map(|view| view.read(cx).state);
                let asks = shown.is_some_and(AgentState::asks_for_you);
                // Once per change: Claude repeats its report while it waits, and a notification
                // posted again pops back in, so banners would jump with every report.
                let fresh = shown.is_some_and(|state| self.called.entry(tab).or_default().heard(state));
                if fresh && !window.is_window_active() && self.settings.notifications {
                    self.notify_about(tab, cx);
                }
                // The sound chosen in Settings → General, when an agent starts waiting for you.
                if fresh
                    && self.tab_state(tab, cx) == AgentState::NeedsYou
                    && !self.is_looking_at(tab, window, cx)
                    && let Some(sound) = &self.settings.needs_you_sound
                {
                    crate::settings_view::play_sound(sound);
                }
                if asks && !self.is_looking_at(tab, window, cx) {
                    self.unseen.insert(tab);
                } else if !asks {
                    self.unseen.remove(&tab);
                }
                // A turn just ended: its files may now meet another worktree's.
                if asks {
                    self.refresh_overlaps(cx);
                }
                self.follow_turn(tab, cx);
                self.report_attention(window, cx);
                self.sort_soon(cx);
                cx.notify();
            }
            TerminalViewEvent::Bell => {
                if !self.is_looking_at(tab, window, cx) {
                    self.unseen.insert(tab);
                }
                self.report_attention(window, cx);
                cx.notify();
            }
            TerminalViewEvent::TitleChanged => {
                self.read_codex_title(tab, cx);
                cx.notify();
            }
            TerminalViewEvent::Notified(text) => {
                // Codex says what it waits for this way (with Akyba's profile).
                if self.agent_in(tab) == Some(Agent::Codex) {
                    self.waits.insert(tab, akyba_core::waiting::from_codex_notification(text));
                    cx.notify();
                }
            }
            TerminalViewEvent::PromptShown => {
                self.limit_is_over(tab, cx);
                self.started.remove(&tab);
                self.program_checked.remove(&tab);
            }
            // Coming back to the window isn't looking at the pane in front (your eyes may go to
            // another one); typing or clicking in it is.
            TerminalViewEvent::Used => {
                self.saw_move(tab, cx);
                // A finished turn is seen now: it turns grey, as the ring goes.
                if let Some(view) = self.terminals.get(&tab) {
                    view.update(cx, akyba_terminal::view::TerminalView::look);
                }
                if self.unseen.remove(&tab) {
                    self.report_attention(window, cx);
                    cx.notify();
                }
                // A check that passed has been seen once you carry on in its pane.
                let runs = self.checkouts.get(&tab).and_then(|checkout| self.check_runs.get_mut(&checkout.root));
                for run in runs.into_iter().flatten() {
                    if run.shown && run.outcome.as_ref().is_some_and(checks::Outcome::passed) {
                        run.shown = false;
                        cx.notify();
                    }
                }
            }
            TerminalViewEvent::PullRequestLinked => self.refresh_checkouts(cx),
            // Only a linked Mac's terminal hands them over; `machines` sends them.
            TerminalViewEvent::Files(_) => {}
            TerminalViewEvent::CwdChanged => {
                if self.layout.focused_tab() == Some(tab) {
                    self.sync_root(window, cx);
                }
                self.refresh_checkouts(cx);
                self.save_session(cx);
            }
        }
    }

    /// Codex says what it's doing only in its title; a tab running it takes its state from there.
    /// A `codex` typed by hand is found by the tab's foreground program, looked up now and then.
    fn read_codex_title(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        match self.agent_in(tab) {
            Some(Agent::Codex) => {
                if view.update(cx, TerminalView::codex_title_state) {
                    self.started.remove(&tab);
                    self.program_checked.remove(&tab);
                }
                // Working again (an approval answered, a new turn): it waits for nothing.
                if view.read(cx).state == AgentState::Working && self.waits.remove(&tab).is_some() {
                    cx.notify();
                }
                self.find_codex_session(tab, cx);
            }
            // Claude Code reports its state itself, Antigravity through its title command.
            Some(Agent::Claude | Agent::Antigravity) => {}
            None => {
                let recently = self.program_checked.get(&tab).is_some_and(|at| at.elapsed() < Duration::from_secs(3));
                let Some(pid) = view.read(cx).foreground_pid().filter(|_| !recently) else { return };
                self.program_checked.insert(tab, Instant::now());
                cx.spawn(async move |this, cx| {
                    let program = cx.background_spawn(async move { process_name(pid) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(agent) = program.as_deref().and_then(Agent::of_program) {
                            this.started.insert(tab, agent);
                            // Typed by hand a moment ago, at most.
                            this.started_at.insert(tab, crate::worktrees_view::now() - 60);
                            this.read_codex_title(tab, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// A Codex pane's session, before Codex has said it as a turn ends: the newest Codex session
    /// that began in the pane's folder since Codex started there. So a pane quit mid-turn still
    /// resumes. Looked for once, off the main thread.
    fn find_codex_session(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.sessions.contains_key(&tab) {
            return;
        }
        let Some(since) = self.started_at.remove(&tab) else { return };
        // On an account with sessions of its own, they're in its folder.
        let account = self.accounts.get(&tab).cloned().unwrap_or_else(|| akyba_core::accounts::MAIN.to_owned());
        let Some(home) = crate::accounts::sessions_home(Agent::Codex, &account, &self.settings) else { return };
        let Some(folder) = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()) else { return };
        cx.spawn(async move |this, cx| {
            // Codex writes the session's first line as it starts; give it a moment.
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let found =
                cx.background_spawn(async move { akyba_core::codex_sessions::session_in(&home, &folder, since) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(id) = found
                    && !this.sessions.contains_key(&tab)
                {
                    if let Some(account) = this.accounts.get(&tab).cloned() {
                        crate::accounts::remember_session(id.clone(), account, cx);
                    }
                    this.sessions.insert(tab, (Agent::Codex, id));
                    this.save_session(cx);
                }
            });
        })
        .detach();
    }

    /// A macOS notification about a tab that needs you or finished, while Akyba is in the background.
    fn notify_about(&mut self, tab: TabId, cx: &Context<Self>) {
        let Some(view) = self.terminals.get(&tab) else { return };
        let (state, message) = {
            let view = view.read(cx);
            (view.state, view.message.clone())
        };
        let name = self.tab_name(tab, cx);
        let (title, fallback, sound) = match state {
            AgentState::NeedsYou => (format!("{name} needs you"), "Waiting for your answer", true),
            AgentState::Error => (format!("{name} stopped"), "The turn failed", true),
            _ => (format!("{name} is done"), "Your turn", false),
        };
        let body = message.filter(|message| !message.is_empty()).unwrap_or_else(|| fallback.to_owned());
        notify::post(&format!("tab-{}", tab.0), &title, &body, sound);
    }

    /// Tells the Dock and the menu bar how many agents wait for you. Called when states change,
    /// not only on redraw: macOS doesn't redraw a hidden window, which is when these matter.
    fn report_attention(&mut self, window: &Window, cx: &gpui_kit::App) {
        // The Dock's number, unless Settings → General turned it off.
        let badge = if self.settings.dock_badge { self.unseen.len() } else { 0 };
        if badge != self.badge {
            self.badge = badge;
            dock::set_badge(self.badge);
        }
        // Agents at work: quitting asks first while there are any, and the Mac stays awake if asked.
        let working = self.terminals.values().filter(|view| view.read(cx).state == AgentState::Working).count();
        WORKING.with_borrow_mut(|working_in| working_in.insert(window.window_handle().window_id(), working));
        self.keep_awake(working > 0 && self.settings.keep_awake);
        let waiting = self.terminals.values().filter(|view| view.read(cx).state.asks_for_you()).count();
        if waiting != self.waiting {
            self.waiting = waiting;
            menu_bar::set_waiting(window.window_handle().window_id().as_u64(), waiting);
        }
    }

    /// Keeps the Mac from sleeping while `on` (an agent works, and Settings → General asks), with
    /// macOS's own `caffeinate`, which ends with Akyba too.
    fn keep_awake(&mut self, on: bool) {
        if on == self.awake.is_some() {
            return;
        }
        if on {
            self.awake = std::process::Command::new("caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn()
                .ok();
        } else if let Some(mut awake) = self.awake.take() {
            let _ = awake.kill();
            let _ = awake.wait();
        }
    }

    /// Keeps an agent's steps (from its task list) and context (from its transcript) current.
    fn forget(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        // What a phone sent to the pane goes with it.
        let pane = crate::phone::pane_id(window.window_handle(), tab);
        cx.background_spawn(async move { crate::phone_upload::remove_pane(&pane) }).detach();
        self.called.remove(&tab);
        self.forget_limit(tab);
        self.terminals.remove(&tab);
        self.accounts.remove(&tab);
        self.pane_accounts.remove(&tab);
        if self.sidebar_simulator.tab == Some(tab) {
            self.sidebar_simulator.tab = None;
            self.sidebar_simulator.view = None;
        }
        // A simulator Akyba made for the pane goes with it; one the person chose stays.
        if let Some((udid, _)) = self.simulators.remove(&tab)
            && self.made_simulators.remove(&udid)
        {
            cx.background_spawn(async move { crate::simulator::delete_owned(&udid) }).detach();
        }
        self.unseen.remove(&tab);
        self.names.remove(&tab);
        self.checkouts.remove(&tab);
        // What the tab's agent was goes with it: a closed pane's session is no longer open in a
        // pane (Search sessions offers to resume it), and its waits, servers and links are over.
        self.sessions.remove(&tab);
        self.session_names.remove(&tab);
        self.started.remove(&tab);
        self.started_at.remove(&tab);
        self.program_checked.remove(&tab);
        if let Some((_, _, _, Some((dir, base)))) = self.routine_tabs.remove(&tab) {
            crate::routines_view::tidy(dir, base, cx);
        }
        self.teams.remove(&tab);
        self.links.remove(&tab);
        self.pull_requests.remove(&tab);
        self.servers.remove(&tab);
        self.turns.remove(&tab);
        self.transcripts.remove(&tab);
        self.spent.remove(&tab);
        self.waits.remove(&tab);
        self.review_notes.remove(&tab);
        self.layout.remove_tab(tab);
        for grid in self.pages.values_mut() {
            grid.remove_tab(tab);
        }
        self.pages.retain(|_, grid| !grid.is_empty());
        self.report_attention(window, cx);
        self.after_layout_change(window, cx);
    }

    /// Focuses the terminal now in front. It's marked seen once it's used (typed or clicked in),
    /// or gone to on purpose: a repo switched to shows its panes as they were left, rings and all.
    fn after_layout_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_root(window, cx);
        self.save_session(cx);
        self.reveal_focused(cx);
        // Hidden behind a linked Mac's repo, this Mac's grid changes without taking the keyboard.
        if self.remote.is_some() {
            cx.notify();
            return;
        }
        if let Some(front) = self.layout.focused_tab() {
            if self.renaming.is_none() {
                self.focus_pane_view(front, window, cx);
            }
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn update_layout(&mut self, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut Layout)) {
        change(&mut self.layout);
        self.after_layout_change(window, cx);
    }

    /// Closes a tab, asking first when something other than the shell runs in it. The tab goes
    /// when its shell reports the exit.
    fn close_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        let running =
            view.read(cx).foreground_pid().and_then(process_name).filter(|name| !SHELLS.contains(&name.as_str()));
        let Some(program) = running else {
            view.update(cx, |view, _| view.kill());
            return;
        };
        self.confirm_close(tab, &program, window, cx);
    }

    /// Asks before closing a pane where something runs, with the iPhone's words: its ticket (the
    /// session's title reads oddly as a question), and that its agent stops but its worktree stays.
    fn confirm_close(&self, tab: TabId, program: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        let title = match self.ticket_of(tab, cx) {
            Some(ticket) => format!("Close {}?", ticket.key()),
            None => "Close this pane?".to_owned(),
        };
        let who = if self.agent_in(tab).is_some() { "Its agent".to_owned() } else { program.to_owned() };
        // A worktree of its own stays; the repo's own checkout just keeps its files.
        let in_worktree = self.checkouts.get(&tab).is_some_and(|checkout| !self.projects.contains(&checkout.root));
        let cost = if in_worktree {
            format!("{who} stops. The worktree stays on this Mac.")
        } else {
            format!("{who} stops. Its files stay as they are.")
        };
        chrome::confirm(title, cost, "Close pane", move |_, cx| view.update(cx, |view, _| view.kill()), window, cx);
    }

    /// Asks before undoing an agent's last turn, saying which files go back. Redoing it asks
    /// nothing: it only puts back what the agent did.
    fn confirm_undo(&self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.turns.get(&tab) else { return };
        let count = turn.files.len();
        let s = if count == 1 { "" } else { "s" };
        let shown = turn.files.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        let more = if count > 4 { format!(" and {} more", count - 4) } else { String::new() };
        let cost = format!(
            "{count} file{s} go back to how they were before it ({shown}{more}). The agent isn't told; tell it, so it doesn't count on them."
        );
        let workspace = cx.weak_entity();
        chrome::confirm(
            "Undo the last turn?",
            cost,
            "Undo",
            move |_, cx| {
                let _ = workspace.update(cx, |this, cx| this.undo_turn(tab, cx));
            },
            window,
            cx,
        );
    }

    /// For a spike: opens a confirmation on the focused pane (`close` or `undo`), as its button would.
    pub fn spike_confirm(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.focused_tab() else { return };
        match which {
            "undo" => self.confirm_undo(tab, window, cx),
            _ => self.confirm_close(tab, "zsh", window, cx),
        }
    }

    /// A name typed by hand, else (when the setting is on) the session's or terminal's title,
    /// else the folder the terminal is in.
    fn tab_name(&self, tab: TabId, cx: &gpui_kit::App) -> String {
        if let Some(name) = self.names.get(&tab) {
            return name.clone();
        }
        let Some(view) = self.terminals.get(&tab).map(|view| view.read(cx)) else { return "zsh".to_owned() };
        let codex = self.agent_in(tab) == Some(Agent::Codex);
        let title = self
            .settings
            .name_tabs_after_sessions
            .then(|| view.title.as_deref().and_then(|title| tab_title(title, codex)))
            .flatten();
        title.unwrap_or_else(|| {
            view.cwd.file_name().map_or_else(|| "zsh".to_owned(), |folder| folder.to_string_lossy().into_owned())
        })
    }

    /// Every pane in this window, repo by repo in the sidebar's order.
    /// What a phone reads about a pane besides its terminal: its folder, and its agent's session.
    pub fn phone_reading(&self, tab: TabId, cx: &gpui_kit::App) -> (Option<PathBuf>, Option<SessionFile>) {
        let folder = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone());
        let session = match self.sessions.get(&tab) {
            Some((Agent::Codex, id)) => Some(SessionFile::Codex(id.clone())),
            Some((Agent::Antigravity, _)) => self.transcripts.get(&tab).cloned().map(SessionFile::Antigravity),
            _ => self.transcripts.get(&tab).cloned().map(SessionFile::Claude),
        };
        (folder, session)
    }

    pub fn phone_panes(&self, cx: &gpui_kit::App) -> Vec<PhonePane> {
        let mut panes = Vec::new();
        for (task, layout) in self.group_grids() {
            let repo = &self.repo_of_group(&task);
            for tab in layout.tabs() {
                let Some(view) = self.terminals.get(&tab) else { continue };
                panes.push(PhonePane {
                    tab,
                    repo: repo.clone(),
                    name: self.tab_name(tab, cx),
                    state: self.tab_state(tab, cx),
                    agent: self.agent_in(tab),
                    waiting: self.waits.get(&tab).cloned(),
                    details: self.phone_details(tab, cx),
                    view: view.clone(),
                });
            }
        }
        panes
    }

    /// What a pane's header shows, for phones: the same as the Mac's chips.
    fn phone_details(&self, tab: TabId, cx: &gpui_kit::App) -> akyba_core::phone::protocol::Details {
        use akyba_core::phone::protocol;
        let checks = self
            .checkouts
            .get(&tab)
            .and_then(|checkout| self.check_runs.get(&checkout.root))
            .map(|runs| {
                // As the pane's header shows them: while they're news.
                runs.iter()
                    .rev()
                    .filter(|run| run.shown)
                    .map(|run| protocol::CheckRun {
                        name: run.name.clone(),
                        state: match &run.outcome {
                            None => "running",
                            Some(outcome) if outcome.passed() => "passed",
                            Some(_) => "failed",
                        },
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut offer = self.limit_offer(tab, cx);
        protocol::Details {
            ticket: self.ticket_of(tab, cx).map(protocol::Ticket::of),
            pull_request: self.pull_request_of(tab).map(protocol::PullRequest::of),
            checks,
            review_comments: self.review_notes.get(&tab).map_or(0, ReviewNotes::count),
            limit: self
                .move_for_phone(tab)
                .or_else(|| offer.take_if(|offer| offer.used.is_none()).map(LimitOffer::for_phone)),
            near_limit: offer.map(LimitOffer::for_phone),
        }
    }

    /// Does what a phone asked of a pane, as its header's buttons would; false when there's
    /// nothing to do it with (no failed checks, no comments, no such check).
    pub fn phone_action(
        &mut self,
        tab: TabId,
        action: PhoneAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match action {
            PhoneAction::ContinueOn(account) => {
                let offered = self.limit_offer(tab, cx).is_some_and(|offer| offer.to.iter().any(|to| to.id == account));
                if offered {
                    self.continue_on(tab, &account, window, cx);
                }
                offered
            }
            PhoneAction::LimitNotNow => self.put_off_limit(tab, cx),
            PhoneAction::FixCi => {
                let failed = self.pull_request_of(tab).is_some_and(|pr| pr.checks.state() == Some(ChecksState::Failed));
                if failed {
                    self.fix_ci(tab, window, cx);
                }
                failed
            }
            PhoneAction::ResolveConflicts(message) => {
                let Some(folder) = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()) else { return false };
                self.send_to_agent(&folder, &message, window, cx);
                true
            }
            PhoneAction::SendReviewComments => {
                let any = self.review_notes.get(&tab).is_some_and(|notes| notes.count() > 0);
                if any {
                    self.send_review_notes(tab, window, cx);
                }
                any
            }
            PhoneAction::SendCheckFailure(name) => {
                let failed = self
                    .checkouts
                    .get(&tab)
                    .and_then(|checkout| self.check_runs.get(&checkout.root))
                    .and_then(|runs| runs.iter().find(|run| run.name == name))
                    .and_then(|run| run.outcome.as_ref())
                    .is_some_and(|outcome| !outcome.passed());
                if failed {
                    self.send_check_failure(tab, &name, window, cx);
                }
                failed
            }
            PhoneAction::RunCheck(name) => {
                let Some(checkout) = self.checkouts.get(&tab).map(|checkout| checkout.root.clone()) else {
                    return false;
                };
                let Ok((recipe, _)) = recipe::for_checkout(&checkout) else { return false };
                let picked: Vec<(String, String)> = recipe
                    .checks
                    .into_iter()
                    .filter(|(check, _)| name.as_ref().is_none_or(|name| name == check))
                    .collect();
                for (check, command) in &picked {
                    self.run_check(&checkout, check.clone(), command.clone(), cx);
                }
                !picked.is_empty()
            }
        }
    }

    /// The repos this window holds, in the sidebar's order.
    pub fn repos(&self) -> &[PathBuf] {
        &self.projects
    }

    /// Opens a pane in `repo` for a phone, at the repo's top, with `agent` started in it or a plain
    /// shell. Its tab goes into that repo's grid whether or not it's the one showing, so the
    /// person at the Mac isn't moved.
    pub fn new_pane_in(
        &mut self,
        repo: &Path,
        agent: Option<Agent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        if !self.projects.iter().any(|project| project == repo) {
            return None;
        }
        self.opening_for = agent.map(|agent| (agent, None));
        let tab = self.spawn_terminal(repo, window, cx)?;
        if repo == self.page {
            self.layout.add_tab(tab, None);
        } else {
            self.pages.entry(repo.to_owned()).or_default().add_tab(tab, None);
        }
        if let Some(agent) = agent {
            self.type_into(tab, &agent.start(None, settings::shell_quote), cx);
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    pub fn tab_state(&self, tab: TabId, cx: &gpui_kit::App) -> AgentState {
        self.terminals.get(&tab).map_or(AgentState::Shell, |view| view.read(cx).state)
    }

    fn start_rename(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.tab_name(tab, cx);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe_in(&input, window, move |this, input, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let name = input.read(cx).value().trim().to_owned();
                this.finish_rename(tab, Some(name), window, cx);
            }
            _ => {}
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.renaming = Some((tab, input));
        cx.notify();
    }

    /// Saves (or with `None`, drops) a typed name; an empty name goes back to the terminal title.
    fn finish_rename(&mut self, tab: TabId, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.as_ref().is_none_or(|(renaming, _)| *renaming != tab) {
            return;
        }
        self.renaming = None;
        match name {
            Some(name) if !name.is_empty() => {
                self.names.insert(tab, name);
            }
            Some(_) => {
                self.names.remove(&tab);
            }
            None => {}
        }
        self.after_layout_change(window, cx);
    }

    /// A pane's tab dropped on another pane's tab or middle: the two trade places.
    fn drop_tab(&mut self, tab: TabId, cell: CellId, window: &mut Window, cx: &mut Context<Self>) {
        self.update_layout(window, cx, |layout| layout.swap(tab, cell));
    }

    /// Where a tab being dragged over `cell_id` would land. Every pane hears every move of a drag;
    /// only the one under the pointer answers.
    fn track_drop(&mut self, cell_id: CellId, event: &DragMoveEvent<DraggedTab>, cx: &mut Context<Self>) {
        let target = event
            .bounds
            .contains(&event.event.position)
            .then(|| (cell_id, drop_side(event.bounds, event.event.position)));
        let mine = self.drop_target.is_some_and(|(cell, _)| cell == cell_id);
        if target.is_some() && self.drop_target != target {
            self.drop_target = target;
            cx.notify();
        } else if target.is_none() && mine {
            self.drop_target = None;
            cx.notify();
        }
    }

    /// A tab dropped on a pane: its pane moves to the side it landed, or trades places with it.
    fn drop_on_pane(&mut self, tab: TabId, cell_id: CellId, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.drop_target.filter(|(cell, _)| *cell == cell_id).and_then(|(_, side)| side);
        self.drop_target = None;
        match side {
            Some(side) => self.update_layout(window, cx, |layout| layout.split_with(tab, cell_id, side)),
            None => self.drop_tab(tab, cell_id, window, cx),
        }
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

    fn render_tab(&self, cell: &Cell, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tab = cell.tabs[index];
        let cell_id = cell.id;
        let selected = tab == cell.active;
        let state = self.tab_state(tab, cx);
        let name = self.tab_name(tab, cx);
        // A tab hidden behind another that needs you rings orange, as its pane does, so the pane's
        // glow says which tab it's for. A fill hid the tab's own orange dot and read as a button.
        let calling = !selected && state == AgentState::NeedsYou && self.unseen.contains(&tab);
        let foreground = if selected { theme::color(color::INK) } else { theme::color(color::INK_MUTED) };
        let renaming = self.renaming.as_ref().filter(|(renaming, _)| *renaming == tab).map(|(_, input)| input.clone());

        // The pane's title: its state and its name as plain text, the whole name while there's
        // room. It's what a pane is dragged by, and a double click renames it.
        div()
            .id(("tab", tab.0))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(6.))
            .h(len(TAB_HEIGHT))
            .pl(len(space::SPACE_2))
            .when(calling, |tab| tab.shadow(theme::layers(&shadow::GLOW_NEEDS_YOU.get()[..1])))
            .text_color(foreground)
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            // The square is where the first hint that an agent needs you points.
            .child(
                div().relative().child(status_dot(state)).when(selected && state == AgentState::NeedsYou, |mark| {
                    mark.child(crate::tour::target("needs-you"))
                }),
            )
            .map(|tab_element| match renaming {
                Some(input) => tab_element.child(div().w(px(140.)).child(Input::new(&input).appearance(false))),
                None => tab_element.child(div().min_w_0().truncate().child(name.clone())),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.update_layout(window, cx, |layout| layout.activate_tab(tab));
                }),
            )
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(tab, window, cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.start_rename(tab, window, cx);
                }
            }))
            .on_drag(DraggedTab { tab, name }, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedTab>(|style, _, _, _| style.border_l_2().border_color(theme::color(color::BLUE)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                this.drop_tab(dragged.tab, cell_id, window, cx);
            }))
            .into_any_element()
    }

    /// Runs a check in `checkout` in the background, its log kept beside Akyba's settings.
    pub fn run_check(&mut self, checkout: &Path, name: String, command: String, cx: &mut Context<Self>) {
        let folder: String =
            checkout.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let Some(log) = settings::data_dir().map(|dir| dir.join("checks").join(folder).join(format!("{name}.log")))
        else {
            return;
        };
        let runs = self.check_runs.entry(checkout.to_owned()).or_default();
        // The next check, once those shown have ended: theirs is old news. Started together, they
        // show together.
        if runs.iter().filter(|run| run.shown).all(|run| run.outcome.is_some()) {
            for run in runs.iter_mut() {
                run.shown = false;
            }
        }
        runs.retain(|run| run.name != name);
        runs.push(CheckRun {
            name: name.clone(),
            command: command.clone(),
            log: log.clone(),
            outcome: None,
            shown: true,
        });
        cx.notify();
        let checkout = checkout.to_owned();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_spawn({
                    let (checkout, log) = (checkout.clone(), log.clone());
                    async move { checks::run(&checkout, &command, &log) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(run) =
                    this.check_runs.get_mut(&checkout).and_then(|runs| runs.iter_mut().find(|run| run.name == name))
                {
                    run.outcome = Some(outcome);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The focused pane's servers, else those of another pane in its checkout.
    fn focused_servers(&self, cx: &gpui_kit::App) -> Vec<Server> {
        let checkout = self.focused_checkout(cx);
        let tab = self.layout.focused_tab();
        tab.and_then(|tab| self.servers.get(&tab).cloned())
            .filter(|servers| !servers.is_empty())
            .or_else(|| {
                self.servers
                    .iter()
                    .find(|(tab, servers)| {
                        !servers.is_empty() && self.checkouts.get(tab).is_some_and(|other| other.root == checkout)
                    })
                    .map(|(_, servers)| servers.clone())
            })
            .unwrap_or_default()
    }

    /// The focused pane's running app, in the editor panel's Preview tab.
    pub fn show_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let servers = self.focused_servers(cx);
        self.editor.update(cx, |editor, cx| editor.show_preview(servers, window, cx));
        self.show_editor();
        cx.notify();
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
        crate::pictures_view::open(root, branch, servers, window, cx);
    }

    /// Opens the focused pane's pull request's description, to edit against the template.
    pub fn edit_pr_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.layout.focused_tab() else { return };
        let Some(number) = self.pull_request_of(tab).map(|pr| pr.number) else {
            let checkout = self.focused_checkout(cx);
            if let Some(tab) = self.recipe_tab(&checkout, "Description", window, cx) {
                self.note(
                    tab,
                    "This pane has no pull request yet: open one, and its description can be edited here.",
                    cx,
                );
            }
            return;
        };
        let checkout = self.focused_checkout(cx);
        crate::pr_body_view::open(cx.weak_entity(), checkout, number, window, cx);
    }

    /// Runs every check of the focused pane's checkout (for spikes).
    pub fn run_all_checks(&mut self, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let Ok((recipe, _)) = recipe::for_checkout(&checkout) else { return };
        for (name, command) in recipe.checks {
            self.run_check(&checkout, name, command, cx);
        }
    }

    /// Hands a failed check, summed up, to the agent in a pane.
    fn send_check_failure(&mut self, tab: TabId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(checkout) = self.checkouts.get(&tab).map(|checkout| checkout.root.clone()) else { return };
        let Some(run) = self.check_runs.get(&checkout).and_then(|runs| runs.iter().find(|run| run.name == name)) else {
            return;
        };
        let Some(outcome) = &run.outcome else { return };
        let message = checks::failure_message(&run.name, &run.command, outcome, &run.log);
        self.send_to_agent(&checkout, &message, window, cx);
    }

    /// The checks a pane's header shows: those run in its checkout that are still news, oldest first.
    fn shown_checks(&self, tab: TabId) -> Vec<&CheckRun> {
        let runs = self.checkouts.get(&tab).and_then(|checkout| self.check_runs.get(&checkout.root));
        runs.into_iter().flatten().filter(|run| run.shown).collect()
    }

    /// The checks run in the pane's checkout, while they're news: one mark for all of them, a red
    /// cross when one failed, else the blue working mark while one runs, else a green tick. Its
    /// tooltip names each; a click opens them, with their logs and, for a failed one, sending it to
    /// the agent.
    fn render_check_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let runs = self.shown_checks(cell.active);
        if runs.is_empty() {
            return None;
        }
        let failed = |run: &&CheckRun| run.outcome.as_ref().is_some_and(|outcome| !outcome.passed());
        let mark = if runs.iter().any(failed) {
            chrome::icon("circle-x", icon::SM, theme::color(color::RED)).into_any_element()
        } else if runs.iter().any(|run| run.outcome.is_none()) {
            chrome::state_mark(AgentState::Working).into_any_element()
        } else {
            chrome::icon("circle-check", icon::SM, theme::color(color::STATUS_YOUR_TURN)).into_any_element()
        };
        let tip = runs
            .iter()
            .map(|run| {
                let how = match &run.outcome {
                    None => "running",
                    Some(outcome) if outcome.passed() => "passed",
                    Some(_) => "failed",
                };
                format!("{} {how}", run.name)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let which = OpenMenu::Checks(cell.id);
        let chip = div()
            .id(("check-chip", cell.id.key()))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(len(TAB_HEIGHT))
            .px(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
            .child(mark)
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        Some(self.with_menu(which, chip, cx).into_any_element())
    }

    /// When reviewers left things open on the pane's pull request: how many. A click opens its menu:
    /// who left them, then sending them to the agent or opening the pull request.
    fn render_review_notes(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let count = self.review_notes.get(&tab)?.count();
        let s = if count == 1 { "" } else { "s" };
        let tip = format!("{count} open review comment{s} on the pull request");
        let which = OpenMenu::Comments(cell.id);
        let chip = div()
            .id(("review-notes", cell.id.key()))
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(TAB_HEIGHT))
            .px(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::META)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::color(color::INK_MUTED))
            .hover(|s| s.bg(theme::fill_hover()))
            .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
            .child(chrome::icon("message-square", icon::SM, theme::color(color::INK_MUTED)))
            .child(count.to_string())
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        Some(self.with_menu(which, chip, cx).into_any_element())
    }

    /// While a phone has the pane open in front, at its own size: a phone mark, so a narrow pane
    /// never looks broken, saying why when pointed at. Not a button: the phone has the pane until
    /// it lets go.
    fn render_phone_size(&self, cell: &Cell, cx: &Context<Self>) -> Option<AnyElement> {
        self.terminals.get(&cell.active)?.read(cx).pinned()?;
        Some(
            div()
                .id(("phone-size", cell.id.key()))
                .flex()
                .flex_none()
                .items_center()
                .h(len(TAB_HEIGHT))
                .px(len(space::SPACE_2))
                .child(chrome::icon("smartphone", icon::SM, theme::color(color::INK_MUTED)))
                .tooltip(chrome::tip("Sized for a phone that has this pane open"))
                .into_any_element(),
        )
    }

    /// Hands what reviewers left open to the agent working in the pane.
    fn send_review_notes(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(pr), Some(notes)) = (self.pull_request_of(tab), self.review_notes.get(&tab)) else { return };
        let message = pull_request::review_notes_message(pr, notes);
        let checkout = self
            .checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()));
        if let Some(checkout) = checkout {
            self.send_to_agent(&checkout, &message, window, cx);
        }
    }

    /// Hands a pane's failed checks to the agent working there.
    fn fix_ci(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pr) = self.pull_request_of(tab) else { return };
        let message = pull_request::failed_checks_message(pr);
        let checkout = self
            .checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()));
        if let Some(checkout) = checkout {
            self.send_to_agent(&checkout, &message, window, cx);
        }
    }

    /// Undo (or redo) the last turn of the pane's agent, once it changed files.
    fn render_turn(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let turn = self.turns.get(&tab).filter(|turn| turn.after.is_some() && !turn.files.is_empty())?;
        let count = turn.files.len();
        let files = turn.files.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let more = if count > 6 { format!(" and {} more", count - 6) } else { String::new() };
        let (icon, tip) = if turn.undone {
            ("redo-2", format!("Redo the agent's last turn: {files}{more} as it left them."))
        } else {
            (
                "undo-2",
                format!(
                    "Undo the agent's last turn: {files}{more} back as they were before it, however they were changed. Tell the agent, so it doesn't count on them."
                ),
            )
        };
        let said = turn.said.clone();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_1))
                .children(said.map(|said| {
                    match said {
                        Ok(said) => div()
                            .max_w(px(260.))
                            .truncate()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(said)
                            .into_any_element(),
                        Err(problem) => div()
                            .id(("undo-problem", cell.id.key()))
                            .max_w(px(320.))
                            .tooltip(chrome::tip_saying(problem.clone()))
                            .child(chrome::problem_line(problem).text_scale(text::META))
                            .into_any_element(),
                    }
                }))
                .child(
                    chrome::icon_button(("undo-turn", cell.id.key()), icon, true)
                        .when(turn.busy, |button| button.opacity(0.4))
                        .tooltip(crate::chrome::tip_saying(tip))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let undone = this.turns.get(&tab).is_some_and(|turn| turn.undone);
                            if undone { this.undo_turn(tab, cx) } else { this.confirm_undo(tab, window, cx) }
                        })),
                )
                .into_any_element(),
        )
    }

    /// The right of a pane's title: its ticket and pull request, then the pane's menu, which also
    /// opens new terminals and splits. In a narrow pane the chips are cut off, never the buttons:
    /// the menu is where the pane's other features are found.
    fn render_pane_actions(&self, cell: &Cell, cx: &mut Context<Self>) -> impl IntoElement {
        let cell_id: CellId = cell.id;

        // The work's chips (its ticket, pull request, checks) show while an agent runs in the pane.
        // A pane reopened after a restart holds only a shell with `claude --resume` typed in it, and
        // you may start something else there instead.
        let working = self.tab_state(cell.active, cx) != AgentState::Shell;
        let chips = div().flex().flex_shrink(1.).min_w_0().overflow_hidden().items_center().gap(len(space::SPACE_1));
        let chips = if working { self.work_chips(chips, cell, cx) } else { chips };
        // Whatever runs in it: a phone can size a plain shell too, and an agent started later uses
        // the simulator chosen before.
        // Checks run in its checkout whatever runs in it, an agent or a shell.
        let chips = chips
            .children(self.render_check_chip(cell, cx))
            .children(self.render_simulator_chip(cell, cx))
            .children(self.render_phone_size(cell, cx));
        // The Simulator menu hangs from the ⋯ too, where Simulator is chosen.
        let pane_button = self.with_menu(
            OpenMenu::Pane(cell_id),
            chrome::icon_button(("pane-menu", cell_id.key()), "ellipsis", true)
                .when(self.open_menu == Some(OpenMenu::Pane(cell_id)), |button| {
                    button.bg(theme::fill_pressed())
                })
                .tooltip(chrome::tip(
                    "This pane: new terminals, splits and maximise, its app, checks, pull request and what its agent is told",
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(OpenMenu::Pane(cell_id), cx))),
            cx,
        )
        .into_any_element();
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(
                div()
                    .relative()
                    .child(self.with_menu(OpenMenu::Simulator(cell_id), pane_button, cx))
                    // The tour's simulator stop points at the ⋯ of the pane it shows: an agent's, or
                    // the first pane's when none has one yet.
                    .when(
                        self.tour_pane(cx).or_else(|| self.layout.rows.first()?.cells.first().map(|cell| cell.id))
                            == Some(cell_id),
                        |button| button.child(crate::tour::target("pane-menu")),
                    ),
            )
            .child({
                let tab = cell.active;
                chrome::corner_button(("close-pane", cell_id.key()), "x", false)
                    .tooltip(chrome::tip_for("Close this terminal", CloseTab))
                    .on_click(cx.listener(move |this, _, window, cx| this.close_tab(tab, window, cx)))
            });
        div().flex().flex_shrink(1.).min_w_0().items_center().gap(len(space::SPACE_1)).child(chips).child(buttons)
    }

    /// The work's chips, as on the iPhone: its ticket on the left, then its last turn and the marks
    /// that need you (shared files, a team's unread), then the pull request, the preview and the
    /// review comments. Everything else about the work is in the pane's ⋯.
    fn work_chips(&self, chips: gpui_kit::Div, cell: &Cell, cx: &mut Context<Self>) -> gpui_kit::Div {
        let cell_id = cell.id;
        let tab = cell.active;
        let ticket = self.ticket_of(tab, cx).map(|ticket| ticket_chip(cell_id, ticket));
        chips
            .children(ticket.map(|chip| div().flex_none().mr(len(space::SPACE_3)).child(chip)))
            .children(self.render_turn(cell, cx))
            .children(
                self.checkouts
                    .get(&tab)
                    .and_then(|checkout| self.overlaps.get(&checkout.root))
                    .map(|others| overlap_chip(cell_id, others)),
            )
            .children(self.teams.get(&tab).and_then(|team| team_unread_chip(cell_id, tab, team, cx)))
            .children(self.pull_request_of(tab).map(|pr| {
                let which = OpenMenu::PullRequest(cell_id);
                let chip = pull_request_chip(cell_id, pr, self.open_menu == Some(which))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
                self.with_menu(which, chip, cx)
            }))
            .children(self.pull_request_of(tab).and_then(|pr| fix_checks_button(cell_id, tab, pr, cx)))
            .children(self.pull_request_of(tab).and_then(|pr| preview_chip(cell_id, pr)))
            .children(self.render_review_notes(cell, cx))
    }

    /// Opens a button's menu, or closes it when it's the one open.
    fn toggle_menu(&mut self, which: OpenMenu, cx: &mut Context<Self>) {
        let just_closed = self
            .menu_dismissed
            .take()
            .is_some_and(|(closed, at)| closed == which && at.elapsed() < Duration::from_millis(400));
        self.open_menu = (self.open_menu != Some(which) && !just_closed).then_some(which);
        cx.notify();
    }

    /// Does what was picked from a menu: a pane's menu acts on that pane, as its actions do on the
    /// focused one.
    fn pick_from_menu(
        &mut self,
        which: OpenMenu,
        action: Box<dyn Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        if let OpenMenu::Pane(cell)
        | OpenMenu::PullRequest(cell)
        | OpenMenu::Comments(cell)
        | OpenMenu::Simulator(cell)
        | OpenMenu::Checks(cell) = which
        {
            self.update_layout(window, cx, |layout| layout.focus_cell(cell));
        }
        if let OpenMenu::Group(index) = which {
            self.menu_group = Some(index);
        }
        cx.notify();
        window.dispatch_action(action, cx);
    }

    /// For a spike: opens a menu by name (`new-agent`, `pane`, `repo`, or `pr` and `comments`
    /// on the first pane that has them) and picks its `pick`th line.
    pub fn spike_menu(&mut self, name: &str, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let first = |has: &dyn Fn(TabId) -> bool| self.layout.cells().find(|cell| has(cell.active)).map(|cell| cell.id);
        let which = match name {
            "new-agent" => OpenMenu::NewAgent,
            "repo" => OpenMenu::Repo,
            // The first group's ⋯, under Ungrouped.
            "group" => OpenMenu::Group(1),
            "ungrouped" => OpenMenu::Group(0),
            "pr" => match first(&|tab| self.pull_request_of(tab).is_some()) {
                Some(cell) => OpenMenu::PullRequest(cell),
                None => return,
            },
            "comments" => match first(&|tab| self.review_notes.get(&tab).is_some_and(|notes| notes.count() > 0)) {
                Some(cell) => OpenMenu::Comments(cell),
                None => return,
            },
            "checks" => match first(&|tab| !self.shown_checks(tab).is_empty()) {
                Some(cell) => OpenMenu::Checks(cell),
                None => return,
            },
            "simulator" => match self.layout.focused {
                Some(cell) => {
                    self.read_simulators(cx);
                    OpenMenu::Simulator(cell)
                }
                None => return,
            },
            _ => match self.layout.focused {
                Some(cell) => OpenMenu::Pane(cell),
                None => return,
            },
        };
        self.open_menu = Some(which);
        cx.notify();
        let items = self.menu_items(which, cx);
        if let Some(action) = pick.and_then(|index| items.into_iter().flatten().nth(index)).map(|(_, _, action)| action)
        {
            self.pick_from_menu(which, action, window, cx);
        }
    }

    /// A menu's actions.
    fn menu_items(&self, which: OpenMenu, cx: &gpui_kit::App) -> Vec<menu::Item> {
        let tab = |cell: CellId| self.layout.cell(cell).map(|cell| cell.active);
        match which {
            OpenMenu::NewAgent => new_agent_menu(crate::github::known_ready()),
            OpenMenu::Pane(cell) => self.menu_for_pane(cell, cx),
            OpenMenu::RemotePane(_) => self.menu_for_remote_pane(),
            // Another Mac's repo: what can be done there; its worktrees, history and diagrams are
            // that Mac's own to open.
            OpenMenu::Repo if self.remote.is_some() => vec![
                Some(("file-plus", "New file", Box::new(crate::files_view::NewFile))),
                Some(("folder-plus", "New folder", Box::new(crate::files_view::NewFolder))),
                None,
                Some(("square-terminal", "New terminal", Box::new(RemoteNewTerminal))),
                Some(("layers", "New group", Box::new(RemoteNewGroup))),
            ],
            OpenMenu::Repo => {
                let views = self.roots.get(&self.root);
                repo_menu(
                    views.is_some_and(|views| views.has_schema),
                    views.is_some_and(|views| views.dbt_project.is_some()),
                )
            }
            OpenMenu::PullRequest(cell) => {
                let failed = tab(cell)
                    .and_then(|tab| self.pull_request_of(tab))
                    .is_some_and(|pr| pr.checks.state() == Some(ChecksState::Failed));
                let mut items: Vec<menu::Item> = Vec::new();
                if failed {
                    items.push(Some(("wrench", "Send them to the agent", Box::new(SendFailedChecks))));
                }
                items.push(Some(("external-link", "Open on GitHub", Box::new(OpenPullRequest))));
                items
            }
            OpenMenu::Comments(_) => vec![
                Some(("wrench", "Send them to the agent", Box::new(SendReviewComments))),
                Some(("external-link", "Open on GitHub", Box::new(OpenPullRequest))),
            ],
            OpenMenu::Simulator(_) => vec![Some(("smartphone", "Show the simulator", Box::new(ShowSimulator)))],
            // Its lines are its facts: each check's log, and sending a failed one to the agent.
            OpenMenu::Checks(_) => Vec::new(),
            OpenMenu::Group(index) => self.group_menu(index),
        }
    }

    /// What a menu says before its actions: the pane's work in its ⋯, the pull request or the
    /// comments in theirs.
    fn menu_facts(&self, which: OpenMenu, cx: &mut Context<Self>) -> (Option<&'static str>, Vec<menu::Fact>) {
        let tab = |cell: CellId| self.layout.cell(cell).map(|cell| cell.active);
        match which {
            OpenMenu::Pane(cell) => {
                let mut facts = self.limit_facts(cell, cx);
                facts.extend(self.work_facts(cell, cx));
                let label = (!facts.is_empty()).then_some("This work");
                facts.extend(self.group_facts(cell, cx));
                (label, facts)
            }
            OpenMenu::PullRequest(cell) => {
                let facts = tab(cell).and_then(|tab| self.pull_request_of(tab)).map(|pr| {
                    let (name, tint) = pull_request_icon(pr);
                    let mark = chrome::icon(name, icon::SM, theme::color(tint));
                    if pr.checks.state() == Some(ChecksState::Failed) {
                        let count = pr.checks.failed.len();
                        let s = if count == 1 { "" } else { "s" };
                        let names = pr.checks.failed.iter().map(|check| check.name.as_str()).collect::<Vec<_>>();
                        menu::Fact::new(mark, format!("#{} · {count} check{s} failed", pr.number))
                            .detail(names.join(", "))
                    } else {
                        let fact = menu::Fact::new(mark, format!("#{} · {}", pr.number, pr.state.label()));
                        match checks_in_words(pr) {
                            Some(checks) => fact.detail(format!("{}\n{checks}", pr.title)),
                            None => fact.detail(pr.title.clone()),
                        }
                    }
                });
                (None, facts.into_iter().collect())
            }
            OpenMenu::Comments(cell) => {
                let number = tab(cell).and_then(|tab| self.pull_request_of(tab)).map(|pr| pr.number);
                let facts = tab(cell).and_then(|tab| self.review_notes.get(&tab)).map(|notes| {
                    let count = notes.count();
                    let s = if count == 1 { "" } else { "s" };
                    let mut people: Vec<&str> = notes
                        .threads
                        .iter()
                        .filter_map(|thread| thread.comments.first().map(|(author, _)| author.as_str()))
                        .chain(notes.changes_requested.iter().map(|(author, _)| author.as_str()))
                        .collect();
                    people.sort_unstable();
                    people.dedup();
                    // As the iPhone words it: "2 review comments on #158".
                    let words = match number {
                        Some(number) => format!("{count} review comment{s} on #{number}"),
                        None => format!("{count} review comment{s}"),
                    };
                    let fact = menu::Fact::new(faint("message-square"), words);
                    if people.is_empty() { fact } else { fact.detail(format!("From {}", people.join(", "))) }
                });
                (None, facts.into_iter().collect())
            }
            OpenMenu::Simulator(cell) => (Some("Simulator for this pane's agent"), self.simulator_facts(cell, cx)),
            OpenMenu::Checks(cell) => match tab(cell) {
                Some(tab) => {
                    let runs = self.shown_checks(tab);
                    (Some("Checks"), Self::check_facts(tab, runs.into_iter().rev(), cx))
                }
                None => (None, Vec::new()),
            },
            OpenMenu::NewAgent | OpenMenu::Repo | OpenMenu::RemotePane(_) | OpenMenu::Group(_) => (None, Vec::new()),
        }
    }

    /// The pane in front's tab: what a pane's menu acts on once it focused the pane. None while a
    /// linked Mac's repo shows, which hides this Mac's panes.
    fn focused_tab(&self) -> Option<TabId> {
        if self.remote.is_some() {
            return None;
        }
        self.layout.focused.and_then(|cell| self.layout.cell(cell)).map(|cell| cell.active)
    }

    /// A button with its menu hanging under it while it's open.
    fn with_menu(&self, which: OpenMenu, button: impl IntoElement, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = (self.open_menu == Some(which)).then(|| {
            let items = self.menu_items(which, cx);
            let (label, facts) = self.menu_facts(which, cx);
            let workspace = cx.weak_entity();
            let pick = move |action: Box<dyn Action>, window: &mut Window, cx: &mut gpui_kit::App| {
                let _ = workspace.update(cx, |this, cx| this.pick_from_menu(which, action, window, cx));
            };
            let workspace = cx.weak_entity();
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                let _ = workspace.update(cx, |this, cx| {
                    this.open_menu = None;
                    this.menu_dismissed = Some((which, Instant::now()));
                    cx.notify();
                });
            };
            menu::render("menu", label, facts, items, pick, dismiss, cx)
        });
        div().relative().flex_none().child(button).children(menu)
    }

    /// The pane the tour shows an agent in: one whose agent works, else any with an agent.
    fn tour_pane(&self, cx: &gpui_kit::App) -> Option<CellId> {
        let cells = || self.layout.rows.iter().flat_map(|row| &row.cells);
        cells()
            .find(|cell| self.tab_state(cell.active, cx) == AgentState::Working)
            .or_else(|| cells().find(|cell| self.agent_in(cell.active).is_some()))
            .map(|cell| cell.id)
    }

    fn render_cell(&self, cell: &Cell, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.layout.focused == Some(cell.id);
        let unseen_states: Vec<AgentState> =
            cell.tabs.iter().filter(|tab| self.unseen.contains(tab)).map(|tab| self.tab_state(*tab, cx)).collect();
        // Orange for anything waiting on you, a stopped turn included; green for a finished one; then
        // ink for the pane with the keyboard; blue while its agent works, as the iPhone shows it.
        let needs_you = unseen_states.iter().any(|state| matches!(state, AgentState::NeedsYou | AgentState::Error));
        let ring = if needs_you {
            chrome::glow_color(shadow::GLOW_NEEDS_YOU)
        } else if !unseen_states.is_empty() {
            chrome::glow_color(shadow::GLOW_YOUR_TURN)
        } else if focused && self.keyboard_in == Some(cell.active) {
            Some(chrome::keyboard_ring())
        } else if self.tab_state(cell.active, cx) == AgentState::Working {
            chrome::glow_color(shadow::GLOW_WORKING)
        } else {
            None
        };
        // Conversation mode draws the agent's conversation where its terminal would be.
        let shown = self.conversations.get(&cell.active).filter(|_| self.shows_conversation(cell.active, cx));
        let conversation = shown.is_some();
        let body: Option<AnyElement> = match shown {
            Some(conversation) => Some(conversation.clone().into_any_element()),
            // Cached: a pane redraws only when its own terminal changed (or the window refreshes, as
            // focus, appearance and font size do), not whenever another pane prints. Without it,
            // every byte in any pane laid out and painted every pane again.
            None => self
                .terminals
                .get(&cell.active)
                .cloned()
                .map(|view| view.cached(gpui_kit::StyleRefinement::default().size_full()).into_any_element()),
        };
        let cell_id: CellId = cell.id;
        // A panel like every other: the tabs in its strip, the terminal in its well.
        let active = cell.active;
        let pane = chrome::ringed_panel(ring)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.update_layout(window, cx, |layout| layout.focus_cell(cell_id));
                    // A click anywhere in a conversation (its turns, its header) gives the pane the
                    // keyboard, as a terminal takes it: its message box, unless what was clicked took
                    // it itself (a selection in a turn).
                    if let Some(conversation) =
                        this.conversations.get(&active).filter(|_| this.shows_conversation(active, cx)).cloned()
                        && !conversation.read(cx).holds_focus(window, cx)
                    {
                        window.focus(&conversation.read(cx).composer_focus(cx), cx);
                    }
                }),
            )
            .child(
                div()
                    .id(("tabs", cell_id.key()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_1))
                    .h(len(TAB_HEIGHT))
                    .child(
                        div()
                            .id(("tab-strip", cell_id.key()))
                            .flex()
                            .flex_1()
                            // Room for a few letters of the name, whatever the buttons beside it want.
                            .min_w(px(TAB_MIN_WIDTH))
                            .children((0..cell.tabs.len()).map(|index| self.render_tab(cell, index, cx)))
                            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                                this.drop_tab(dragged.tab, cell_id, window, cx);
                            })),
                    )
                    .child(self.render_pane_actions(cell, cx)),
            )
            .children(self.render_limit_move(cell, cx).or_else(|| self.render_limit_offer(cell, cx)))
            .child(
                chrome::well()
                    .id(("body", cell_id.key()))
                    .map(|well| {
                        // A conversation sits one inset from every wall, its message box too.
                        if conversation {
                            well.p(len(space::SPACE_3))
                        } else {
                            well.pt(len(space::SPACE_3))
                                .pl(len(space::SPACE_4))
                                // Clear of the right border too: a terminal sized for a phone, wider
                                // than the pane, fills its area to the last pixel, and its colours
                                // would touch the line.
                                .pr(len(space::SPACE_2))
                                .pb(len(space::SPACE_1))
                        }
                    })
                    .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                        this.track_drop(cell_id, event, cx);
                    }))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                        this.drop_on_pane(dragged.tab, cell_id, window, cx);
                    }))
                    .children(body)
                    .children(
                        self.drop_target
                            .filter(|(cell, _)| *cell == cell_id && cx.has_active_drag())
                            .map(|(_, side)| drop_preview(side)),
                    ),
            );
        // The tour's panes: the first one, and the agent's it picks.
        let first = self.layout.rows.first().and_then(|row| row.cells.first()).map(|first| first.id) == Some(cell.id);
        let pane = pane
            .when(first, |pane| pane.child(crate::tour::on_panel("pane")))
            .when(self.tour_pane(cx) == Some(cell.id), |pane| pane.child(crate::tour::on_panel("agent-pane")));
        // The ring is lit and still: nothing redraws a pane while it waits for you.
        pane.into_any_element()
    }

    /// The strip over a pane whose agent stopped at its account's limit, or is near it: what ran out and when it
    /// starts again, in words, and one button to carry on (blue for another of the agent's
    /// accounts, a ⌄ beside it when there are several choices), then Not now. With another agent, or
    /// an account that can't resume the session, a second line says it's a new conversation.
    fn render_limit_offer(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let offer = self.limit_offer(tab, cx)?;
        let key = cell.id.key();
        let said = limits::said(&offer.from, &offer.limit, offer.used, offer.resets.as_deref());
        // In a narrow pane the buttons go short before the message wraps much: the strip's width is
        // the one it was drawn at last.
        let wide =
            LIMIT_STRIP_WIDTHS.with_borrow(|widths| widths.get(&key).is_none_or(|width| *width >= LIMIT_STRIP_WIDE));
        let carry_on = offer.to.first().cloned().map(|first| {
            let words = if wide { format!("Continue in {}", first.name) } else { "Continue".to_owned() };
            let tip = if first.resumes {
                format!("Continue in {}", first.name)
            } else {
                format!("Start a new conversation in {}", first.name)
            };
            let id = first.id.clone();
            chrome::button(("limit-continue", key), words, first.same_agent)
                .tooltip(crate::chrome::tip_saying(tip))
                .on_click(cx.listener(move |this, _, window, cx| this.continue_on(tab, &id, window, cx)))
        });
        let anew = offer.to.first().filter(|first| !first.resumes).map(|first| {
            div()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .child(format!("{} starts a new conversation and reads this folder's changes.", first.name))
        });
        let more = (offer.to.len() > 1).then(|| {
            div()
                .relative()
                .child(
                    chrome::icon_button(("limit-accounts", key), "chevron-down", true)
                        .tooltip(chrome::tip("Others that can continue"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.limit_offers.choosing =
                                if this.limit_offers.choosing == Some(tab) { None } else { Some(tab) };
                            cx.notify();
                        })),
                )
                .children(self.limit_choices(tab, &offer, cx))
        });
        let put_away = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.put_off_limit(tab, cx);
        });
        let not_now = if wide {
            chrome::quiet_button(("limit-dismiss", key), "Not now").on_click(put_away)
        } else {
            chrome::icon_button(("limit-dismiss", key), "x", true).tooltip(chrome::tip("Not now")).on_click(put_away)
        };
        let measure = gpui_kit::canvas(
            move |bounds, window, _| {
                let width = f32::from(bounds.size.width);
                let was = LIMIT_STRIP_WIDTHS.with_borrow_mut(|widths| widths.insert(key, width));
                if was.is_none_or(|was| (was >= LIMIT_STRIP_WIDE) != (width >= LIMIT_STRIP_WIDE)) {
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(
            limit_strip()
                // Words end with the header's ✕; an icon stands under it, with no inset.
                .when(wide, |strip| strip.pr(len(space::SPACE_1)))
                .child(measure)
                .child(div().flex_1().min_w_0().flex().flex_col().child(said).children(anew))
                .children(carry_on)
                .children(more)
                .child(not_now)
                .into_any_element(),
        )
    }

    /// The strip's ⌄ list, while it's open: who carries on in the same conversation, then who
    /// starts a new one. A spike opens it (`AKYBA_LIMIT_CHOICES=1`).
    fn limit_choices(&self, tab: TabId, offer: &LimitOffer, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.limit_offers.choosing != Some(tab) && std::env::var_os("AKYBA_LIMIT_CHOICES").is_none() {
            return None;
        }
        let mut facts = Vec::new();
        for (resumes, heading) in [(true, "Continue in"), (false, "New conversation, from this folder's changes")] {
            let choices: Vec<&CarryOn> = offer.to.iter().filter(|choice| choice.resumes == resumes).collect();
            if choices.is_empty() {
                continue;
            }
            facts.push(menu::Fact::heading(heading));
            for choice in choices {
                let (id, workspace) = (choice.id.clone(), cx.weak_entity());
                let mark = chrome::agent_mark(choice.agent, icon::SM, theme::color(color::INK_MUTED));
                facts.push(menu::Fact::new(mark, choice.name.clone()).act(move |window, cx| {
                    let _ = workspace.update(cx, |this, cx| this.continue_on(tab, &id, window, cx));
                }));
            }
        }
        let workspace = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = workspace.update(cx, |this, cx| {
                this.limit_offers.choosing = None;
                cx.notify();
            });
        };
        Some(menu::render("limit-offer-menu", None, facts, Vec::new(), |_, _, _| {}, dismiss, cx).into_any_element())
    }

    /// The pane's ⋯ lines for carrying on past its account's limit, the strip's choices again.
    fn limit_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let Some(offer) = self.limit_offer(tab, cx) else { return Vec::new() };
        offer
            .to
            .iter()
            .map(|choice| {
                let (id, workspace) = (choice.id.clone(), cx.weak_entity());
                let detail = if choice.resumes {
                    match offer.used {
                        Some(used) => format!("{} has used {used}% of its {}", offer.from, offer.limit),
                        None => format!("{} hit its {}", offer.from, offer.limit),
                    }
                } else {
                    "A new conversation, from this folder's changes".to_owned()
                };
                menu::Fact::new(faint("square-arrow-right"), format!("Continue in {}", choice.name)).detail(detail).act(
                    move |window, cx| {
                        let _ = workspace.update(cx, |this, cx| this.continue_on(tab, &id, window, cx));
                    },
                )
            })
            .collect()
    }

    /// A divider between rows or cells: the grid's gap, draggable. A double click makes its two
    /// neighbours the same size.
    fn render_divider(divider: GridDivider, vertical: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = match divider {
            GridDivider::Rows(index) => ("row-divider", index as u64),
            GridDivider::Cells(row, index) => ("cell-divider", row.key() * 1000 + index as u64),
        };
        div()
            .id(id)
            .flex_none()
            .when(vertical, |d| d.w(len(chrome::pane_gap())).h_full().cursor(CursorStyle::ResizeLeftRight))
            .when(!vertical, |d| d.h(len(chrome::pane_gap())).w_full().cursor(CursorStyle::ResizeUpDown))
            .on_drag(divider, |_, _, _, cx| cx.new(|_| DividerPreview))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() != 2 {
                    return;
                }
                match divider {
                    GridDivider::Rows(index) => {
                        let sizes: Vec<f32> = this.layout.rows.iter().map(|row| row.size).collect();
                        this.layout.resize_rows(&even_divider(&sizes, index));
                    }
                    GridDivider::Cells(row_id, index) => {
                        let Some(row) = this.layout.rows.iter().find(|row| row.id == row_id) else { return };
                        let sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
                        this.layout.resize_cells(row_id, &even_divider(&sizes, index));
                    }
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let maximized = self.layout.maximized;
        let row_sizes: Vec<f32> = self.layout.rows.iter().map(|row| row.size).collect();
        // As wide as the window, or wider when the panes would get too narrow to read; the window
        // then scrolls along it.
        let narrowest = self.grid_min_width(cx);
        let mut grid = div().id("grid").flex().flex_col().flex_none().w_full().min_w(px(narrowest)).on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<GridDivider>, _, cx| {
                if let GridDivider::Rows(index) = *event.drag(cx) {
                    let at =
                        f32::from(event.event.position.y - event.bounds.top()) / f32::from(event.bounds.size.height);
                    let sizes = move_divider(&row_sizes, index, at);
                    this.layout.resize_rows(&sizes);
                    cx.notify();
                }
            }),
        );
        // A maximised pane stands back from the edges, so what it covers reads as hidden, not gone.
        if maximized.is_some() {
            grid = grid.p(len(space::SPACE_6));
        }
        for (row_index, row) in self.layout.rows.iter().enumerate() {
            let shown: Vec<&Cell> = row.cells.iter().filter(|cell| maximized.is_none_or(|id| id == cell.id)).collect();
            if shown.is_empty() {
                continue;
            }
            if row_index > 0 && maximized.is_none() {
                grid = grid.child(Self::render_divider(GridDivider::Rows(row_index - 1), false, cx));
            }
            let row_id = row.id;
            let cell_sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
            let mut row_element =
                div().id(("row", row_id.key())).flex().min_h_0().flex_basis(relative(0.)).on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<GridDivider>, _, cx| {
                        if let GridDivider::Cells(dragged_row, index) = *event.drag(cx)
                            && dragged_row == row_id
                        {
                            let at = f32::from(event.event.position.x - event.bounds.left())
                                / f32::from(event.bounds.size.width);
                            let sizes = move_divider(&cell_sizes, index, at);
                            this.layout.resize_cells(row_id, &sizes);
                            cx.notify();
                        }
                    },
                ));
            row_element.style().flex_grow = Some(if maximized.is_some() { 1.0 } else { row.size });
            for (cell_index, cell) in shown.into_iter().enumerate() {
                if cell_index > 0 && maximized.is_none() {
                    row_element =
                        row_element.child(Self::render_divider(GridDivider::Cells(row_id, cell_index - 1), true, cx));
                }
                let mut cell_element =
                    div().relative().flex().min_w_0().flex_basis(relative(0.)).child(self.render_cell(cell, cx));
                cell_element.style().flex_grow = Some(if maximized.is_some() { 1.0 } else { cell.size });
                row_element = row_element.child(cell_element);
            }
            grid = grid.child(row_element);
        }
        let edges = self.render_hidden_calls(cx);
        div()
            .relative()
            .child(crate::tour::on_panel(crate::tour::GRID))
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id("grid-scroll")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    // A swipe that starts sideways stays sideways, so the terminals' own history
                    // doesn't drift while the grid moves, nor the grid while a history scrolls.
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.grid_scroll)
                    .child(grid),
            )
            .children(edges)
            .into_any_element()
    }

    /// How wide the grid must be at least so no pane is narrower than the setting asks: nothing
    /// while a pane is maximised or the setting squeezes them all in.
    fn grid_min_width(&self, cx: &gpui_kit::App) -> f32 {
        let columns = self.settings.terminal.narrowest_pane;
        if !self.settings.terminal.scroll_grid || columns == 0 || self.layout.maximized.is_some() {
            return 0.;
        }
        let across = self.layout.rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        let narrowest = f32::from(columns) * f32::from(akyba_terminal::element::cell_width(cx)) + PANE_FRAME;
        grid_scroll::content_width(0., across, narrowest, chrome::pane_gap())
    }

    /// Whether panes keep a readable width and the grid scrolls sideways, for its toggle.
    pub fn grid_scrolls(&self) -> bool {
        self.settings.terminal.scroll_grid
    }

    /// Turns the sideways-scrolling grid on or off; off, every pane is back in the window.
    fn toggle_grid_scroll(&mut self, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.terminal.scroll_grid = !settings.terminal.scroll_grid, cx);
        if !self.settings.terminal.scroll_grid {
            self.grid_motion = None;
            self.grid_scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// Where the grid's panes sit across it, from the window's width as last drawn and the layout
    /// as it is now, so a pane just added can be scrolled to before it's drawn.
    fn grid_geometry(&self, cx: &gpui_kit::App) -> GridGeometry {
        let viewport = f32::from(self.grid_scroll.bounds().size.width);
        let width = viewport.max(self.grid_min_width(cx));
        let max = (width - viewport).max(0.);
        let scroll = (-f32::from(self.grid_scroll.offset().x)).clamp(0., max);
        let gap = chrome::pane_gap();
        let mut panes = Vec::new();
        for row in &self.layout.rows {
            let sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
            let spans = grid_scroll::spans(&sizes, width, gap);
            panes.extend(row.cells.iter().map(|cell| cell.id).zip(spans));
        }
        GridGeometry { viewport, scroll, max, panes }
    }

    /// Scrolls the grid so the focused pane is wholly in sight, when it isn't.
    fn reveal_focused(&mut self, cx: &mut Context<Self>) {
        if let Some(focused) = self.layout.focused {
            self.reveal_pane(focused, cx);
        }
    }

    /// Scrolls the grid so `pane` is wholly in sight, when it isn't.
    fn reveal_pane(&mut self, pane: CellId, cx: &mut Context<Self>) {
        let geometry = self.grid_geometry(cx);
        let Some(span) = geometry.span_of(pane) else { return };
        if let Some(to) = grid_scroll::reveal(span, geometry.scroll, geometry.viewport, geometry.max) {
            self.glide_grid(to, cx);
        }
    }

    /// Moves the grid to `to` (how far scrolled) in a few quick frames, easing out.
    fn glide_grid(&mut self, to: f32, cx: &mut Context<Self>) {
        let from = -f32::from(self.grid_scroll.offset().x);
        if (to - from).abs() < 1. {
            self.grid_motion = None;
            return;
        }
        let handle = self.grid_scroll.clone();
        self.grid_motion = Some(cx.spawn(async move |this, cx| {
            for step in 1..=GLIDE_STEPS {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let progress = f32::from(step) / f32::from(GLIDE_STEPS);
                let eased = 1. - (1. - progress).powi(3);
                handle.set_offset(point(px(-(from + (to - from) * eased)), handle.offset().y));
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    /// What a pane would light its ring for, when it's out of sight: orange while an agent in it
    /// waits for you (seen or not, it's still stuck), green for a turn that ended unseen.
    fn pane_call(&self, cell: &Cell, cx: &gpui_kit::App) -> Option<AgentState> {
        let states: Vec<(TabId, AgentState)> = cell.tabs.iter().map(|tab| (*tab, self.tab_state(*tab, cx))).collect();
        let waiting = states.iter().any(|(tab, state)| {
            *state == AgentState::NeedsYou || (*state == AgentState::Error && self.unseen.contains(tab))
        });
        if waiting {
            return Some(AgentState::NeedsYou);
        }
        states
            .iter()
            .any(|(tab, state)| *state == AgentState::YourTurn && self.unseen.contains(tab))
            .then_some(AgentState::YourTurn)
    }

    /// The grid's edges lit for agents scrolled out of sight past them, orange before green; a
    /// click shows the nearest of them.
    fn render_hidden_calls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.layout.maximized.is_some() {
            return Vec::new();
        }
        let geometry = self.grid_geometry(cx);
        if geometry.max <= 0. {
            return Vec::new();
        }
        // For each side: the most urgent call, and the nearest pane making it.
        let mut calls: [Option<(AgentState, CellId, f32)>; 2] = [None, None];
        for row in &self.layout.rows {
            for cell in &row.cells {
                let Some(span) = geometry.span_of(cell.id) else { continue };
                let Some(side) = grid_scroll::hidden_side(span, geometry.scroll, geometry.viewport) else { continue };
                let Some(call) = self.pane_call(cell, cx) else { continue };
                let (slot, distance) = match side {
                    Side::Left => (0, geometry.scroll - span.right),
                    Side::Right => (1, span.left - geometry.scroll - geometry.viewport),
                };
                let better = calls[slot].is_none_or(|(held, _, held_distance)| {
                    let urgent = call == AgentState::NeedsYou;
                    let held_urgent = held == AgentState::NeedsYou;
                    (urgent && !held_urgent) || (urgent == held_urgent && distance < held_distance)
                });
                if better {
                    calls[slot] = Some((call, cell.id, distance));
                }
            }
        }
        calls
            .into_iter()
            .enumerate()
            .filter_map(|(slot, call)| call.map(|(state, cell, _)| (slot == 1, state, cell)))
            .map(|(right, state, cell)| {
                let tip = if state == AgentState::NeedsYou {
                    "Show the agent waiting for you"
                } else {
                    "Show the agent that finished"
                };
                chrome::edge_glow(if right { "edge-right" } else { "edge-left" }, right, state_color(state))
                    .tooltip(chrome::tip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.update_layout(window, cx, |layout| layout.focus_cell(cell));
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// Which panels are on screen (none while a pane is maximised, as it covers them all), for
    /// their toggles in the status bar: the sidebar, the editor, and the tickets when a tracker is
    /// connected.
    pub fn panels_shown(&self) -> (bool, bool, Option<bool>) {
        let panels = self.panels.on_screen(self.covered());
        let right = self.tracker.connected() || self.simulator_tab_applies();
        (panels.sidebar, panels.editor, right.then_some(panels.tickets))
    }

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut states: Vec<AgentState> = self.terminals.values().map(|view| view.read(cx).state).collect();
        // Linked Macs' agents count too: one place says who needs you, wherever they run.
        states.extend(crate::machines::states(cx));
        let count = |wanted: &[AgentState]| states.iter().filter(|state| wanted.contains(state)).count();
        let summary = [
            (count(&[AgentState::NeedsYou, AgentState::Error]), AgentState::NeedsYou, "need you"),
            (count(&[AgentState::YourTurn]), AgentState::YourTurn, "your turn"),
            (count(&[AgentState::Working]), AgentState::Working, "working"),
        ];
        // The title bar is drawn by Akyba, so the empty parts of it pass a double-click on to
        // macOS, which zooms or minimizes as System Settings says.
        let empty = |id: &'static str| {
            div().id(id).h_full().on_click(|event: &ClickEvent, window, _| {
                if event.click_count() == 2 {
                    window.titlebar_double_click();
                }
            })
        };
        // Controls live in tracks, as everywhere: the panel toggles on the left, what the agents
        // are doing on the right, then the one primary action.
        let live: Vec<(usize, AgentState, &str)> = summary.into_iter().filter(|(n, _, _)| *n > 0).collect();
        let (tabs, tabs_width) = self.render_repo_tabs(cx);
        // In a window too narrow for everything the counts are a square and a number.
        let words = akyba_core::titlebar::counts_in_words(
            window.viewport_size().width.into(),
            TITLEBAR_REST,
            tabs_width,
            live.len(),
            COUNT_WIDTH,
        );
        let activity = (!live.is_empty()).then(|| {
            let mut track = chrome::track();
            for (index, (n, state, label)) in live.into_iter().enumerate() {
                if index > 0 {
                    track = track.child(chrome::track_separator());
                }
                track = track.child(
                    chrome::track_item(label, false)
                        .h(len(titlebar_control()))
                        .px(len(space::SPACE_3))
                        .when(state == AgentState::Working, |item| {
                            item.bg(theme::color(color::BLUE_VIVID).opacity(0.14))
                        })
                        // In light the words are ink and the square says the state; in dark they're its colour.
                        .text_color(theme::word(chrome::state_token(state)))
                        .child(status_dot(state))
                        .child(match (words, label) {
                            (false, _) => n.to_string(),
                            (true, "need you") if n == 1 => "1 needs you".to_owned(),
                            (true, _) => format!("{n} {label}"),
                        })
                        .when(state == AgentState::Working, |item| {
                            item.tooltip(chrome::tip_for("Go to the next agent that needs you", NextAttention))
                                .on_click(cx.listener(|this, _, window, cx| this.next_attention(window, cx)))
                        })
                        .when(state != AgentState::Working, |item| {
                            item.tooltip(chrome::tip("What each agent waits for: answer or go to it")).on_click(
                                cx.listener(|_, _, window, cx| {
                                    crate::queue_view::open(cx.weak_entity(), window, cx);
                                }),
                            )
                        }),
                );
            }
            // The counts stand bare, as the tabs do, as tall as them.
            track.p_0().bg(gpui_kit::transparent_black())
        });
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(len(TITLEBAR_HEIGHT))
            // No padding of its own on the right: the window's gutter alone, so New agent's edge
            // lines up with the cards' below it.
            .child(empty("titlebar-lights").flex_none().w(len(TRAFFIC_LIGHTS_WIDTH)))
            // The repos, as a browser's tabs, then where the one showing works. The panels'
            // toggles and Settings are in the status bar, at the window's foot.
            // The tabs stand bare, each over its own bar, a little way from the window's buttons.
            // They alone shrink: those that don't fit scroll, and what's after them stays.
            .child(
                div()
                    .relative()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .ml(len(space::SPACE_3))
                    .gap(len(space::SPACE_2))
                    .child(tabs)
                    .child(Self::render_add_repo(cx))
                    .child(crate::tour::target("tabs")),
            )
            .child(empty("titlebar-middle").flex_1())
            .children(
                activity.map(|counts| div().relative().flex_none().child(counts).child(crate::tour::target("counts"))),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(Self::render_automations_button(cx))
                    .child(crate::tour::target("automations")),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.render_new_agent(cx))
                    .child(crate::tour::on_control("new-agent")),
            )
    }

    /// Automations, beside New agent: their way in from the window, with an orange dot while one
    /// that's on missed its last run (Akyba wasn't open), as the dialog's list says "missed".
    fn render_automations_button(cx: &mut Context<Self>) -> impl IntoElement {
        let missed = crate::routines_view::missed();
        chrome::icon_button("automations", "calendar-clock", true)
            .relative()
            .size(len(titlebar_control()))
            .tooltip(chrome::tip_for(
                if missed { "Automations: one missed its last run" } else { "Automations" },
                ShowRoutines,
            ))
            .when(missed, |button| {
                button.child(
                    chrome::pill(
                        div()
                            .absolute()
                            .top(len(space::SPACE_1))
                            .right(len(space::SPACE_1))
                            .size(px(akyba_design::size::DOT)),
                    )
                    .bg(state_color(AgentState::NeedsYou)),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| {
                let folder = this.focused_checkout(cx);
                let repos = this.repos().to_vec();
                crate::routines_view::open(cx.weak_entity(), folder, repos, window, cx);
            }))
    }

    /// New terminals come from each pane's ⋯ (and ⌘N), repos from the ＋ after them. Starting an
    /// agent on new work, named or from a ticket, is the one primary action; its shortcut is in its
    /// tooltip, to keep the bar short. Its arrow holds the other ways to start agents: several at
    /// once, again, on a schedule.
    fn render_new_agent(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // As tall as the tabs beside it.
        let height = len(titlebar_control());
        // A part of the button, with no fill of its own: like the primary button, it doesn't light
        // up under the pointer, so the gradient stays whole. The arrow looks pressed while its menu
        // is open.
        let part = |id: &'static str| div().id(id).flex().items_center().h(height).cursor_pointer();
        let open = self.open_menu == Some(OpenMenu::NewAgent);
        let more = part("new-agent-more")
            .px(len(space::SPACE_2))
            .rounded_r(theme::corner(radius::RADIUS_MD))
            .when(open, |part| part.bg(theme::tone(tone::SEPARATOR)))
            .child(chrome::icon("chevron-down", icon::MD, chrome::primary_ink()))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::NewAgent, cx)));
        chrome::primary_surface(div())
            .flex()
            .items_center()
            .h(height)
            .rounded(theme::corner(radius::RADIUS_MD))
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            .child(
                part("new-agent")
                    .px(len(space::SPACE_3))
                    .rounded_l(theme::corner(radius::RADIUS_MD))
                    .child("New agent")
                    .on_click(cx.listener(|this, _, window, cx| {
                        ticket_picker::open(cx.weak_entity(), this.tracker.connected(), window, cx);
                    })),
            )
            .child(div().flex_none().w(px(1.)).h(px(12.)).bg(chrome::primary_ink().opacity(0.3)))
            .child(self.with_menu(OpenMenu::NewAgent, more, cx))
    }

    /// The selected repo's groups, atop the sidebar: its Ungrouped first, then the groups made, each
    /// with its agents' states and how many panes it has. Picking one shows its panes alone; under
    /// the pointer, a group's ⋯ renames or deletes it (its panes go to Ungrouped), and a group
    /// is dragged to another place in the list.
    fn render_groups(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        let groups: Vec<(PathBuf, Vec<AgentState>)> = self
            .groups_of(&self.project)
            .into_iter()
            .map(|group| {
                let grid = if group == self.page { Some(&self.layout) } else { self.pages.get(&group) };
                let tabs: Vec<TabId> = grid.into_iter().flat_map(Layout::tabs).collect();
                let states = tabs.iter().map(|tab| self.tab_state(*tab, cx)).collect();
                (group, states)
            })
            .collect();
        let digits = akyba_core::agent_state::count_digits(groups.iter().map(|(_, states)| states.as_slice()));
        let count = groups.len();
        for (index, (group, states)) in groups.into_iter().enumerate() {
            let selected = group == self.page;
            let ungrouped = group == self.project;
            let name = self.group_name(&group);
            let marks = state_summary(&states, digits, cx);
            let hover = gpui_kit::SharedString::from(format!("group-{index}"));
            let open = self.open_menu == Some(OpenMenu::Group(index));
            // Ungrouped's ⋯ holds only Sort panes by state.
            let ends = chrome::group_row_ends(index, count);
            let actions = Some(self.group_more(index, (&hover, selected), ends, cx));
            let picked = group.clone();
            let row = chrome::group_row(("group", index), selected, ends);
            rows.push(
                self.draggable_group(row, index, &name, cx)
                    // Its menu open, it stays lit as under the pointer.
                    .when(open && !selected, |row| row.bg(theme::fill_hover()))
                    .group(hover.clone())
                    .child(chrome::icon(
                        if ungrouped { "inbox" } else { "layers" },
                        icon::SM,
                        theme::color(color::INK_MUTED),
                    ))
                    .relative()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    // The agents' states, each with its count, at the right of every row; a group's
                    // ⋯ takes their place under the pointer, and while its menu is open.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .group_hover(hover.clone(), gpui_kit::Styled::invisible)
                            .when(open, gpui_kit::Styled::invisible)
                            .child(marks),
                    )
                    .children(actions)
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to_group(picked.clone(), window, cx))),
            );
        }
        let open = self.section_open("groups");
        let add = chrome::icon_button("new-group", "plus", true).tooltip(chrome::tip("New group")).on_click(
            cx.listener(|_, _, window, cx| {
                cx.stop_propagation();
                Self::ask_group_name(String::new(), Self::go_to_group, window, cx);
            }),
        );
        let header =
            chrome::section_header("groups-header", open, "Groups", theme::color(color::INK_MUTED), Some(rows.len()))
                .child(div().flex_1())
                .child(add)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_section("groups", cx)));
        chrome::group_list(header, open.then_some(rows)).into_any_element()
    }

    /// Asks for a group's new name.
    fn ask_rename_group(group: PathBuf, old: String, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        crate::files_view::ask_name("Rename group", String::new(), old, "Rename", window, cx, move |typed, _, cx| {
            let name = akyba_core::groups::name(&typed).ok_or("Give the group a name.")?;
            let _ = weak.update(cx, |this, cx| this.rename_group(&group, name, cx));
            Ok(())
        });
    }

    /// Each linked Mac's repos after this Mac's, as a group of their own: a divider, the Mac's
    /// name under its mark, then its repos as tabs like these (Machines).
    fn render_machine_tabs(&self, tabs: &mut RepoTabs, cx: &mut Context<Self>) {
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return };
        let groups: Vec<(u64, String, Vec<RemoteTab>)> = machines
            .list
            .iter()
            .map(|machine| {
                let repos = machine
                    .repos
                    .iter()
                    .map(|repo| {
                        let states: Vec<AgentState> = machine
                            .panes
                            .iter()
                            .filter(|pane| pane.repo == repo.id)
                            .map(akyba_core::phone::remote::Pane::state)
                            .collect();
                        let waiting = [AgentState::NeedsYou, AgentState::YourTurn]
                            .into_iter()
                            .find(|state| states.contains(state));
                        RemoteTab { id: repo.id.clone(), name: repo.name.clone(), waiting, away: false }
                    })
                    .collect::<Vec<_>>();
                // The repo showing, while its Mac is away and lists nothing: kept, marked as away,
                // until that Mac is back or you leave it.
                let mut repos = repos;
                if let Some((_, id)) = self.remote.as_ref().filter(|(key, _)| *key == machine.key)
                    && !repos.iter().any(|repo| repo.id == *id)
                {
                    let name = id.trim_end_matches('/').rsplit('/').next().unwrap_or(id).to_owned();
                    repos.push(RemoteTab { id: id.clone(), name, waiting: None, away: true });
                }
                (machine.key, machine.saved.name.clone(), repos)
            })
            .collect();
        for (key, name, repos) in groups {
            if repos.is_empty() {
                continue;
            }
            // The Mac's name is a label, not a control: nothing happens on it, so no hover.
            tabs.add(20., false, div().flex_none().ml(len(space::SPACE_2)).child(chrome::track_separator()));
            tabs.add(
                akyba_core::titlebar::tab_width(&name, true),
                false,
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_1))
                    .h(len(titlebar_control()))
                    .pl(len(space::SPACE_2))
                    .pr(len(space::SPACE_1))
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_FAINT))
                    .child(chrome::icon("monitor", icon::XS, theme::color(color::INK_FAINT)))
                    .child(name.clone()),
            );
            for (index, RemoteTab { id, name: repo_name, waiting, away }) in repos.into_iter().enumerate() {
                let selected = self.remote.as_ref().is_some_and(|(machine, repo)| *machine == key && *repo == id);
                let tip = if away {
                    format!("{repo_name} on {name}, which is away")
                } else {
                    format!("{repo_name} on {name}")
                };
                tabs.add(
                    akyba_core::titlebar::tab_width(&repo_name, waiting.is_some() || away),
                    selected,
                    chrome::tab(("machine-repo", key * 1000 + index as u64), selected)
                        .h(len(titlebar_control()))
                        .px(len(space::SPACE_3))
                        .text_color(theme::color(if away {
                            color::INK_FAINT
                        } else if selected {
                            color::INK
                        } else {
                            color::INK_MUTED
                        }))
                        .when_some(waiting, |item, state| item.child(status_dot(state)))
                        .when(away, |item| {
                            item.gap(len(space::SPACE_1)).child(chrome::icon(
                                "moon",
                                icon::XS,
                                theme::color(color::INK_FAINT),
                            ))
                        })
                        .child(repo_name)
                        .tooltip(crate::chrome::tip_saying(tip))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.select_remote(key, id.clone(), window, cx)),
                        ),
                );
            }
        }
    }

    /// A linked Mac's repo where this Mac's grid would be: its panes in rows of up to three, each
    /// live, its header saying which Mac it runs on (Machines).
    fn render_remote_grid(&self, key: u64, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(machine) = crate::machines::get(key, cx) else {
            return remote_note("That Mac isn't linked any more.");
        };
        let name = machine.saved.name.clone();
        let mut panes: Vec<(akyba_core::phone::remote::Pane, Option<Entity<TerminalView>>)> = machine
            .panes
            .iter()
            .filter(|pane| pane.repo == repo && pane.group == self.remote_group)
            .map(|pane| (pane.clone(), machine.terminal(&pane.id)))
            .collect();
        // Under the pane in front, else the first.
        let mut words = self.linked_words.as_ref().map(|(words, _)| words.clone());
        if panes.is_empty() {
            if let Some(words) = words {
                return remote_note(&words);
            }
            return remote_note(&match &machine.standing {
                akyba_core::machines::Standing::Linked => format!("No terminals open in this group on {name}."),
                standing => crate::machines::standing_words(&name, standing),
            });
        }
        if let Some(alone) = &self.remote_maximized
            && panes.iter().any(|(pane, _)| pane.id == *alone)
        {
            panes.retain(|(pane, _)| pane.id == *alone);
        }
        let front = self.remote_keyboard.clone().or_else(|| self.remote_clicked(cx));
        let front = front.filter(|front| panes.iter().any(|(pane, _)| pane.id == *front));
        let front = front.unwrap_or_else(|| panes[0].0.id.clone());
        let gap = len(chrome::pane_gap());
        let mut grid = div().size_full().flex().flex_col().gap(gap);
        let mut panes = panes.into_iter().peekable();
        while panes.peek().is_some() {
            let mut cells = div().flex().flex_1().min_h_0().gap(gap);
            for (pane, terminal) in panes.by_ref().take(REMOTE_ACROSS) {
                let said = if pane.id == front { words.take() } else { None };
                cells = cells.child(self.render_remote_pane(key, &name, &pane, terminal, said, cx));
            }
            grid = grid.child(cells);
        }
        grid.into_any_element()
    }

    /// One of a linked Mac's panes: its state and name, the Mac's mark and name, its ⋯ and ×, then
    /// its terminal.
    fn render_remote_pane(
        &self,
        key: u64,
        machine: &str,
        pane: &akyba_core::phone::remote::Pane,
        terminal: Option<Entity<TerminalView>>,
        words: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = pane.state();
        let keyboard = self.remote_keyboard.as_ref() == Some(&pane.id);
        let ring = match state {
            AgentState::NeedsYou | AgentState::Error => chrome::glow_color(shadow::GLOW_NEEDS_YOU),
            AgentState::YourTurn => chrome::glow_color(shadow::GLOW_YOUR_TURN),
            _ if keyboard => Some(chrome::keyboard_ring()),
            AgentState::Working => chrome::glow_color(shadow::GLOW_WORKING),
            _ => None,
        };
        // Its conversation, unless that Mac's Akyba sends none: then its terminal, as before.
        let conversation =
            self.remote_conversations.get(&(key, pane.id.clone())).filter(|view| !view.read(cx).unsupported()).cloned();
        let which = OpenMenu::RemotePane(remote_menu_id(&pane.id));
        let permission = pane.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission");
        let id = pane.id.clone();
        let (for_menu, for_close, for_click) = (pane.id.clone(), pane.id.clone(), pane.id.clone());
        let id_key = remote_menu_id(&id);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(TAB_HEIGHT))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(len(6.))
                    .pl(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .text_color(theme::color(color::INK))
                    .child(status_dot(state))
                    .child(div().min_w_0().truncate().child(pane.name.clone()))
                    // The Mac it runs on, as a tag after its name, with the Mac's mark.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(len(space::SPACE_1))
                            .child(chrome::icon("monitor", icon::XS, theme::color(color::INK_FAINT)))
                            .child(chrome::tag(machine.to_owned())),
                    ),
            )
            .child(
                self.with_menu(
                    which,
                    chrome::icon_button(("remote-pane-menu", id_key), "ellipsis", true)
                        .when(self.open_menu == Some(which), |button| button.bg(theme::fill_pressed()))
                        .tooltip(chrome::tip("This pane: answer its agent, maximise it, close it"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remote_pane = Some((for_menu.clone(), permission));
                            this.toggle_menu(which, cx);
                        })),
                    cx,
                ),
            )
            .child(
                chrome::corner_button(("remote-close-pane", id_key), "x", false)
                    .tooltip(chrome::tip("Close this terminal"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remote_pane = Some((for_close.clone(), permission));
                        this.close_remote(&for_close, window, cx);
                    })),
            );
        chrome::ringed_panel(ring)
            .flex_1()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.remote_pane = Some((for_click.clone(), permission));
                    cx.notify();
                }),
            )
            .child(header)
            .child(match conversation {
                // Conversation mode, from what that Mac sends: one inset from every wall.
                Some(conversation) => chrome::well().p(len(space::SPACE_3)).child(conversation),
                None => chrome::well()
                    .pt(len(space::SPACE_3))
                    .pl(len(space::SPACE_4))
                    .pr(len(space::SPACE_2))
                    .pb(len(space::SPACE_1))
                    .children(terminal),
            })
            .children(render_transfer(key, &pane.id, cx))
            .children(words.map(|words| {
                let put_away = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.linked_words = None;
                    cx.notify();
                });
                strip("linked-words", div().child(words), "Dismiss", put_away)
            }))
            .into_any_element()
    }

    /// A linked Mac's repo's header, as this Mac's: its name with the Mac's after it, faint, its
    /// branch, and its ⋯ with what applies there.
    fn render_remote_header(&self, key: u64, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let machine = crate::machines::get(key, cx);
        let mac = machine.as_ref().map(|machine| machine.saved.name.clone()).unwrap_or_default();
        let name = machine
            .as_ref()
            .and_then(|machine| machine.repos.iter().find(|known| known.id == repo).map(|known| known.name.clone()))
            // That Mac is away: its folder's name.
            .unwrap_or_else(|| repo.rsplit('/').next().unwrap_or(repo).to_owned());
        let more = self.with_menu(
            OpenMenu::Repo,
            chrome::corner_button("repo-menu", "ellipsis", self.open_menu == Some(OpenMenu::Repo))
                .tooltip(chrome::tip("This repository: new files, terminals and groups"))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::Repo, cx))),
            cx,
        );
        // Its branch below, as this Mac's; where it is on that Mac over the name.
        let branch = self.linked.as_ref().and_then(|linked| linked.branch.clone()).unwrap_or_default();
        let tip = format!("{repo} on {mac}");
        chrome::sidebar_header_tagged(&name, Some(&mac), &branch, Some(tip), div().flex().items_center().child(more))
            .into_any_element()
    }

    /// Asks for a new name for a linked Mac's group, and has that Mac rename it.
    fn ask_rename_remote_group(key: u64, group: String, old: String, window: &mut Window, cx: &mut Context<Self>) {
        crate::files_view::ask_name("Rename group", String::new(), old, "Rename", window, cx, move |typed, _, cx| {
            let name = akyba_core::groups::name(&typed).ok_or("Give the group a name.")?;
            crate::machines::tell(
                key,
                &akyba_core::phone::protocol::FromPhone::RenameGroup { group: group.clone(), name },
                cx,
            );
            Ok(())
        });
    }

    /// A group's ⋯, the `index`th line of the list, over its marks under the pointer and while its
    /// menu is open: Rename and Delete, and on this Mac Sort panes by state (Ungrouped's has only that).
    fn group_more(
        &self,
        index: usize,
        (hover, selected): (&gpui_kit::SharedString, bool),
        ends: (gpui_kit::Pixels, gpui_kit::Pixels),
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let which = OpenMenu::Group(index);
        let open = self.open_menu == Some(which);
        let button = chrome::icon_button(("group-menu", index), "ellipsis", true)
            .tooltip(chrome::tip(if index == 0 { "Sort panes by state" } else { "This group: rename, sort or delete" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(which, cx);
            }));
        chrome::group_row_end(hover.clone(), selected, ends)
            .when(open, gpui_kit::Styled::visible)
            .child(self.with_menu(which, button, cx))
    }

    /// A line of the Groups list, the `index`th, taking groups dragged onto it: a group dragged
    /// there takes its place, a line showing on the side it goes. A group's own line can be dragged
    /// (Ungrouped's can't: it stays first); a group dropped on Ungrouped goes first after it.
    fn draggable_group(
        &self,
        row: gpui_kit::Stateful<gpui_kit::Div>,
        index: usize,
        name: &str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        if !self.groups_reorder(cx) {
            return row;
        }
        let row = row
            .drag_over::<DraggedGroup>(move |style, dragged, _, _| {
                // Ink, as the keyboard's ring: blue means an agent at work.
                let line = theme::color(color::INK);
                // Down the list it lands under this line; up the list, over it.
                if index == 0 || dragged.index < index {
                    style.border_b_2().border_color(line)
                } else if dragged.index > index {
                    style.border_t_2().border_color(line)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedGroup, _, cx| {
                let to = index.saturating_sub(1);
                if let Some(from) = dragged.index.checked_sub(1) {
                    this.move_listed_group_to(from, to, cx);
                }
            }));
        if index == 0 {
            return row;
        }
        let dragged = DraggedGroup { index, name: name.to_owned() };
        row.on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
    }

    /// A linked Mac's repo's groups, as this Mac's are drawn: Ungrouped and each group, the agents'
    /// states and how many panes; a click shows the group's panes. New, Rename and Delete change
    /// them there.
    fn render_remote_groups(&self, key: u64, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(machine) = crate::machines::get(key, cx) else { return div().into_any_element() };
        let panes: Vec<akyba_core::phone::remote::Pane> =
            machine.panes.iter().filter(|pane| pane.repo == repo).cloned().collect();
        let known = machine.repos.iter().find(|known| known.id == repo).cloned();
        let mut groups: Vec<(Option<String>, String)> = vec![(None, "Ungrouped".to_owned())];
        groups.extend(
            known.into_iter().flat_map(|known| known.groups.into_iter()).map(|group| (Some(group.id), group.name)),
        );
        let mut rows = Vec::new();
        let groups: Vec<(Option<String>, String, Vec<AgentState>)> = groups
            .into_iter()
            .map(|(group, name)| {
                let states = panes
                    .iter()
                    .filter(|pane| pane.group == group)
                    .map(akyba_core::phone::remote::Pane::state)
                    .collect();
                (group, name, states)
            })
            .collect();
        let digits = akyba_core::agent_state::count_digits(groups.iter().map(|(_, _, states)| states.as_slice()));
        let count = groups.len();
        for (index, (group, name, states)) in groups.into_iter().enumerate() {
            let ungrouped = group.is_none();
            let selected = self.remote_group == group;
            let hover = gpui_kit::SharedString::from(format!("remote-group-{index}"));
            let open = self.open_menu == Some(OpenMenu::Group(index));
            let ends = chrome::group_row_ends(index, count);
            let actions = group.as_ref().map(|_| self.group_more(index, (&hover, selected), ends, cx));
            let picked = group.clone();
            let row = chrome::group_row(("remote-group", index), selected, ends);
            rows.push(
                self.draggable_group(row, index, &name, cx)
                    // Its menu open, it stays lit as under the pointer.
                    .when(open && !selected, |row| row.bg(theme::fill_hover()))
                    .group(hover.clone())
                    .child(chrome::icon(
                        if ungrouped { "inbox" } else { "layers" },
                        icon::SM,
                        theme::color(color::INK_MUTED),
                    ))
                    .relative()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .when(!ungrouped, |column| column.group_hover(hover.clone(), gpui_kit::Styled::invisible))
                            .when(open, gpui_kit::Styled::invisible)
                            .child(state_summary(&states, digits, cx)),
                    )
                    .children(actions)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_remote_group(picked.clone(), window, cx);
                    })),
            );
        }
        let open = self.section_open("groups");
        let add = chrome::icon_button("new-remote-group", "plus", true).tooltip(chrome::tip("New group")).on_click(
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.ask_remote_group(window, cx);
            }),
        );
        let header =
            chrome::section_header("groups-header", open, "Groups", theme::color(color::INK_MUTED), Some(rows.len()))
                .child(div().flex_1())
                .child(add)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_section("groups", cx)));
        chrome::group_list(header, open.then_some(rows)).into_any_element()
    }

    /// For a spike: gives the linked repo's first pane the keyboard (`focus`), or opens its ⋯.
    pub fn spike_remote_pane(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let first = crate::machines::get(key, cx).and_then(|machine| {
            machine.panes.iter().find(|pane| pane.repo == repo).map(|pane| {
                (pane.id.clone(), pane.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission"))
            })
        });
        let Some((pane, permission)) = first else { return };
        if what == "close" {
            self.close_remote(&pane, window, cx);
            return;
        }
        if what == "new-agent" {
            crate::ticket_picker::open(cx.weak_entity(), false, window, cx);
            return;
        }
        if let Some(name) = what.strip_prefix("start:") {
            self.start_named(name, Some(crate::agent_choice::current(cx)), window, cx);
            return;
        }
        // `open:src/index.ts` opens one of its files; `changes` shows Changes and reviews the first.
        if let Some(path) = what.strip_prefix("open:") {
            let read = akyba_core::phone::protocol::FromPhone::ReadFile { root: repo, path: path.to_owned() };
            crate::machines::tell(key, &read, cx);
        } else if what == "changes" {
            self.review_first_change(cx);
        } else if what == "waiting" {
            crate::queue_view::open(cx.weak_entity(), window, cx);
        } else if what == "issues" {
            self.open_tickets(window, cx);
        } else if what == "repo-menu" {
            self.open_menu = Some(OpenMenu::Repo);
            cx.notify();
        } else if what == "menu" {
            self.remote_pane = Some((pane.clone(), permission));
            self.open_menu = Some(OpenMenu::RemotePane(remote_menu_id(&pane)));
            cx.notify();
        } else {
            self.focus_remote(key, &pane, window, cx);
        }
    }

    /// Gives one of a linked Mac's panes the keyboard.
    fn focus_remote(&mut self, key: u64, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = crate::machines::get(key, cx).and_then(|machine| machine.terminal(pane)) else { return };
        self.remember_remote_pane(pane, cx);
        window.focus(&terminal.focus_handle(cx), cx);
        cx.notify();
    }

    /// Makes one of the linked Mac's panes the one clicked last, which its menu's actions are for.
    fn remember_remote_pane(&mut self, pane: &str, cx: &gpui_kit::App) {
        let permission = self
            .remote
            .as_ref()
            .and_then(|(key, _)| crate::machines::get(*key, cx))
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .is_some_and(|known| known.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission"));
        self.remote_pane = Some((pane.to_owned(), permission));
    }

    /// The linked Mac's pane on screen whose terminal has the keyboard.
    fn remote_with_keyboard(&self, window: &Window, cx: &gpui_kit::App) -> Option<String> {
        let (key, _) = self.remote.as_ref()?;
        let machine = crate::machines::get(*key, cx)?;
        self.remote_shown(cx)
            .into_iter()
            .find(|pane| machine.terminal(pane).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx)))
    }

    /// A linked Mac's pane's ⋯: what can be done to it from here.
    fn menu_for_remote_pane(&self) -> Vec<menu::Item> {
        let permission = self.remote_pane.as_ref().is_some_and(|(_, permission)| *permission);
        let maximized = self.remote_pane.as_ref().is_some_and(|(pane, _)| self.remote_maximized.as_ref() == Some(pane));
        let mut items: Vec<menu::Item> = Vec::new();
        if permission {
            items.push(Some(("square-check", "Allow", Box::new(RemoteAllow))));
            items.push(Some(("square-x", "Don't allow", Box::new(RemoteDeny))));
            items.push(None);
        }
        items.push(Some((
            if maximized { "minimize-2" } else { "maximize-2" },
            if maximized { "Show every pane" } else { "Maximise the pane" },
            Box::new(RemoteMaximize),
        )));
        items.push(None);
        items.push(Some(("x", "Close the terminal", Box::new(RemoteClose))));
        items
    }

    /// What a linked Mac's pane's ⋯ does.
    fn remote_actions(root: gpui_kit::Div, linked: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        root.offer(linked, cx.listener(|this, _: &RemoteAllow, _, cx| this.answer_remote(true, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteDeny, _, cx| this.answer_remote(false, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteMaximize, _, cx| this.toggle_remote_maximized(cx)))
            .offer(
                linked,
                cx.listener(|this, _: &RemoteClose, window, cx| {
                    if let Some((pane, _)) = this.remote_pane.clone() {
                        this.close_remote(&pane, window, cx);
                    }
                }),
            )
            .offer(linked, cx.listener(|this, _: &RemoteNewGroup, window, cx| this.ask_remote_group(window, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteNewTerminal, _, cx| this.new_remote_terminal(cx)))
    }

    /// A new terminal in the linked Mac's repo, in the group showing.
    fn new_remote_terminal(&self, cx: &gpui_kit::App) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let group = self.remote_group.clone();
        let new = akyba_core::phone::protocol::FromPhone::NewPane { repo, agent: None, group, account: None };
        crate::machines::tell(key, &new, cx);
    }

    /// Asks for a new group's name in the linked Mac's repo showing, and makes it there.
    fn ask_remote_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, repo)) = self.remote.clone() else { return };
        crate::files_view::ask_name(
            "New group",
            String::new(),
            String::new(),
            "Create group",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::groups::name(&typed).ok_or("Give the group a name.")?;
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::NewGroup { repo: repo.clone(), name, pane: None },
                    cx,
                );
                Ok(())
            },
        );
    }

    /// Allows or refuses what the linked Mac's pane's agent asks.
    fn answer_remote(&mut self, allow: bool, cx: &mut Context<Self>) {
        let (Some((key, _)), Some((pane, _))) = (&self.remote, &self.remote_pane) else { return };
        crate::machines::tell(*key, &akyba_core::phone::protocol::FromPhone::Answer { pane: pane.clone(), allow }, cx);
    }

    fn toggle_remote_maximized(&mut self, cx: &mut Context<Self>) {
        let Some((pane, _)) = &self.remote_pane else { return };
        self.remote_maximized = if self.remote_maximized.as_ref() == Some(pane) { None } else { Some(pane.clone()) };
        cx.notify();
    }

    /// Closes the linked Mac's pane once the person says yes: its agent stops over there.
    fn close_remote(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((key, _)), pane) = (self.remote.clone(), pane.to_owned()) else { return };
        let Some(machine) = crate::machines::get(key, cx) else { return };
        let name = machine.saved.name.clone();
        let title = match machine.panes.iter().find(|known| known.id == pane) {
            Some(known) if known.agent.is_some() => format!("Close {}?", known.name),
            _ => "Close this pane?".to_owned(),
        };
        chrome::confirm(
            title,
            format!("What runs in it stops on {name}. Its files stay there as they are."),
            "Close",
            move |_, cx| {
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::ClosePane { pane: pane.clone() },
                    cx,
                );
            },
            window,
            cx,
        );
    }

    /// Shows a linked Mac's repo: its panes open here, sized for this Mac.
    pub fn select_remote(&mut self, machine: u64, repo: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote.as_ref().is_some_and(|(key, id)| *key == machine && *id == repo) {
            return;
        }
        self.leave_remote(cx);
        // The pane that had the keyboard isn't drawn now: the window's own focus takes it, so the
        // menu bar's and the shortcuts' actions still reach the workspace.
        window.focus(&self.focus, cx);
        crate::machines::show(machine, &repo, true, cx);
        let aside = self.linked_aside.iter().position(|linked| linked.machine == machine && linked.root == repo);
        self.linked = Some(match aside {
            Some(index) => self.linked_aside.swap_remove(index),
            None => Self::linked_root(machine, &repo, window, cx),
        });
        // Ungrouped, unless all its terminals are in groups: then the first one's.
        self.remote_group = crate::machines::get(machine, cx).and_then(|known| {
            let panes = || known.panes.iter().filter(|pane| pane.repo == repo);
            if panes().any(|pane| pane.group.is_none()) { None } else { panes().next()?.group.clone() }
        });
        self.remote = Some((machine, repo));
        // The pane clicked last was another repo's.
        self.remote_pane = None;
        self.remote_maximized = None;
        cx.notify();
    }

    /// The tree, changes and editor of a linked Mac's repo. A file picked in the tree is read
    /// there and opens in its editor; what that Mac says about the root reaches each view.
    fn linked_root(machine: u64, root: &str, window: &mut Window, cx: &mut Context<Self>) -> LinkedRoot {
        let files = cx.new(|cx| FilesView::linked(machine, root, cx));
        let changes = cx.new(|cx| ChangesView::linked(machine, root, cx));
        let editor = cx.new(|_| {
            let mut editor = EditorView::default();
            editor.link_to(machine, root);
            editor
        });
        let files_events = {
            let (editor, root) = (editor.clone(), root.to_owned());
            cx.subscribe_in(&files, window, move |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::Open(path) => {
                    let path = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().into_owned();
                    crate::machines::tell(
                        machine,
                        &akyba_core::phone::protocol::FromPhone::ReadFile { root: root.clone(), path },
                        cx,
                    );
                    this.show_editor();
                }
                FilesEvent::Changed(paths) => editor.update(cx, |editor, cx| editor.files_changed(paths, window, cx)),
                FilesEvent::GitChanged => {}
            })
        };
        let changes_events = {
            let editor = editor.clone();
            cx.subscribe_in(&changes, window, move |this, changes, event: &ChangesEvent, window, cx| match event {
                ChangesEvent::Open { files, scope, path } => {
                    let repo = changes.read(cx).repo().to_owned();
                    editor.update(cx, |editor, cx| editor.review(files.clone(), *scope, path, &repo, cx));
                    this.show_editor();
                    cx.notify();
                }
                ChangesEvent::Updated { files, scope } => {
                    editor.update(cx, |editor, cx| editor.refresh_review(files.clone(), *scope, cx));
                }
                // The agent working in the repo there resolves them: the pane clicked last, else its first.
                ChangesEvent::Resolve { .. } => {
                    if let Some(pane) = this.remote_target_pane(cx) {
                        crate::machines::tell(
                            machine,
                            &akyba_core::phone::protocol::FromPhone::ResolveConflicts { pane },
                            cx,
                        );
                    }
                    let _ = window;
                }
            })
        };
        // Review comments go to the agent working in the repo there, as a message.
        let editor_events = cx.subscribe_in(&editor, window, move |this, _, event: &SendToAgent, _, cx| {
            if let Some(pane) = this.remote_target_pane(cx) {
                let paste = akyba_core::phone::protocol::FromPhone::Paste {
                    pane,
                    text: event.message.clone(),
                    submit: true,
                    uploads: Vec::new(),
                };
                crate::machines::tell(machine, &paste, cx);
            }
        });
        let closes = cx.subscribe_in(&editor, window, |this, editor, event: &CloseFile, window, cx| {
            this.close_file(editor, event.0, window, cx);
        });
        let counted = cx.observe_in(&editor, window, |this, _, window, cx| this.count_unsaved(window, cx));
        let workspace = cx.weak_entity();
        let pull_requests =
            cx.new(|cx| crate::pull_requests_view::PullRequestsView::linked(workspace, machine, root, cx));
        let heard = crate::machines::listen(machine, root, cx);
        let of = root.to_owned();
        let news = cx.spawn_in(window, async move |this, cx| {
            while let Ok(news) = heard.recv().await {
                let handled = this.update_in(cx, |this, window, cx| this.linked_news(machine, &of, &news, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        });
        LinkedRoot {
            machine,
            root: root.to_owned(),
            files,
            changes,
            editor,
            pull_requests,
            branch: None,
            _events: [files_events, changes_events, editor_events, closes, counted],
            _news: news,
        }
    }

    /// What a linked Mac said about a repo, the one showing or one put aside with unsaved changes,
    /// handed to the view it's for.
    fn linked_news(
        &mut self,
        machine: u64,
        root: &str,
        news: &crate::machines::RootNews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::machines::RootNews;
        let is_it = |linked: &LinkedRoot| linked.machine == machine && linked.root == root;
        let shows = self.linked.as_ref().is_some_and(is_it);
        let known = self.linked.iter_mut().chain(&mut self.linked_aside);
        let Some(linked) = known.into_iter().find(|linked| is_it(linked)) else { return };
        let (files, changes, editor) = (linked.files.clone(), linked.changes.clone(), linked.editor.clone());
        let pull_requests = linked.pull_requests.clone();
        match news {
            RootNews::Listed { .. } | RootNews::Changed(_) => files.update(cx, |files, cx| files.heard(news, cx)),
            RootNews::Git(state) => {
                linked.branch.clone_from(&state.branch);
                changes.update(cx, |changes, cx| changes.heard(news, cx));
                editor.update(cx, |editor, cx| editor.linked_git(state, cx));
            }
            RootNews::Text { path, text, version } => {
                editor.update(cx, |editor, cx| {
                    editor.open_linked(machine, root, path, text.clone(), version.clone(), window, cx);
                });
                if shows {
                    self.show_editor();
                }
            }
            RootNews::Written { path, version, text } => editor.update(cx, |editor, cx| {
                editor.written_linked(root, path, version.clone(), text.clone(), window, cx);
            }),
            RootNews::Tickets(issues) => {
                if let Some(view) = self.tickets_view.clone().filter(|_| shows) {
                    view.update(cx, |view, cx| view.heard(issues, cx));
                }
            }
            RootNews::PullRequests(items, error) => {
                pull_requests.update(cx, |view, cx| view.heard(items, error.as_deref(), cx));
            }
            RootNews::Failed(message) => {
                editor.update(cx, |editor, cx| editor.linked_failed(message, cx));
                changes.update(cx, |changes, cx| changes.heard(news, cx));
            }
        }
        cx.notify();
    }

    /// The linked Mac's pane things for the repo go to: the one clicked last, else the repo's
    /// first in the group showing.
    fn remote_target_pane(&self, cx: &gpui_kit::App) -> Option<String> {
        if let Some((pane, _)) = &self.remote_pane {
            return Some(pane.clone());
        }
        let (key, repo) = self.remote.as_ref()?;
        let machine = crate::machines::get(*key, cx)?;
        machine.panes.iter().find(|pane| pane.repo == *repo).map(|pane| pane.id.clone())
    }

    /// Back to this Mac's repos: the other Mac's panes close here and are its own size again.
    fn leave_remote(&mut self, cx: &mut Context<Self>) {
        if let Some(linked) = self.linked.take() {
            if linked.editor.read(cx).unsaved(cx).is_empty() {
                let (machine, root) = (linked.machine, linked.root.clone());
                drop(linked);
                crate::machines::unlisten(machine, &root, cx);
            } else {
                // Its files wait there with their changes, and are asked about before Akyba quits.
                self.linked_aside.push(linked);
            }
        }
        if let Some((machine, repo)) = self.remote.take() {
            crate::machines::show(machine, &repo, false, cx);
            cx.notify();
        }
    }

    /// The window's repos, after the panel toggles in the title bar's one toolbar: the selected
    /// one raised, ✕ on hover to take one out (its panes join the one showing). The ＋ after them
    /// (`render_add_repo`) adds one. With them, about how wide they are.
    fn render_repo_tabs(&self, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let removable = self.projects.len() > 1;
        let mut tabs = RepoTabs::default();
        for (index, project) in self.projects.iter().enumerate() {
            let current = *project == self.project;
            let selected = current && self.remote.is_none();
            // A repo whose agents wait for you says so, as a browser tab's title does, selected or not:
            // the mark stays while it's true, so selecting a tab never changes any tab's width.
            let states: Vec<AgentState> = self
                .groups_of(project)
                .iter()
                .filter_map(|task| self.pages.get(task))
                .flat_map(Layout::tabs)
                // The grid of the current repo isn't among the pages put aside, even while a linked
                // Mac's repo shows over it.
                .chain(current.then(|| self.layout.tabs()).into_iter().flatten())
                .map(|tab| self.tab_state(tab, cx))
                .collect();
            let waiting = [AgentState::NeedsYou, AgentState::YourTurn].into_iter().find(|state| states.contains(state));
            let name = project.file_name().map_or_else(|| "/".to_owned(), |name| name.to_string_lossy().into_owned());
            let picked = project.clone();
            let removed = project.clone();
            let menu_for = project.clone();
            // Each tab its own hover group, so only the one under the mouse shows its ✕.
            let group = gpui_kit::SharedString::from(format!("repo-{index}"));
            tabs.add(
                akyba_core::titlebar::tab_width(&name, waiting.is_some()),
                selected,
                chrome::tab(("repo", index), selected)
                    .h(len(titlebar_control()))
                    .relative()
                    .group(group.clone())
                    .px(len(space::SPACE_3))
                    .text_color(theme::color(if selected { color::INK } else { color::INK_MUTED }))
                    .when_some(waiting, |item, state| item.child(status_dot(state)))
                    .child(name)
                    // On hover only, over the tab's end, so a hidden ✕ takes no room.
                    .when(removable, |item| {
                        item.child(chrome::tab_close(
                            group,
                            chrome::close_square(("remove-repo", index))
                                .tooltip(chrome::tip(
                                    "Close this repository here (its terminals move to the one showing)",
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_project(&removed, window, cx);
                                })),
                        ))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_project(picked.clone(), window, cx);
                    }))
                    // A right click offers the repo's actions, the repo showing first.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                            if this.project != menu_for || this.remote.is_some() {
                                this.select_project(menu_for.clone(), window, cx);
                            }
                            this.repo_menu_at = Some(event.position);
                            cx.notify();
                        }),
                    ),
            );
        }
        self.render_machine_tabs(&mut tabs, cx);
        // The tab showing comes into view when it's picked, and when the room or the tabs change.
        let room = self.tabs_scroll.bounds().size.width;
        if let Some(selected) = tabs.selected
            && self.tab_in_view.replace((selected, tabs.elements.len(), room)) != (selected, tabs.elements.len(), room)
        {
            self.tabs_scroll.scroll_to_item(selected);
        }
        let row = chrome::tab_row()
            .id("repo-tabs")
            .flex_shrink(1.)
            .min_w_0()
            .gap(len(space::SPACE_2))
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children(tabs.elements);
        (row.into_any_element(), tabs.width)
    }

    /// Adding a repo belongs with the repos, set apart so it doesn't read as one. Square: a track
    /// item is otherwise at least a full control wide.
    fn render_add_repo(cx: &mut Context<Self>) -> impl IntoElement {
        chrome::track_item("add-repo", false)
            .flex_none()
            .size(len(titlebar_control()))
            .min_w(len(titlebar_control()))
            .child(chrome::icon("plus", icon::SM, theme::color(color::INK_MUTED)))
            .tooltip(chrome::tip_for("Add repository", OpenProject))
            .on_click(cx.listener(|_, _, window, cx| Self::open_project(window, cx)))
    }

    /// Sidebar | (editor / grid) | tickets, with draggable dividers. The panels stay in the same
    /// place in the tree when toggled, so terminals never restart. A maximised pane covers them all.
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
        let switch = self.render_sidebar_switch(cx);
        let root = self.current_root();
        let (files, changes) = (root.files.clone(), root.changes.clone());
        // The tour's groups stop lights them alone.
        let groups = div().relative().child(self.render_groups(cx)).child(crate::tour::target("groups"));
        let content = match self.sidebar_tab {
            SidebarTab::Files => files.into_any_element(),
            SidebarTab::Changes => changes.into_any_element(),
        };
        let header = self.render_sidebar_header(cx);
        // The folder's files or changes, then the pull requests under them when gh is signed in.
        // Another Mac's repo shows its panes there instead: its files stay on that Mac.
        let sidebar = match (&self.remote, &self.linked) {
            (Some((machine, repo)), Some(linked)) => {
                let content = match self.sidebar_tab {
                    SidebarTab::Files => linked.files.clone().into_any_element(),
                    SidebarTab::Changes => linked.changes.clone().into_any_element(),
                };
                let header = self.render_remote_header(*machine, repo, cx);
                let groups = self.render_remote_groups(*machine, repo, cx);
                let below = self.pull_requests_section(linked.pull_requests.clone(), cx);
                chrome::sidebar(header, groups, switch, Some(content), Some(below))
            }
            _ => chrome::sidebar(header, groups, switch, Some(content), self.render_pull_requests_section(cx)),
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
                .child(resizable_panel().visible(!(panels.editor && editor_maximized)).child(
                    div().size_full().flex().flex_col().when(panels.editor, |grid| grid.pt(half_gap)).child(grid),
                )),
        );
        // The tickets panel joins the row only while it's shown: a hidden panel still counts in the
        // row's sizes, and the sidebar's handle then jumped as it was grabbed.
        let tickets = if panels.tickets { self.render_right_panel(window, cx) } else { None };
        let work = match tickets {
            Some(tickets) => h_resizable("work-and-tickets")
                .with_state(&self.panel_sizes.side)
                .with_handle_appearance(PanelSizes::handle("side-divider", &self.panel_sizes.side, 1, PanelSizes::SIDE))
                .child(resizable_panel().child(div().size_full().pr(half_gap).child(work)))
                .child(
                    resizable_panel().size(px(PanelSizes::SIDE)).size_range(px(240.)..px(520.)).child(
                        div().relative().size_full().pl(half_gap).child(
                            div().relative().size_full().child(tickets).child(crate::tour::on_panel("side-panel")),
                        ),
                    ),
                )
                .into_any_element(),
            None => work.into_any_element(),
        };
        div().flex_1().min_h_0().child(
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
                        .child(div().size_full().pr(half_gap).child(
                            div().relative().size_full().child(sidebar).child(crate::tour::on_panel("sidebar")),
                        )),
                )
                .child(resizable_panel().child(work)),
        )
    }

    /// The next agent that asks for you, after the one in front: this Mac's panes, then each linked
    /// Mac's, round again.
    fn next_attention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::queue_view::At;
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

    /// The linked Mac's panes in the group showing, in their order; none while this Mac's repos show.
    fn remote_panes(&self, cx: &gpui_kit::App) -> Vec<String> {
        let Some((key, repo)) = &self.remote else { return Vec::new() };
        let Some(machine) = crate::machines::get(*key, cx) else { return Vec::new() };
        let showing = |pane: &&akyba_core::phone::remote::Pane| pane.repo == *repo && pane.group == self.remote_group;
        machine.panes.iter().filter(showing).map(|pane| pane.id.clone()).collect()
    }

    /// Those on screen: all of the group's, or the one maximised.
    fn remote_shown(&self, cx: &gpui_kit::App) -> Vec<String> {
        let mut panes = self.remote_panes(cx);
        if let Some(alone) = self.remote_maximized.as_ref().filter(|alone| panes.contains(alone)) {
            panes.retain(|pane| pane == alone);
        }
        panes
    }

    /// The linked Mac's pane in front: the one with the keyboard, else the one clicked last, while
    /// it's on screen.
    fn remote_front(&self, window: &Window, cx: &gpui_kit::App) -> Option<String> {
        self.remote_with_keyboard(window, cx).or_else(|| self.remote_clicked(cx))
    }

    fn remote_clicked(&self, cx: &gpui_kit::App) -> Option<String> {
        let (clicked, _) = self.remote_pane.as_ref()?;
        self.remote_shown(cx).into_iter().find(|pane| pane == clicked)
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

    /// Shows one of the linked Mac's groups (none: its Ungrouped), its first pane in front.
    fn show_remote_group(&mut self, group: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_group = group;
        self.remote_maximized = None;
        // The keyboard leaves the pane put out of sight, also when the group has none to take it.
        window.focus(&self.focus, cx);
        if let (Some((key, _)), Some(first)) = (self.remote.clone(), self.remote_panes(cx).first()) {
            self.focus_remote(key, first, window, cx);
        }
        cx.notify();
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

    /// Says something under the linked Mac's pane in front for a few seconds.
    fn say_on_linked(&mut self, words: String, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |this, cx| {
                this.linked_words = None;
                cx.notify();
            });
        });
        self.linked_words = Some((words, hide));
        cx.notify();
    }
}

impl Workspace {
    /// Copy and paste: in the focused terminal, unless the keyboard is in a text field (the editor,
    /// a dialog's input), which gets them instead. ⌘V and ⌘C reach Akyba first, through the Edit
    /// menu, so without this a token pasted into `.env` would be typed into the agent's pane.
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
        crate::best_of_view::start(cx.weak_entity(), &repo, window, cx);
    }

    /// Compare attempts for the repo showing; a linked Mac's are read there.
    fn compare_attempts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            crate::best_of_view::compare_linked(cx.weak_entity(), key, repo, window, cx);
            return;
        }
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        crate::best_of_view::compare(cx.weak_entity(), repo, window, cx);
    }

    /// The palettes, and the views the command palette opens by name.
    #[expect(clippy::too_many_lines, reason = "the actions, one after the other")]
    fn palette_actions(element: gpui_kit::Div, linked: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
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
                cx.listener(|this, _: &crate::files_view::NewFile, window, cx| this.ask_new(false, window, cx)),
            )
            .offer(
                linked,
                cx.listener(|this, _: &crate::files_view::NewFolder, window, cx| this.ask_new(true, window, cx)),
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
                    this.on_simulator(cx, crate::simulator_view::SimulatorView::home);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SimulatorLock, _, cx| {
                    this.on_simulator(cx, crate::simulator_view::SimulatorView::lock);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SimulatorScreenshot, _, cx| {
                    this.on_simulator(cx, crate::simulator_view::SimulatorView::screenshot);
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
                    crate::teach_view::open(cx.weak_entity(), checkout, asked, window, cx);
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
                        .unwrap_or_else(|| crate::agent_choice::current(cx));
                    crate::context_view::open(cx.weak_entity(), checkout, &folder, agent, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &RunCheck, window, cx| {
                    let checkout = this.focused_checkout(cx);
                    crate::palette::checks(cx.weak_entity(), checkout, window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &BestOfN, window, cx| this.best_of(window, cx)))
            .offer(linked, cx.listener(|this, _: &CompareAttempts, window, cx| this.compare_attempts(window, cx)))
            .offer(
                linked,
                cx.listener(|this, _: &ShowRoutines, window, cx| {
                    let folder = this.focused_checkout(cx);
                    let repos = this.repos().to_vec();
                    crate::routines_view::open(cx.weak_entity(), folder, repos, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SearchSessions, window, cx| {
                    let open = this.sessions.iter().map(|(tab, (_, id))| (id.clone(), *tab)).collect();
                    crate::sessions_view::open(cx.weak_entity(), open, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|this, _: &SendToSeveral, window, cx| {
                    let panes = this.broadcast_panes(cx);
                    crate::broadcast_view::open(cx.weak_entity(), panes, window, cx);
                }),
            )
            .offer(
                linked,
                cx.listener(|_, _: &ShowWaiting, window, cx| {
                    crate::queue_view::open(cx.weak_entity(), window, cx);
                }),
            )
            .offer(linked, cx.listener(|this, _: &ShowLineage, _, cx| this.show_lineage(cx)))
            .offer(linked, cx.listener(|this, _: &ShowProblems, _, cx| this.show_problems(cx)))
    }
}

impl Render for Workspace {
    #[expect(clippy::too_many_lines, reason = "the window's actions, one to a line")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::menu::note_window(window);
        // Its Mac was removed in Settings: back to this Mac's, rather than a sidebar with no name. Unsaved
        // edits stay in sight until they're dealt with: put aside, nothing would lead back to them.
        if self.remote.as_ref().is_some_and(|(machine, _)| crate::machines::get(*machine, cx).is_none())
            && self.linked.as_ref().is_none_or(|linked| linked.editor.read(cx).unsaved(cx).is_empty())
        {
            self.leave_remote(cx);
        }
        self.report_attention(window, cx);
        self.follow_simulator(cx);
        if crate::tour::wants_pane(window)
            && let Some(pane) = self.tour_pane(cx).or_else(|| Some(self.layout.rows.first()?.cells.first()?.id))
        {
            self.reveal_pane(pane, cx);
        }
        // Pull requests is made once gh is known to be signed in, which is found after the window
        // opens; a window that opens on a repo without switching makes it here.
        self.refresh_pull_requests_view(window, cx);
        self.sync_conversations(window, cx);
        self.sync_remote_conversations(window, cx);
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
            .track_focus(&self.focus)
            .key_context("Workspace")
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
            .offer(linked, cx.listener(|this, _: &ToggleEditor, _, cx| this.toggle_editor(cx)))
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
            .children(self.render_repo_menu_at(cx))
    }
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
