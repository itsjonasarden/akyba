//! A terminal as a GPUI view: owns the [`Terminal`], turns its output into events for the app,
//! and handles keys, paste and scrolling.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use akyba_core::agents::state::AgentState;
use akyba_core::machines::transfer::Handed;
use alacritty_terminal::index::Side;
use alacritty_terminal::term::TermMode;
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyBinding, KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

use crate::click::{self, Held, LinkPress};
use crate::element::TerminalElement;
use crate::keys::{self, KeyPress};
use crate::terminal::{GridSize, Link, Output, Terminal, TerminalEvent, Update};

gpui_kit::actions!(terminal, [SendTab, SendBackTab]);

/// Option acts as Meta in every terminal (Settings → Terminal).
pub static OPTION_AS_META: AtomicBool = AtomicBool::new(false);
/// Selecting text copies it when the mouse is let go (Settings → Terminal).
pub static COPY_ON_SELECT: AtomicBool = AtomicBool::new(false);
/// A plain click opens a link, not only ⌘-click (Settings → Terminal).
pub static OPEN_LINKS_WITH_CLICK: AtomicBool = AtomicBool::new(true);

/// Tab and shift-tab belong to the shell (completion, Claude Code's suggestions). The window binds
/// them to moving focus between controls, and bindings run before a view sees its keys, so the
/// terminal binds them again, closer in: the nearer binding wins.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", SendTab, Some("Terminal")),
        KeyBinding::new("shift-tab", SendBackTab, Some("Terminal")),
    ]);
}

/// What a terminal tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum TerminalViewEvent {
    TitleChanged,
    StateChanged,
    Bell,
    /// The shell moved to another folder (OSC 7), such as an agent's worktree.
    CwdChanged,
    /// The shell ended; the tab should close.
    Exited,
    /// Someone typed in it or clicked in it: they've seen what it says.
    Used,
    /// A pull request was linked in it ([`TerminalView::pull_request_link`]).
    PullRequestLinked,
    /// The shell drew its prompt (OSC 133): whatever ran in the foreground has ended.
    PromptShown,
    /// The program sent a notification (OSC 9), with its text.
    Notified(String),
    /// Files dropped or pasted while the program runs on another Mac, where their paths here mean
    /// nothing: the app sends them there and pastes what they're called then.
    Files(Vec<Handed>),
}

/// What a watcher of a terminal hears (see [`TerminalView::watch`]).
/// How much scrollback a phone gets when it opens a pane, so it scrolls back natively.
pub const PHONE_HISTORY: usize = 3_000;

#[derive(Debug, Clone, Copy)]

pub enum Tap<'a> {
    /// Bytes the screen took in, after the ones before them.
    Output(&'a [u8]),
    /// The terminal changed size; output after this is drawn at it. `pinned` when a phone set it.
    Resized { size: GridSize, pinned: bool },
    /// The shell ended.
    Exited,
}

/// Follows a terminal's output; returns false to stop.
pub type Watcher = Box<dyn FnMut(Tap<'_>) -> bool>;

/// Where the grid was last drawn: enough to turn a mouse position into a cell.
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    pub origin: Point<Pixels>,
    pub cell_width: Pixels,
    pub line_height: Pixels,
}

/// What a held mouse button is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    None,
    Selecting,
    /// The program asked for mouse events (Claude's full-screen view does); they go to it.
    Reporting,
}

/// How many columns past the text round the cursor are kept for what's typed next.
const NEXT_WORDS: usize = 16;

pub struct TerminalView {
    terminal: Terminal,
    focus: FocusHandle,
    /// The terminal's own title as set by the program.
    pub title: Option<String>,
    /// What the pane shows: what the agent last reported, unless its screen says it's still at work.
    pub state: AgentState,
    /// What the agent last reported, by its status or its hooks.
    reported_state: AgentState,
    /// Whether you've looked at the pane since its turn ended: a seen turn shows as idle.
    looked: akyba_core::agents::state::Looked,
    /// Whether the bottom of the screen shows the agent at work (its spinner, agents running in the
    /// background), checked on every output.
    working_on_screen: bool,
    /// Claude's current activity or question (OSC 7501 `msg`).
    pub message: Option<String>,
    /// How far Claude says it is, 0–100 (OSC 7501 `progress`), when it says.
    pub progress: Option<u8>,
    pub cwd: PathBuf,
    /// The pull request last linked in the terminal, by the agent or by you.
    pub pull_request_link: Option<String>,
    /// Claude reports its state itself (OSC 7501); hook-based state is then ignored.
    has_program_status: bool,
    /// What the hooks last said, kept while Claude's own report rules, for when it clears it.
    hook_reported: AgentState,
    /// Akyba is moving the agent to another account (or finding out whether to): the pane is still
    /// at work, whatever the agent it quits says.
    held: bool,
    /// Words were typed in the agent's prompt and not sent.
    draft: akyba_core::agents::limit_switch::Draft,
    scroll_remainder: f32,
    /// When new output is drawn (see [`BACKGROUND_FRAME`]).
    redraw: OutputRedraw,
    geometry: Rc<Cell<Option<Geometry>>>,
    /// The screen's rows as last laid out: the next frame lays out only those that changed.
    pub(crate) rows: Option<crate::element::Rows>,
    drag: Drag,
    /// The cell a drag the program follows was last reported at, so each cell is reported once.
    reported: Option<(usize, usize)>,
    /// Where the mouse last was over the terminal, and the modifier keys held.
    pointer: Option<(Point<Pixels>, gpui_kit::Modifiers)>,
    /// The link under the mouse when a click there would open it: underlined, and opened on click.
    link: Option<Link>,
    /// A plain press on a link, which opens it when let go unless the mouse moved away first.
    link_press: Option<(LinkPress, Link)>,
    /// Who else follows the output: phones watching this pane.
    watchers: Vec<Watcher>,
    /// The size a phone set while it has this pane open in front. The Mac draws the terminal at
    /// that size, not the pane's, until the phone lets go (goes to the background, closes the pane
    /// or leaves).
    pinned: Option<GridSize>,
    /// The size that fits the pane, as last drawn, to go back to when a phone lets go.
    fits: Option<GridSize>,
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalView {
    /// How tall a line of this terminal was when it was last drawn: none before it has been.
    pub fn line_height(&self) -> Option<Pixels> {
        self.geometry.get().map(|geometry| geometry.line_height)
    }

    /// Where the line the cursor is on and the `round` lines over and under it were last drawn in the
    /// window, as wide as their text and the next few words: none before they have been, or while the
    /// cursor is scrolled out of sight.
    #[expect(clippy::cast_precision_loss, reason = "rows and columns of a small grid")]
    pub fn cursor_lines(&self, round: usize) -> Option<Bounds<Pixels>> {
        let (geometry, row) = (self.geometry.get()?, self.terminal.cursor_row()?);
        let first = row.saturating_sub(round);
        let last = (row + round).min(usize::from(self.terminal.size().rows).saturating_sub(1));
        let columns = self.terminal.text_width(first..=last) + NEXT_WORDS;
        let top = geometry.origin.y + geometry.line_height * first as f32;
        let height = geometry.line_height * (last + 1 - first) as f32;
        Some(Bounds::new(
            gpui_kit::point(geometry.origin.x, top),
            gpui_kit::size(geometry.cell_width * columns as f32, height),
        ))
    }

    /// Starts a shell in `cwd` (with `extra_env` added to its environment) for a new view.
    pub fn spawn(
        cwd: &Path,
        extra_env: &[(&str, &str)],
    ) -> anyhow::Result<(Terminal, async_channel::Receiver<Update>)> {
        Terminal::spawn(cwd, GridSize { cols: 80, rows: 24 }, extra_env)
    }

    /// Runs `script` in the person's shell in `cwd` for a new view, which says `Exited` as it ends.
    pub fn run(cwd: &Path, script: &str) -> anyhow::Result<(Terminal, async_channel::Receiver<Update>)> {
        Terminal::run(cwd, GridSize { cols: 80, rows: 24 }, script)
    }

    /// Shows a terminal started with [`TerminalView::spawn`] or [`TerminalView::run`].
    pub fn new(
        terminal: Terminal,
        updates: async_channel::Receiver<Update>,
        cwd: &Path,
        cx: &mut Context<Self>,
    ) -> Self {
        // The output is parsed on the terminal's own thread; here it's only taken, once however
        // much was parsed since the last time.
        cx.spawn(async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                let handled = this.update(cx, |view, cx| {
                    view.handle_output(cx);
                    if let Update::Exited(_) = update {
                        view.tell(Tap::Exited);
                        cx.emit(TerminalViewEvent::Exited);
                    }
                });
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            terminal,
            focus: cx.focus_handle(),
            title: None,
            state: AgentState::Shell,
            reported_state: AgentState::Shell,
            looked: akyba_core::agents::state::Looked::default(),
            working_on_screen: false,
            message: None,
            progress: None,
            cwd: cwd.to_owned(),
            pull_request_link: None,
            has_program_status: false,
            hook_reported: AgentState::Shell,
            held: false,
            draft: akyba_core::agents::limit_switch::Draft::default(),
            scroll_remainder: 0.0,
            redraw: OutputRedraw::default(),
            geometry: Rc::default(),
            rows: None,
            drag: Drag::None,
            reported: None,
            pointer: None,
            link: None,
            link_press: None,
            watchers: Vec::new(),
            pinned: None,
            fits: None,
        }
    }

    fn handle_output(&mut self, cx: &mut Context<Self>) {
        profiling::scope!("terminal output");
        let Output { events, bytes } = self.terminal.take_output();
        if !bytes.is_empty() {
            self.tell(Tap::Output(&bytes));
        }
        for event in events {
            match event {
                TerminalEvent::Title(title) => {
                    self.title = title;
                    cx.emit(TerminalViewEvent::TitleChanged);
                }
                TerminalEvent::Bell => cx.emit(TerminalViewEvent::Bell),
                TerminalEvent::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                TerminalEvent::Status(status) => {
                    state_log(|| format!("osc 7501 state={} msg={:?}", status.state, status.msg));
                    if status.state == "clear" {
                        // Claude clears its report as it exits, and also for a moment as a turn
                        // starts that no prompt began (a background task or a message woke it).
                        // The hooks say which: until Claude reports again, they decide, and a
                        // session that ended says so through them and the shell's prompt.
                        self.has_program_status = false;
                        self.reported_state = self.hook_reported;
                    } else {
                        self.has_program_status = true;
                        self.reported_state = AgentState::from_program_status(&status);
                    }
                    self.message = status.msg;
                    self.progress = status.progress;
                    self.settle(true, cx);
                }
                TerminalEvent::Cwd(path) => {
                    if path != self.cwd {
                        self.cwd = path;
                        cx.emit(TerminalViewEvent::CwdChanged);
                    }
                }
                TerminalEvent::PullRequestLink(link) => {
                    if self.pull_request_link.as_ref() != Some(&link) {
                        self.pull_request_link = Some(link);
                        cx.emit(TerminalViewEvent::PullRequestLinked);
                    }
                }
                TerminalEvent::PromptStart => {
                    // Back at the shell: an agent that reports no state of its own has ended.
                    if !self.has_program_status && self.reported_state != AgentState::Shell {
                        self.reported_state = AgentState::Shell;
                        self.settle(false, cx);
                    }
                    cx.emit(TerminalViewEvent::PromptShown);
                }
                TerminalEvent::Notification(text) => cx.emit(TerminalViewEvent::Notified(text)),
            }
        }
        // The screen is looked at only when no parse holds it, so the main thread never waits for
        // one; a parse that does wakes this again when it's done.
        if let Some(glance) = self.terminal.glance(akyba_core::agents::state::WORKING_LINES) {
            self.read_screen(&glance.bottom, cx);
            Self::schedule_sync_flush(glance.sync_deadline, cx);
        }
        // New output can move the text under the mouse.
        self.refresh_link();
        self.redraw_for_output(cx);
    }

    /// A turn reported done while subagents or background agents work shows working until the
    /// screen's signs of it go.
    fn read_screen(&mut self, bottom: &[String], cx: &mut Context<Self>) {
        let working = akyba_core::agents::state::working_on_screen(bottom);
        if working != self.working_on_screen {
            state_log(|| {
                let screen = self.terminal.screen_text();
                let bottom: Vec<&str> =
                    screen.iter().rev().filter(|line| !line.trim().is_empty()).take(14).map(String::as_str).collect();
                format!("screen working={working}; bottom, last line first: {bottom:?}")
            });
            self.working_on_screen = working;
            self.settle(false, cx);
        }
    }

    /// Draws new output: at once in the terminal with the keyboard, else on the next shared tick.
    /// Every redraw draws and presents the whole window on the GPU, so ten busy agents each
    /// redrawing as their output came meant up to a frame per refresh; on shared ticks they cost
    /// one frame per tick between them.
    fn redraw_for_output(&mut self, cx: &mut Context<Self>) {
        if self.redraw.has_keyboard {
            cx.notify();
            return;
        }
        if self.redraw.queued {
            return;
        }
        self.redraw.queued = true;
        let wait = until_next_tick(ticks_since(), BACKGROUND_FRAME);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |view, cx| {
                view.redraw.queued = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// An open synchronized update must still show if its end marker never arrives.
    fn schedule_sync_flush(deadline: Option<Instant>, cx: &mut Context<Self>) {
        let Some(deadline) = deadline else { return };
        let wait = deadline.saturating_duration_since(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |view, cx| {
                if view.terminal.sync_deadline().is_some_and(|due| due <= Instant::now()) {
                    view.terminal.flush_sync();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// State read from the title of an agent that sets one but reports nothing else (Codex), as
    /// [`akyba_core::agents::state::from_codex_title`] reads it. Codex empties the title as it quits:
    /// then it's a shell again, and this says so (`true`).
    pub fn codex_title_state(&mut self, cx: &mut Context<Self>) -> bool {
        let title = self.title.clone().unwrap_or_default();
        if title.trim().is_empty() {
            self.hook_state(AgentState::Shell, cx);
            return true;
        }
        let state = akyba_core::agents::state::from_codex_title(&title, self.state);
        self.hook_state(state, cx);
        false
    }

    /// State reported by a Claude Code hook. Used only when Claude doesn't report its state to the
    /// terminal itself (OSC 7501 is the more precise of the two).
    pub fn hook_state(&mut self, state: AgentState, cx: &mut Context<Self>) {
        state_log(|| format!("hook -> {state:?} (ignored: {})", self.has_program_status));
        self.hook_reported = state;
        if self.has_program_status || self.reported_state == state {
            return;
        }
        self.reported_state = state;
        self.settle(false, cx);
        cx.notify();
    }

    /// The state shown, from what was reported and the screen; listeners hear of a change, or of
    /// every report when `always` (a status report also carries a new message and progress).
    fn settle(&mut self, always: bool, cx: &mut Context<Self>) {
        let state = if self.held { AgentState::Working } else { self.looked.shown(self.underlying()) };
        if state != self.state {
            state_log(|| format!("shown {:?} -> {state:?}", self.state));
        }
        if always || state != self.state {
            self.state = state;
            cx.emit(TerminalViewEvent::StateChanged);
        }
    }

    /// What the agent itself is, whatever the pane shows while it's held.
    pub fn underlying(&self) -> AgentState {
        self.reported_state.on_screen(self.working_on_screen)
    }

    /// What the agent last said it is, without what its screen adds.
    pub fn reported(&self) -> AgentState {
        self.reported_state
    }

    /// Whether its screen shows something at work, its turn's spinner or what runs in the background.
    pub fn works_on_screen(&self) -> bool {
        self.working_on_screen
    }

    /// Shows the pane at work until it's let go of, then as what its agent is by then.
    pub fn hold(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.held != held {
            self.held = held;
            self.settle(false, cx);
            cx.notify();
        }
    }

    /// Whether the prompt holds words that weren't sent.
    pub fn has_draft(&self) -> bool {
        self.draft.is_there()
    }

    /// Puts the terminal back as a shell expects it, after a program that was made to quit: its main
    /// screen, a cursor, and no mouse or key reports.
    pub fn back_to_shell(&mut self, cx: &mut Context<Self>) {
        const MODES: &[u8] = b"\x1b[?1049l\x1b[?2004l\x1b[>4m\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\x1b[?1006l\x1b[?2026l\x1b[<9u\x1b[?25h\x1b[0m\r\n";
        // Parsed here, after whatever the parsing thread already has: taken in that order.
        self.terminal.advance(MODES);
        self.handle_output(cx);
        cx.notify();
    }

    /// Sets the state as made-up agents in a spike report it.
    pub fn set_reported(&mut self, state: AgentState) {
        self.reported_state = state;
        self.state = self.looked.shown(state.on_screen(self.working_on_screen));
    }

    /// You clicked or typed in the pane (or went to it): a turn that ended is seen, and shows as
    /// idle from now on, until the agent works again.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if self.looked.look(self.reported_state.on_screen(self.working_on_screen)) {
            self.settle(false, cx);
            cx.notify();
        }
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub(crate) fn resize(&mut self, size: GridSize) {
        let before = self.terminal.size();
        // Output parsed at the old size is heard before the new size, as the screen took it.
        let parsed = self.terminal.resize(size);
        if !parsed.is_empty() {
            self.tell(Tap::Output(&parsed));
        }
        if self.terminal.size() != before {
            self.tell(Tap::Resized { size: self.terminal.size(), pinned: self.pinned.is_some() });
        }
    }

    /// Sizes the terminal for a phone, whatever the pane's size, until [`TerminalView::unpin`] or
    /// someone at the Mac uses it.
    pub fn pin(&mut self, size: GridSize, cx: &mut Context<Self>) {
        if size.cols == 0 || size.rows == 0 {
            return;
        }
        self.pinned = Some(size);
        self.resize(size);
        cx.notify();
    }

    /// Gives the terminal back the pane's size, at once: a window in the background may not draw
    /// for a while, and the program should be at the Mac's size again before then.
    pub fn unpin(&mut self, cx: &mut Context<Self>) {
        if self.pinned.take().is_some() {
            if let Some(fits) = self.fits {
                self.resize(fits);
            }
            cx.notify();
        }
    }

    /// The size that fits the pane, as last drawn.
    pub fn fits(&self) -> Option<GridSize> {
        self.fits
    }

    pub(crate) fn set_fits(&mut self, size: GridSize) {
        self.fits = Some(size);
    }

    /// The size a phone set, while one has.
    pub fn pinned(&self) -> Option<GridSize> {
        self.pinned
    }

    /// Follows this terminal from now on: returns the bytes that draw its screen as it is and the
    /// size they're drawn at; `watcher` then hears every byte after them. Both in one step, so
    /// nothing is missed or heard twice.
    /// Starts telling `watcher` everything the pane shows, and returns the bytes that draw it now:
    /// the last [`PHONE_HISTORY`] lines of scrollback, the screen, the cursor and the modes.
    pub fn watch(&mut self, watcher: Watcher) -> (Vec<u8>, GridSize) {
        // Those already watching hear what was parsed before the copy is made; the new watcher gets
        // the copy, and from then on everyone hears the same bytes.
        let (before, screen) = self.terminal.follow(PHONE_HISTORY);
        if !before.is_empty() {
            self.tell(Tap::Output(&before));
        }
        self.watchers.push(watcher);
        (screen, self.terminal.size())
    }

    fn tell(&mut self, tap: Tap<'_>) {
        if self.watchers.is_empty() {
            return;
        }
        self.watchers.retain_mut(|watcher| watcher(tap));
        if self.watchers.is_empty() {
            self.terminal.unfollow();
        }
    }

    /// The program in the foreground, for "close this tab?" questions.
    pub fn foreground_pid(&self) -> Option<i32> {
        self.terminal.foreground_pid()
    }

    /// The terminal's shell, under which runs everything started in it.
    pub fn shell_pid(&self) -> Option<u32> {
        self.terminal.shell_pid()
    }

    pub fn write(&mut self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        // A key that answers a question is no draft.
        if self.state != AgentState::NeedsYou {
            self.draft.written(&bytes);
        }
        self.terminal.write(bytes);
    }

    /// Shows a line from Akyba in the terminal, faint, without the shell seeing it: for a new
    /// terminal, before its prompt draws.
    pub fn note(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.replace('\n', "\r\n");
        let bytes = format!("\x1b[2m{text}\x1b[0m\r\n");
        self.terminal.advance(bytes.as_bytes());
        self.handle_output(cx);
        cx.notify();
    }

    /// Pastes text, wrapped in bracketed-paste markers when the program asked for them.
    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.terminal.mode().contains(TermMode::BRACKETED_PASTE) {
            self.write(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes());
        } else {
            self.write(text.into_bytes());
        }
    }

    /// Pastes the clipboard: text as text, copied files and images as paths an agent attaches, once
    /// they're on the Mac the program runs on.
    pub fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.terminal.is_remote()
            && let Some(files) = keys::pasted_files(&item)
        {
            cx.emit(TerminalViewEvent::Files(files));
            cx.emit(TerminalViewEvent::Used);
            return;
        }
        let folder = std::env::temp_dir().join(format!("{}-pasted", akyba_core::channel::Channel::current().slug()));
        if let Some(text) = keys::paste_text(&item, &folder) {
            self.paste(&text);
            cx.emit(TerminalViewEvent::Used);
        }
    }

    /// Copies the selected text to the clipboard. Returns false when nothing is selected.
    pub fn copy_selection(&self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.terminal.selected_text() else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    /// The link under the mouse, when a click would open it.
    pub(crate) fn hovered_link(&self) -> Option<&Link> {
        self.link.as_ref()
    }

    /// Finds the link under the mouse again, after it moved or the screen changed.
    fn refresh_link(&mut self) -> bool {
        let link = self
            .pointer
            .filter(|(_, modifiers)| self.click_opens_link(*modifiers))
            .and_then(|(position, _)| self.cell_inside(position))
            .and_then(|(row, col)| self.terminal.link_at(row, col));
        let changed = link != self.link;
        self.link = link;
        changed
    }

    /// Whether a click with `modifiers` held opens the link under it ([`click::opens_link`]).
    fn click_opens_link(&self, modifiers: gpui_kit::Modifiers) -> bool {
        let held = if modifiers.platform {
            Held::Command
        } else if modifiers.control || modifiers.alt || modifiers.shift {
            Held::Other
        } else {
            Held::Nothing
        };
        let program_reports_mouse = self.program_wants_mouse(gpui_kit::Modifiers::default());
        click::opens_link(held, OPEN_LINKS_WITH_CLICK.load(Ordering::Relaxed), program_reports_mouse)
    }

    fn move_pointer(&mut self, pointer: Option<(Point<Pixels>, gpui_kit::Modifiers)>, cx: &mut Context<Self>) {
        self.pointer = pointer;
        if self.refresh_link() {
            cx.notify();
        }
    }

    fn modifiers_changed(&mut self, event: &ModifiersChangedEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pointer.is_some() {
            self.move_pointer(Some((window.mouse_position(), event.modifiers)), cx);
        }
    }

    /// The cell under a window position, or `None` when it's outside the grid.
    fn cell_inside(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let geometry = self.geometry.get()?;
        let size = self.terminal.size();
        let (row, col, _) = self.cell_at(position)?;
        (position.x >= geometry.origin.x
            && position.y >= geometry.origin.y
            && row < usize::from(size.rows)
            && col < usize::from(size.cols))
        .then_some((row, col))
    }

    /// The cell under a window position: row, column, and which half of the cell.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "positions inside a small grid")]
    fn cell_at(&self, position: Point<Pixels>) -> Option<(usize, usize, Side)> {
        let geometry = self.geometry.get()?;
        let x = f32::from(position.x - geometry.origin.x).max(0.0);
        let y = f32::from(position.y - geometry.origin.y).max(0.0);
        let cell_width = f32::from(geometry.cell_width);
        let side = if x % cell_width > cell_width / 2.0 { Side::Right } else { Side::Left };
        Some(((y / f32::from(geometry.line_height)) as usize, (x / cell_width) as usize, side))
    }

    /// Whether mouse events go to the program rather than make a selection. Holding Option (or
    /// Shift) selects anyway, as in other terminals.
    fn program_wants_mouse(&self, modifiers: gpui_kit::Modifiers) -> bool {
        let mode = self.terminal.mode();
        mode.intersects(TermMode::MOUSE_MODE)
            && mode.contains(TermMode::SGR_MOUSE)
            && !modifiers.alt
            && !modifiers.shift
    }

    fn report_mouse(&mut self, row: usize, col: usize, pressed: bool) {
        let kind = if pressed { 'M' } else { 'm' };
        self.terminal.write(format!("\x1b[<0;{};{}{kind}", col + 1, row + 1).into_bytes());
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.emit(TerminalViewEvent::Used);
        self.link_press = None;
        // Command-click opens a link, as in other macOS terminals, even when the program wants the
        // mouse.
        if event.modifiers.platform
            && let Some(link) = self.cell_inside(event.position).and_then(|(row, col)| self.terminal.link_at(row, col))
        {
            cx.open_url(&link.target);
            return;
        }
        let Some((row, col, side)) = self.cell_at(event.position) else { return };
        if self.program_wants_mouse(event.modifiers) {
            self.drag = Drag::Reporting;
            self.reported = Some((row, col));
            self.report_mouse(row, col, true);
        } else {
            self.drag = Drag::Selecting;
            self.terminal.start_selection(row, col, side, event.click_count);
            // A plain click on a link opens it when let go; a press that moves selects as ever.
            self.link_press = (event.click_count == 1 && self.click_opens_link(event.modifiers))
                .then(|| self.cell_inside(event.position).and_then(|(row, col)| self.terminal.link_at(row, col)))
                .flatten()
                .map(|link| (LinkPress::new(points(event.position)), link));
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_pointer(Some((event.position, event.modifiers)), cx);
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        // A program that follows drags (Claude Code selecting text) gets each cell the mouse moves
        // to, as a drag of the left button.
        if self.drag == Drag::Reporting {
            let follows = self.terminal.mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION);
            if let Some((row, col, _)) = self.cell_at(event.position)
                && follows
                && self.reported != Some((row, col))
            {
                self.reported = Some((row, col));
                self.terminal.write(format!("\x1b[<32;{};{}M", col + 1, row + 1).into_bytes());
            }
            return;
        }
        if self.drag != Drag::Selecting {
            return;
        }
        // While a press on a link is still a click, nothing is selected yet.
        if let Some((press, _)) = &mut self.link_press
            && press.moved_to(points(event.position))
        {
            return;
        }
        if let Some((row, col, side)) = self.cell_at(event.position) {
            self.terminal.extend_selection(row, col, side);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some((mut press, link)) = self.link_press.take()
            && press.moved_to(points(event.position))
        {
            self.terminal.clear_selection();
            self.drag = Drag::None;
            cx.open_url(&link.target);
            cx.notify();
            return;
        }
        if self.drag == Drag::Selecting && COPY_ON_SELECT.load(Ordering::Relaxed) {
            self.copy_selection(cx);
        }
        if self.drag == Drag::Reporting
            && let Some((row, col, _)) = self.cell_at(event.position)
        {
            self.report_mouse(row, col, false);
        }
        self.drag = Drag::None;
    }

    pub fn kill(&mut self) {
        self.terminal.kill();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let press = KeyPress {
            key: &keystroke.key,
            text: keystroke.key_char.as_deref(),
            control: keystroke.modifiers.control,
            alt: keystroke.modifiers.alt,
            shift: keystroke.modifiers.shift,
            command: keystroke.modifiers.platform,
            meta: OPTION_AS_META.load(Ordering::Relaxed),
            caps_lock: window.capslock().on,
        };
        if let Some(bytes) = keys::encode(&press, self.terminal.mode().contains(TermMode::APP_CURSOR)) {
            self.terminal.clear_selection();
            self.write(bytes);
            cx.emit(TerminalViewEvent::Used);
            cx.stop_propagation();
        }
    }

    /// Sends a key a binding took on its way here, as `key_down` would have.
    fn send_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) {
        let press = KeyPress { key, shift, ..KeyPress::default() };
        if let Some(bytes) = keys::encode(&press, self.terminal.mode().contains(TermMode::APP_CURSOR)) {
            self.terminal.clear_selection();
            self.write(bytes);
            cx.emit(TerminalViewEvent::Used);
        }
        cx.notify();
    }

    fn scroll_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A sideways swipe moves the grid, not this terminal's history.
        let sideways = match event.delta {
            ScrollDelta::Lines(delta) => delta.x.abs() > delta.y.abs(),
            ScrollDelta::Pixels(delta) => delta.x.abs() > delta.y.abs(),
        };
        if sideways {
            return;
        }
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / f32::from(window.line_height()),
        } + self.scroll_remainder;
        #[expect(clippy::cast_possible_truncation, reason = "whole lines of a small scroll delta")]
        let whole = lines.trunc() as i32;
        self.scroll_remainder = lines.fract();
        if whole == 0 {
            return;
        }
        let mode = self.terminal.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && mode.contains(TermMode::SGR_MOUSE) {
            // The program wants the wheel itself (Claude's full-screen view does).
            let button = if whole > 0 { 64 } else { 65 };
            let report = format!("\x1b[<{button};1;1M");
            self.terminal.write(report.repeat(whole.unsigned_abs() as usize).into_bytes());
        } else if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let arrow = if whole > 0 { "\x1b[A" } else { "\x1b[B" };
            self.terminal.write(arrow.repeat(whole.unsigned_abs() as usize).into_bytes());
        } else {
            self.terminal.scroll(whole);
        }
        self.refresh_link();
        cx.notify();
    }
}

impl Render for TerminalView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A change of appearance redraws every terminal; programs that asked hear of it here.
        self.terminal.report_scheme();
        let focused = self.focus.is_focused(window);
        // Moving the keyboard refreshes the window, which draws every terminal again, so this is
        // always current.
        self.redraw.has_keyboard = focused;
        div()
            .id("terminal")
            .size_full()
            // Text can be selected here, so the pointer says so; over a link a click would open, it
            // says the link opens.
            .cursor(if self.link.is_some() { CursorStyle::PointingHand } else { CursorStyle::IBeam })
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            // A link stays underlined only while the mouse is over this terminal.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.move_pointer(None, cx);
                }
            }))
            // Files dropped from Finder or a screenshot tool: their paths, typed in, on the Mac the
            // program runs on.
            .on_drop(cx.listener(|this, dropped: &gpui_kit::ExternalPaths, window, cx| {
                window.focus(&this.focus, cx);
                if this.terminal.is_remote() {
                    let files = dropped.paths().iter().cloned().map(Handed::Path).collect();
                    cx.emit(TerminalViewEvent::Files(files));
                } else {
                    this.paste(&keys::dropped_paths(dropped.paths()));
                }
                cx.emit(TerminalViewEvent::Used);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SendTab, _, cx| this.send_key("tab", false, cx)))
            .on_action(cx.listener(|this, _: &SendBackTab, _, cx| this.send_key("tab", true, cx)))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(TerminalElement::new(cx.entity(), focused, self.geometry.clone()))
            // While files are dragged over this terminal it lights up, so it's clear which one
            // they'll be typed into. Over the text, which paints its own background.
            .child(div().absolute().inset_0().drag_over::<gpui_kit::ExternalPaths>(|style, _, _, _| {
                style.bg(crate::element::hsla(crate::palette::selection(), crate::palette::selection_opacity() / 2.))
            }))
    }
}

/// A window position as plain points, for [`click`].
fn points(position: Point<Pixels>) -> (f32, f32) {
    (f32::from(position.x), f32::from(position.y))
}

/// When a terminal's new output is drawn.
#[derive(Default)]
struct OutputRedraw {
    /// It had the keyboard when last drawn: its output shows at once, while the other panes' waits
    /// for the next shared tick.
    has_keyboard: bool,
    /// A redraw for output is waiting for the next tick.
    queued: bool,
}

/// How often panes without the keyboard redraw for their output, at most: about 30 times a second,
/// on ticks every pane shares, so their redraws land in the same window frame.
const BACKGROUND_FRAME: Duration = Duration::from_millis(33);

/// How long this process has run, the clock the shared ticks are counted on.
fn ticks_since() -> Duration {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// How long from `now` until the next multiple of `period` (a whole period when `now` is on one).
fn until_next_tick(now: Duration, period: Duration) -> Duration {
    let period_nanos = period.as_nanos().max(1);
    let into = now.as_nanos() % period_nanos;
    Duration::from_nanos(u64::try_from(period_nanos - into).unwrap_or(u64::MAX))
}

/// With `AKYBA_STATE_LOG=<file>`, appends what moved a pane's state to that file, with the time:
/// Claude's own reports, hooks, the screen's working signs (with the lines they were read from)
/// and the state shown. For finding why a pane isn't the colour its agent is.
fn state_log(line: impl FnOnce() -> String) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("AKYBA_STATE_LOG") else { return };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}.{:03} {}", at.as_secs(), at.subsec_millis(), line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_redraws_wait_for_the_next_shared_tick() {
        let period = Duration::from_millis(33);
        assert_eq!(until_next_tick(Duration::from_millis(10), period), Duration::from_millis(23));
        assert_eq!(until_next_tick(Duration::from_millis(66), period), period);
        assert_eq!(until_next_tick(Duration::from_millis(67), period), Duration::from_millis(32));
        // Two panes asking within one tick land on the same one.
        let a = Duration::from_millis(100);
        let b = Duration::from_millis(120);
        assert_eq!(a + until_next_tick(a, period), b + until_next_tick(b, period));
    }
}
