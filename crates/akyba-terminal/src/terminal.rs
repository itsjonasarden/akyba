//! One terminal: a shell in a pty, alacritty's engine keeping the screen, and the signal tap for
//! what alacritty doesn't read.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use akyba_core::git::pull_request::LinkScanner;
use akyba_core::program_status::{PROBE_REPLY, ProgramStatus};
use akyba_core::tracker::links::{can_open, url_at};
use alacritty_terminal::event::{Event as EngineEvent, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermDamage, TermMode, viewport_to_point};
use alacritty_terminal::vte::ansi::Processor;

use crate::palette;
use crate::pty::{Pty, PtyEvent, Sink};
use crate::remote::{Remote, RemoteEnds, ToRemote};
use crate::signals::{Signal, SignalTap};

/// How many lines each pane keeps above its screen. Every line is a full row of cells (about 3 KB
/// at 120 columns), so with many busy panes this is most of Akyba's memory: 5,000 is half of what
/// it was and still more than most terminals keep. An agent's whole conversation stays readable in
/// conversation mode, from its transcript, whatever scrolled away here.
pub const SCROLLBACK_LINES: usize = 5_000;

/// How much output is parsed per hold of the screen's lock. A frame that wants the screen waits at
/// most for this much, tens of microseconds, however much a program prints at once.
const PARSE_PIECE: usize = 1024;

/// What a terminal tells its view from the thread that parses its program's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    /// Output was parsed: the screen changed, and [`Terminal::take_output`] has what came with it.
    /// One waits at a time, however much is parsed before the view takes it.
    Output,
    /// The program ended, with its exit code when it's known.
    Exited(Option<u32>),
}

/// What output brought since the view last took it (see [`Terminal::take_output`]).
#[derive(Debug, Default)]
pub struct Output {
    pub events: Vec<TerminalEvent>,
    /// The bytes themselves, in the order they were parsed, while someone follows the terminal
    /// ([`Terminal::follow`]); empty otherwise.
    pub bytes: Vec<u8>,
}

/// What happened in a terminal that the app cares about.
#[derive(Debug, Clone, PartialEq)]
pub enum TerminalEvent {
    /// The terminal title changed; `None` when the program reset it.
    Title(Option<String>),
    Bell,
    /// Claude Code reported its state (OSC 7501).
    Status(ProgramStatus),
    Cwd(PathBuf),
    PromptStart,
    /// A notification the program sent (OSC 9).
    Notification(String),
    /// The program put text on the clipboard (OSC 52), as Claude Code does when you select in it.
    /// Reading the clipboard stays refused.
    Copy(String),
    /// A GitHub pull request was linked: an agent printed the one it opened, or you pasted one.
    PullRequestLink(String),
}

/// A link on screen: the cells it covers, for underlining, and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub start: Point,
    pub end: Point,
    pub target: String,
}

impl Link {
    pub fn contains(&self, point: Point) -> bool {
        self.start <= point && point <= self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

/// Collects alacritty's events while it parses; drained right after.
#[derive(Clone, Default)]
pub struct EngineEvents(Arc<Mutex<Vec<EngineEvent>>>);

impl EventListener for EngineEvents {
    fn send_event(&self, event: EngineEvent) {
        if let Ok(mut events) = self.0.lock() {
            events.push(event);
        }
    }
}

impl EngineEvents {
    /// Swaps what was collected into `into` (emptied first), so neither side allocates again.
    fn drain_into(&self, into: &mut Vec<EngineEvent>) {
        into.clear();
        if let Ok(mut events) = self.0.lock() {
            std::mem::swap(&mut *events, into);
        }
    }
}

/// Where a terminal's program runs: in a shell here, or on another Mac.
enum Backend {
    Local(Pty),
    Remote(Remote),
}

/// Where typing and the parser's replies go: the shell's pty, or over the link to the other Mac.
/// Both the main thread and the parsing thread write.
#[derive(Clone)]
enum Writer {
    Local(mpsc::Sender<Vec<u8>>),
    Remote(async_channel::Sender<ToRemote>),
}

impl Writer {
    fn write(&self, bytes: impl Into<Vec<u8>>) {
        match self {
            Self::Local(input) => {
                let _ = input.send(bytes.into());
            }
            Self::Remote(requests) => {
                let _ = requests.try_send(ToRemote::Input(bytes.into()));
            }
        }
    }
}

/// The screen and everything that reads the program's output, behind one lock: output is parsed
/// on the thread that reads it, as alacritty does, and the main thread takes the lock only to
/// draw or read the screen, never for the parse itself.
struct Engine {
    term: Term<EngineEvents>,
    processor: Processor,
    tap: SignalTap,
    links: LinkScanner,
    events: EngineEvents,
    /// The engine's events of the last parse, kept to reuse its room.
    drained: Vec<EngineEvent>,
    writer: Writer,
    /// What one parse found for the app, before it goes in the mailbox.
    told: Vec<TerminalEvent>,
    mailbox: Arc<Mailbox>,
}

/// What the parser leaves for the view, under a lock of its own that is only held to put things in
/// and take them out, so taking them never waits for a parse.
#[derive(Default)]
struct Mail {
    /// What the app should hear of, parsed and not yet taken.
    events: Vec<TerminalEvent>,
    /// The bytes parsed and not yet taken, kept only while someone follows the terminal.
    followed: Option<Vec<u8>>,
    /// The program asked to hear when the terminal turns light or dark (mode 2031), and the last
    /// scheme it was told.
    scheme_reports: Option<bool>,
}

/// The parser's mail for the view, and the bell it rings: once until the view takes the mail, so a
/// flood of output wakes the main thread once per frame at most rather than once per read.
struct Mailbox {
    mail: parking_lot::Mutex<Mail>,
    pending: AtomicBool,
    updates: async_channel::Sender<Update>,
}

impl Mailbox {
    /// False once the view is gone: then nobody reads on.
    fn wake(&self) -> bool {
        if self.pending.swap(true, Ordering::AcqRel) {
            return !self.updates.is_closed();
        }
        self.updates.try_send(Update::Output).is_ok()
    }
}

/// What the threads reading a terminal's program hand its output to.
struct Parser {
    engine: Arc<FairMutex<Engine>>,
    mailbox: Arc<Mailbox>,
}

impl Sink for Parser {
    fn output(&self, bytes: &[u8]) -> bool {
        profiling::scope!("terminal parse");
        crate::element::stats::output(bytes.len());
        feed(&self.engine, bytes);
        self.mailbox.wake()
    }

    fn exited(&self, code: Option<u32>) {
        let _ = self.mailbox.updates.try_send(Update::Exited(code));
    }
}

/// Parses output in pieces, letting go of the lock between them, so a frame never waits for a
/// long parse.
fn feed(engine: &FairMutex<Engine>, bytes: &[u8]) {
    for piece in bytes.chunks(PARSE_PIECE) {
        engine.lock().advance(piece);
    }
}

/// The screen, locked for as long as this lives: the parse waits meanwhile, so hold it briefly.
pub struct Screen<'a>(parking_lot::MutexGuard<'a, Engine>);

impl Deref for Screen<'_> {
    type Target = Term<EngineEvents>;

    fn deref(&self) -> &Self::Target {
        &self.0.term
    }
}

impl Screen<'_> {
    /// The screen rows changed since the last call, or none when every row may have (a resize, a
    /// scroll, new colours); then it starts counting again. Read in the same hold of the lock as
    /// the frame drawn from them.
    pub fn take_damage(&mut self) -> Option<Vec<usize>> {
        let term = &mut self.0.term;
        let rows = match term.damage() {
            TermDamage::Full => None,
            TermDamage::Partial(lines) => Some(lines.map(|line| line.line).collect()),
        };
        term.reset_damage();
        rows
    }
}

/// A look at the screen's bottom taken without waiting (see [`Terminal::glance`]).
pub struct Glance {
    /// As [`Terminal::screen_bottom`] reads it.
    pub bottom: Vec<String>,
    /// As [`Terminal::sync_deadline`] says it.
    pub sync_deadline: Option<Instant>,
}

pub struct Terminal {
    engine: Arc<FairMutex<Engine>>,
    mailbox: Arc<Mailbox>,
    writer: Writer,
    pty: Backend,
    size: GridSize,
}

impl Terminal {
    /// Starts a shell in `cwd`. The receiver says when its output was parsed and when it ends.
    pub fn spawn(
        cwd: &Path,
        size: GridSize,
        extra_env: &[(&str, &str)],
    ) -> anyhow::Result<(Self, async_channel::Receiver<Update>)> {
        Self::local(cwd, size, extra_env, None)
    }

    /// Runs `script` in the person's shell in `cwd`; the terminal ends (`Update::Exited`) with it.
    pub fn run(cwd: &Path, size: GridSize, script: &str) -> anyhow::Result<(Self, async_channel::Receiver<Update>)> {
        Self::local(cwd, size, &[], Some(script))
    }

    fn local(
        cwd: &Path,
        size: GridSize,
        extra_env: &[(&str, &str)],
        script: Option<&str>,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Update>)> {
        // The input channel comes first: the parser answers the shell's first questions through it,
        // perhaps before the pty is even handed back.
        let (input, pending) = mpsc::channel();
        let (engine, mailbox, updates) = Self::engine(Writer::Local(input.clone()), size);
        let parser = Arc::new(Parser { engine: Arc::clone(&engine), mailbox: Arc::clone(&mailbox) });
        let pty = Pty::spawn(cwd, size.cols, size.rows, extra_env, script, pending, parser)?;
        Ok((Self { engine, mailbox, writer: Writer::Local(input), pty: Backend::Local(pty), size }, updates))
    }

    /// A terminal for a pane on another Mac, drawn here at `size` until the other Mac says its
    /// own. The app feeds the output in and carries the requests over the link; a thread of the
    /// terminal's own parses what comes in.
    pub fn remote(size: GridSize) -> (Self, async_channel::Receiver<Update>, RemoteEnds) {
        let (remote, output, ends) = Remote::new();
        let writer = Writer::Remote(remote.requests());
        let (engine, mailbox, updates) = Self::engine(writer.clone(), size);
        let parser = Parser { engine: Arc::clone(&engine), mailbox: Arc::clone(&mailbox) };
        let started = std::thread::Builder::new().name("terminal-remote".into()).spawn(move || {
            while let Ok(event) = output.recv_blocking() {
                match event {
                    PtyEvent::Output(bytes) => {
                        if !parser.output(&bytes) {
                            break;
                        }
                    }
                    PtyEvent::Exited(code) => parser.exited(code),
                }
            }
        });
        if started.is_err() {
            // Without the thread the pane shows nothing that arrives; say it ended rather than hang.
            let _ = mailbox.updates.try_send(Update::Exited(None));
        }
        (Self { engine, mailbox, writer, pty: Backend::Remote(remote), size }, updates, ends)
    }

    fn engine(
        writer: Writer,
        size: GridSize,
    ) -> (Arc<FairMutex<Engine>>, Arc<Mailbox>, async_channel::Receiver<Update>) {
        let (sender, updates) = async_channel::unbounded();
        let mailbox =
            Arc::new(Mailbox { mail: parking_lot::Mutex::default(), pending: AtomicBool::new(false), updates: sender });
        let events = EngineEvents::default();
        let config = Config { scrolling_history: SCROLLBACK_LINES, ..Config::default() };
        let term = Term::new(config, &size, events.clone());
        let engine = Engine {
            term,
            processor: Processor::new(),
            tap: SignalTap::default(),
            links: LinkScanner::default(),
            events,
            drained: Vec::new(),
            writer,
            told: Vec::new(),
            mailbox: Arc::clone(&mailbox),
        };
        (Arc::new(FairMutex::new(engine)), mailbox, updates)
    }

    /// The screen and the parser, for a moment: every read of the screen goes through here.
    fn lock(&self) -> parking_lot::MutexGuard<'_, Engine> {
        profiling::scope!("terminal lock");
        self.engine.lock()
    }

    /// Whether the program runs on another Mac.
    pub fn is_remote(&self) -> bool {
        matches!(self.pty, Backend::Remote(_))
    }

    /// Tells a program that asked for reports that the terminal turned light or dark. Called as
    /// frames are drawn; does nothing until the scheme actually changes.
    pub fn report_scheme(&mut self) {
        let dark = palette::is_dark();
        let mut mail = self.mailbox.mail.lock();
        if mail.scheme_reports.is_some_and(|told| told != dark) {
            mail.scheme_reports = Some(dark);
            self.writer.write(scheme_report(dark));
        }
    }

    /// Feeds output to the screen here, on the caller's thread, as if the program had printed it:
    /// Akyba's own lines, and tests. What it brings is taken with [`Self::take_output`].
    pub fn advance(&self, bytes: &[u8]) {
        feed(&self.engine, bytes);
    }

    /// What output brought since the last call: the events for the app and, while someone follows
    /// the terminal, the bytes. Called by the view after each [`Update::Output`].
    pub fn take_output(&self) -> Output {
        // Cleared first: output parsed from here on wakes the view again.
        self.mailbox.pending.store(false, Ordering::Release);
        let mut mail = self.mailbox.mail.lock();
        let bytes = mail.followed.as_mut().map(std::mem::take).unwrap_or_default();
        Output { events: std::mem::take(&mut mail.events), bytes }
    }

    /// The screen's bottom and the open synchronized update, without waiting: none while a parse
    /// holds the screen. That parse wakes the view again when it's done, so a look skipped now is
    /// taken then, on the newer screen.
    pub fn glance(&self, lines: usize) -> Option<Glance> {
        let engine = self.engine.try_lock_unfair()?;
        Some(Glance {
            bottom: engine.screen_bottom(lines),
            sync_deadline: engine.processor.sync_timeout().sync_timeout(),
        })
    }

    /// Starts keeping the parsed bytes for [`Self::take_output`], and returns, in the same step, the
    /// bytes parsed before that were not yet taken (for those already following) and the bytes that
    /// draw the screen as it is now with `history` lines of scrollback (for the new follower): nothing
    /// is missed or heard twice.
    pub fn follow(&self, history: usize) -> (Vec<u8>, Vec<u8>) {
        let mut engine = self.lock();
        // A synchronized update half-received is held by the parser, not on the screen: shown now,
        // the copy has it and the rest follows.
        if engine.processor.sync_timeout().sync_timeout().is_some() {
            let engine = &mut *engine;
            engine.processor.stop_sync(&mut engine.term);
        }
        // The parser adds to the mail only while it holds the screen, as this does now.
        let before = self.mailbox.mail.lock().followed.replace(Vec::new()).unwrap_or_default();
        (before, crate::replay::replay_with_history(&engine.term, history))
    }

    /// Stops keeping the parsed bytes: nobody follows any more.
    pub fn unfollow(&self) {
        self.mailbox.mail.lock().followed = None;
    }

    /// When a synchronized update (DEC 2026) is open: the moment to show it even if its end never
    /// arrives.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.lock().processor.sync_timeout().sync_timeout()
    }

    /// Shows a synchronized update whose end marker did not arrive in time.
    pub fn flush_sync(&self) {
        let mut engine = self.lock();
        let engine = &mut *engine;
        engine.processor.stop_sync(&mut engine.term);
    }

    /// The screen, locked while the result lives: for drawing a frame. The parse waits meanwhile.
    pub fn term(&self) -> Screen<'_> {
        profiling::scope!("terminal lock frame");
        Screen(self.engine.lock())
    }

    /// The row the cursor is on as the screen shows now, whether or not the program draws one (an agent
    /// that draws its own keeps the terminal's there too); none when it's scrolled out of sight.
    pub fn cursor_row(&self) -> Option<usize> {
        self.lock().cursor_row()
    }

    /// How many columns the text in these `rows` of the screen, as it shows now, or the cursor in them
    /// reaches.
    pub fn text_width(&self, rows: std::ops::RangeInclusive<usize>) -> usize {
        self.lock().text_width(rows)
    }

    /// The screen's text, line by line, as it shows now (not scrolled back), trailing spaces cut.
    #[profiling::function]
    pub fn screen_text(&self) -> Vec<String> {
        self.lock().screen_text()
    }

    /// The last `lines` lines of the screen up to the last one with something on it, as
    /// `akyba_core::agents::choices::bottom` takes them from [`Self::screen_text`], without reading
    /// the rest of the screen into strings: it's asked on every batch of output.
    #[profiling::function]
    pub fn screen_bottom(&self, lines: usize) -> Vec<String> {
        self.lock().screen_bottom(lines)
    }

    /// The screen's text with each line whole: one too long for the terminal's width is one again.
    pub fn whole_lines(&self) -> Vec<String> {
        self.lock().lines_from(Line(0))
    }

    /// The same of everything printed here that's kept, what has scrolled off included.
    pub fn printed_lines(&self) -> Vec<String> {
        let engine = self.lock();
        engine.lines_from(engine.term.topmost_line())
    }

    pub fn mode(&self) -> TermMode {
        *self.lock().term.mode()
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Sizes the screen and the program for `size`. Returns the bytes parsed at the old size and not yet
    /// taken, for those following, who must hear them before the change.
    pub fn resize(&mut self, size: GridSize) -> Vec<u8> {
        if size == self.size || size.cols == 0 || size.rows == 0 {
            return Vec::new();
        }
        self.size = size;
        let before = {
            let mut engine = self.lock();
            engine.term.resize(size);
            // Taken while the screen is held, so no output parsed at the new size is among them.
            self.mailbox.mail.lock().followed.as_mut().map(std::mem::take).unwrap_or_default()
        };
        match &self.pty {
            Backend::Local(pty) => pty.resize(size.cols, size.rows),
            Backend::Remote(remote) => remote.ask(ToRemote::Resize(size)),
        }
        before
    }

    pub fn write(&mut self, bytes: impl Into<Vec<u8>>) {
        // Typing jumps back to the live screen, as in every terminal.
        {
            let mut engine = self.lock();
            if engine.term.grid().display_offset() != 0 {
                engine.term.scroll_display(Scroll::Bottom);
            }
        }
        self.writer.write(bytes);
    }

    /// Scrolls the scrollback by whole lines; positive is up.
    pub fn scroll(&mut self, lines: i32) {
        self.lock().term.scroll_display(Scroll::Delta(lines));
    }

    /// Starts selecting at a cell: by character, by word (double click) or by line (triple click).
    pub fn start_selection(&mut self, row: usize, col: usize, side: Side, clicks: usize) {
        let kind = match clicks {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let mut engine = self.lock();
        let point = engine.grid_point(row, col);
        engine.term.selection = Some(Selection::new(kind, point, side));
    }

    pub fn extend_selection(&mut self, row: usize, col: usize, side: Side) {
        let mut engine = self.lock();
        let point = engine.grid_point(row, col);
        if let Some(selection) = engine.term.selection.as_mut() {
            selection.update(point, side);
        }
    }

    pub fn clear_selection(&mut self) {
        self.lock().term.selection = None;
    }

    /// The selected text, or `None` when nothing (or only empty space) is selected.
    pub fn selected_text(&self) -> Option<String> {
        self.lock().term.selection_to_string().filter(|text| !text.trim().is_empty())
    }

    /// The link at a cell on screen: one the program marked (OSC 8), as Claude Code does, or an
    /// address written out in the text.
    pub fn link_at(&self, row: usize, col: usize) -> Option<Link> {
        self.lock().link_at(row, col)
    }

    /// The process group in the foreground here; none for a program on another Mac.
    pub fn foreground_pid(&self) -> Option<i32> {
        match &self.pty {
            Backend::Local(pty) => pty.foreground_pid(),
            Backend::Remote(_) => None,
        }
    }

    /// Whether what's typed here now doesn't show, as while a password is asked for.
    pub fn hides_typing(&self) -> bool {
        match &self.pty {
            Backend::Local(pty) => pty.hides_typing(),
            Backend::Remote(_) => false,
        }
    }

    pub fn shell_pid(&self) -> Option<u32> {
        match &self.pty {
            Backend::Local(pty) => pty.shell_pid(),
            Backend::Remote(_) => None,
        }
    }

    /// Ends the shell here. A program on another Mac goes on; this terminal only stops showing it.
    pub fn kill(&mut self) {
        match &mut self.pty {
            Backend::Local(pty) => pty.kill(),
            Backend::Remote(remote) => remote.ask(ToRemote::Detach),
        }
    }
}

impl Engine {
    /// The colour scheme, light or dark, as programs ask for it: once (`CSI ? 996 n`), or every time
    /// it changes once they turn reports on (`CSI ? 2031 h`). The engine doesn't know these.
    fn answer_scheme_requests(&mut self, bytes: &[u8]) {
        // One pass over the escapes, not three over every byte: this runs on all output.
        let (mut on, mut off, mut asked) = (false, false, false);
        for (at, _) in bytes.iter().enumerate().filter(|(_, byte)| **byte == 0x1b) {
            let rest = &bytes[at..];
            on |= rest.starts_with(b"\x1b[?2031h");
            off |= rest.starts_with(b"\x1b[?2031l");
            asked |= rest.starts_with(b"\x1b[?996n");
        }
        if on || off {
            // Turned off in the same output wins, as it came later or the program changed its mind.
            self.mailbox.mail.lock().scheme_reports = (!off).then(palette::is_dark);
        }
        if asked {
            self.writer.write(scheme_report(palette::is_dark()));
        }
    }

    /// Feeds program output to the screen, keeping what the app should know about for the view.
    fn advance(&mut self, bytes: &[u8]) {
        let signals = {
            profiling::scope!("terminal signals");
            self.tap.advance(bytes)
        };
        for signal in signals {
            match signal {
                Signal::StatusProbe => self.writer.write(PROBE_REPLY),
                Signal::Status(status) => self.told.push(TerminalEvent::Status(status)),
                Signal::Cwd(path) => self.told.push(TerminalEvent::Cwd(path)),
                Signal::PromptStart => self.told.push(TerminalEvent::PromptStart),
                Signal::Notification(text) => self.told.push(TerminalEvent::Notification(text)),
            }
        }
        if let Some(link) = self.links.feed(bytes) {
            self.told.push(TerminalEvent::PullRequestLink(link));
        }
        self.answer_scheme_requests(bytes);
        {
            profiling::scope!("terminal alacritty parse");
            self.processor.advance(&mut self.term, bytes);
        }
        let mut drained = std::mem::take(&mut self.drained);
        self.events.drain_into(&mut drained);
        for event in drained.drain(..) {
            match event {
                // Replies the program asked for: device attributes, cursor position…
                EngineEvent::PtyWrite(reply) => self.writer.write(reply.into_bytes()),
                // "What colour is your background?": how programs tell a light terminal from a dark one.
                EngineEvent::ColorRequest(index, reply) => {
                    let rgb = palette::requested(index, self.term.colors());
                    self.writer.write(reply(rgb).into_bytes());
                }
                EngineEvent::Title(title) => self.told.push(TerminalEvent::Title(Some(title))),
                EngineEvent::ResetTitle => self.told.push(TerminalEvent::Title(None)),
                EngineEvent::Bell => self.told.push(TerminalEvent::Bell),
                EngineEvent::ClipboardStore(_, text) => self.told.push(TerminalEvent::Copy(text)),
                _ => {}
            }
        }
        self.drained = drained;
        let mut mail = self.mailbox.mail.lock();
        mail.events.append(&mut self.told);
        if let Some(followed) = mail.followed.as_mut() {
            followed.extend_from_slice(bytes);
        }
    }

    /// The row the cursor is on as the screen shows now, whether or not the program draws one (an agent
    /// that draws its own keeps the terminal's there too); none when it's scrolled out of sight.
    fn cursor_row(&self) -> Option<usize> {
        let row = usize::try_from(self.term.grid().cursor.point.line.0).ok()? + self.term.grid().display_offset();
        (row < self.term.screen_lines()).then_some(row)
    }

    /// How many columns the text in these `rows` of the screen, as it shows now, or the cursor in them
    /// reaches.
    fn text_width(&self, rows: std::ops::RangeInclusive<usize>) -> usize {
        let grid = self.term.grid();
        let cursor = self.cursor_row().filter(|row| rows.contains(row)).map(|_| grid.cursor.point.column.0 + 1);
        let text = rows.filter_map(|row| {
            let at = viewport_to_point(grid.display_offset(), alacritty_terminal::index::Point::new(row, Column(0)));
            let cells = &grid[at.line];
            (0..grid.columns()).rev().find(|column| cells[Column(*column)].c != ' ').map(|column| column + 1)
        });
        text.chain(cursor).max().unwrap_or(0)
    }

    /// The screen's text, line by line, as it shows now (not scrolled back), trailing spaces cut.
    fn screen_text(&self) -> Vec<String> {
        let grid = self.term.grid();
        (0..self.term.screen_lines())
            .map(|line| {
                let row = &grid[alacritty_terminal::index::Line(i32::try_from(line).unwrap_or(i32::MAX))];
                let text: String = row.into_iter().map(|cell| cell.c).collect();
                text.trim_end().to_owned()
            })
            .collect()
    }

    /// The last `lines` lines of the screen up to the last one with something on it, as
    /// `akyba_core::agents::choices::bottom` takes them from [`Self::screen_text`], without reading
    /// the rest of the screen into strings: it's asked on every batch of output.
    fn screen_bottom(&self, lines: usize) -> Vec<String> {
        let grid = self.term.grid();
        let row = |line: usize| &grid[alacritty_terminal::index::Line(i32::try_from(line).unwrap_or(i32::MAX))];
        let used = (0..self.term.screen_lines())
            .rposition(|line| !row(line).into_iter().all(|cell| cell.c.is_whitespace()))
            .map_or(0, |last| last + 1);
        (used.saturating_sub(lines)..used)
            .map(|line| {
                let mut text: String = row(line).into_iter().map(|cell| cell.c).collect();
                text.truncate(text.trim_end().len());
                text
            })
            .collect()
    }

    fn lines_from(&self, first: Line) -> Vec<String> {
        let grid = self.term.grid();
        let mut lines = vec![String::new()];
        for line in first.0..=self.term.bottommost_line().0 {
            let line = Line(line);
            if let Some(last) = lines.last_mut() {
                last.extend((&grid[line]).into_iter().map(|cell| cell.c));
            }
            if !grid[line][self.term.last_column()].flags.contains(Flags::WRAPLINE) {
                lines.push(String::new());
            }
        }
        lines.iter().map(|line| line.trim_end().to_owned()).collect()
    }

    /// The grid point for a cell on screen (row and column counted from the top-left of the view).
    fn grid_point(&self, row: usize, col: usize) -> Point {
        let row = row.min(self.term.screen_lines().saturating_sub(1));
        let col = col.min(self.term.columns().saturating_sub(1));
        viewport_to_point(self.term.grid().display_offset(), Point::new(row, Column(col)))
    }

    /// The link at a cell on screen: one the program marked (OSC 8), as Claude Code does, or an
    /// address written out in the text.
    fn link_at(&self, row: usize, col: usize) -> Option<Link> {
        let point = self.grid_point(row, col);
        let grid = self.term.grid();
        if let Some(target) = grid[point].hyperlink().map(|link| link.uri().to_owned()) {
            // A marked link can run on over the next rows; it ends where the marking does.
            let same = |at: &Point| grid[*at].hyperlink().is_some_and(|link| link.uri() == target);
            let (mut start, mut end) = (point, point);
            while let Some(previous) = self.continues(start, false, same) {
                start = previous;
            }
            while let Some(next) = self.continues(end, true, same) {
                end = next;
            }
            return can_open(&target).then_some(Link { start, end, target });
        }

        // The whole line, across the rows it wrapped onto, since long addresses wrap.
        let wraps = |line: Line| grid[line][self.term.last_column()].flags.contains(Flags::WRAPLINE);
        let (mut first, mut last) = (point.line, point.line);
        while first > self.term.topmost_line() && wraps(first - 1) {
            first -= 1;
        }
        while last < self.term.bottommost_line() && wraps(last) {
            last += 1;
        }
        let columns = self.term.columns();
        let text: Vec<char> =
            (first.0..=last.0).flat_map(|line| grid[Line(line)].into_iter().map(|cell| cell.c)).collect();
        let index = usize::try_from(point.line.0 - first.0).ok()? * columns + point.column.0;
        let (range, target) = url_at(&text, index)?;
        let at = |index: usize| Some(Point::new(first + i32::try_from(index / columns).ok()?, Column(index % columns)));
        Some(Link { start: at(range.start)?, end: at(range.end - 1)?, target })
    }

    /// The next cell (or the one before) that is still the link `same` tells, from `at`: the very
    /// next one, or one on the next row past blank cells. A program that lays out its own text,
    /// as Claude Code does, breaks a long link's words onto a new row itself, leaving the rest of
    /// the row blank and perhaps indenting the next.
    fn continues(&self, at: Point, forward: bool, same: impl Fn(&Point) -> bool) -> Option<Point> {
        let grid = self.term.grid();
        let blank = |point: &Point| grid[*point].hyperlink().is_none() && matches!(grid[*point].c, ' ' | '\0');
        let mut cursor = self.neighbour(at, forward)?;
        while blank(&cursor) && (cursor.line.0 - at.line.0).abs() <= 1 {
            cursor = self.neighbour(cursor, forward)?;
        }
        // Blanks are skipped only to reach another row: within a row they end the link.
        let reached = cursor == self.neighbour(at, forward)? || cursor.line != at.line;
        (reached && (cursor.line.0 - at.line.0).abs() <= 1 && same(&cursor)).then_some(cursor)
    }

    /// The cell after (or before) a point, reading left to right and on to the next row.
    fn neighbour(&self, at: Point, forward: bool) -> Option<Point> {
        let last_column = self.term.last_column();
        match (forward, at.column) {
            (true, column) if column < last_column => Some(Point::new(at.line, column + 1)),
            (true, _) => (at.line < self.term.bottommost_line()).then(|| Point::new(at.line + 1, Column(0))),
            (false, Column(0)) => (at.line > self.term.topmost_line()).then(|| Point::new(at.line - 1, last_column)),
            (false, column) => Some(Point::new(at.line, column - 1)),
        }
    }
}

/// `CSI ? 997 ; 1 n` for dark, `; 2 n` for light.
fn scheme_report(dark: bool) -> Vec<u8> {
    format!("\x1b[?997;{}n", if dark { 1 } else { 2 }).into_bytes()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wrapped_line_is_read_whole() {
        let size = GridSize { cols: 20, rows: 6 };
        // No shell: only what the test feeds in is on the screen.
        let (terminal, _updates, _ends) = Terminal::remote(size);
        terminal.advance(b"Visit:\r\nhttps://claude.ai/oauth/authorize?code=true\r\ndone");
        let lines = terminal.whole_lines();
        assert_eq!(lines[..3], ["Visit:", "https://claude.ai/oauth/authorize?code=true", "done"]);
    }

    #[test]
    fn the_cursors_row_follows_the_screen_scrolled_back() {
        let size = GridSize { cols: 20, rows: 4 };
        // No shell: only what the test feeds in is on the screen.
        let (mut terminal, _updates, _ends) = Terminal::remote(size);
        terminal.advance(b"\x1b[?25lone\r\ntwo");
        assert_eq!(terminal.cursor_row(), Some(1), "hidden, it's still there");
        assert_eq!((terminal.text_width(0..=1), terminal.text_width(0..=0)), (4, 3), "the cursor after the text");
        terminal.advance(b"\r\nthree\r\nfour\r\nfive\r\nsix\x1b[2A");
        assert_eq!(terminal.cursor_row(), Some(1));
        terminal.scroll(2);
        assert_eq!(terminal.cursor_row(), Some(3));
        assert_eq!(terminal.text_width(2..=2), 5, "three, scrolled back to");
        terminal.advance(b"\x1b[2B");
        assert_eq!(terminal.cursor_row(), None, "scrolled out of sight");
    }

    #[test]
    fn what_scrolled_off_is_still_read() {
        let size = GridSize { cols: 20, rows: 4 };
        // No shell: only what the test feeds in is on the screen.
        let (terminal, _updates, _ends) = Terminal::remote(size);
        terminal.advance(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
        assert_eq!(terminal.printed_lines()[..6], ["one", "two", "three", "four", "five", "six"]);
        assert_eq!(terminal.whole_lines()[0], "three");
    }

    #[test]
    fn reports_the_colour_scheme_as_programs_expect() {
        assert_eq!(super::scheme_report(true), b"\x1b[?997;1n");
        assert_eq!(super::scheme_report(false), b"\x1b[?997;2n");
    }

    use super::*;

    #[test]
    fn the_screens_bottom_is_its_last_lines_with_something_on_them() {
        let size = GridSize { cols: 20, rows: 6 };
        // No shell: only what the test feeds in is on the screen.
        let (terminal, _updates, _ends) = Terminal::remote(size);
        terminal.advance(b"\x1b[2J\x1b[Hone\r\ntwo  \r\n\r\nfour\r\n");
        let whole = terminal.screen_text();
        assert_eq!(terminal.screen_bottom(3), akyba_core::agents::choices::bottom(&whole, 3));
        assert_eq!(terminal.screen_bottom(3), ["two", "", "four"]);
        assert_eq!(terminal.screen_bottom(12), ["one", "two", "", "four"]);
    }

    #[test]
    fn selects_and_copies_screen_text() {
        let size = GridSize { cols: 40, rows: 5 };
        // No shell: only what the test feeds in is on the screen.
        let (mut terminal, _updates, _ends) = Terminal::remote(size);
        terminal.advance(b"\x1b[2J\x1b[Hfirst line\r\nsecond word here");
        terminal.start_selection(1, 7, Side::Left, 2);
        assert_eq!(terminal.selected_text().as_deref(), Some("word"));
        terminal.start_selection(0, 0, Side::Left, 1);
        terminal.extend_selection(1, 5, Side::Right);
        assert_eq!(terminal.selected_text().as_deref(), Some("first line\nsecond"));
        terminal.clear_selection();
        assert_eq!(terminal.selected_text(), None);
    }

    #[test]
    fn finds_links_in_text_and_links_the_program_marked() {
        let size = GridSize { cols: 20, rows: 5 };
        // No shell: only what the test feeds in is on the screen.
        let (terminal, _updates, _ends) = Terminal::remote(size);
        // A written-out address that wraps onto the next row, then a marked link with other words.
        terminal.advance(b"\x1b[2J\x1b[Hsee https://acme.dev/a/long/path ok\r\n");
        terminal.advance(b"\x1b]8;;https://acme.dev/docs\x1b\\the docs\x1b]8;;\x1b\\ here");

        let written = terminal.link_at(1, 2).expect("the wrapped address");
        assert_eq!(written.target, "https://acme.dev/a/long/path");
        assert_eq!((written.start, written.end), (Point::new(Line(0), Column(4)), Point::new(Line(1), Column(11))));
        assert_eq!(terminal.link_at(0, 1), None);

        let marked = terminal.link_at(2, 5).expect("the marked link");
        assert_eq!(marked.target, "https://acme.dev/docs");
        assert_eq!((marked.start, marked.end), (Point::new(Line(2), Column(0)), Point::new(Line(2), Column(7))));
        assert_eq!(terminal.link_at(2, 10), None);
    }

    #[test]
    fn a_marked_link_broken_onto_a_new_row_is_one_link() {
        let size = GridSize { cols: 20, rows: 5 };
        // No shell: only what the test feeds in is on the screen.
        let (terminal, _updates, _ends) = Terminal::remote(size);
        // As Claude Code writes a long link's words: the row ends early, the next is indented.
        terminal.advance(b"\x1b[2J\x1b[H\x1b]8;;https://acme.dev/plan\x1b\\Manufacturing plan\x1b]8;;\x1b\\\r\n");
        terminal.advance(b"  \x1b]8;;https://acme.dev/plan\x1b\\upload\x1b]8;;\x1b\\ done");

        for (row, col) in [(0, 2), (1, 4)] {
            let link = terminal.link_at(row, col).expect("the link, from either row");
            assert_eq!((link.start, link.end), (Point::new(Line(0), Column(0)), Point::new(Line(1), Column(7))));
        }
        assert_eq!(terminal.link_at(1, 10), None);
    }

    #[test]
    fn output_is_parsed_off_the_callers_thread_and_followers_hear_every_byte_once() {
        let (terminal, updates, ends) = Terminal::remote(GridSize { cols: 40, rows: 6 });
        let wait = |text: &str| {
            assert_eq!(updates.recv_blocking(), Ok(Update::Output));
            let output = terminal.take_output();
            assert!(terminal.screen_text().iter().any(|line| line.contains(text)), "{:?}", terminal.screen_text());
            output
        };

        ends.output.send_blocking(PtyEvent::Output(b"\x1b]0;ABC-123\x07one\r\n".to_vec())).expect("open");
        let output = wait("one");
        assert_eq!(output.events, [TerminalEvent::Title(Some("ABC-123".into()))]);
        assert!(output.bytes.is_empty(), "nobody follows yet");

        // Parsed but not taken when someone starts following: the copy of the screen has it.
        ends.output.send_blocking(PtyEvent::Output(b"two\r\n".to_vec())).expect("open");
        assert_eq!(updates.recv_blocking(), Ok(Update::Output));
        let (before, screen) = terminal.follow(10);
        assert!(before.is_empty(), "nobody followed before");
        assert!(String::from_utf8_lossy(&screen).contains("two"));
        assert!(terminal.take_output().bytes.is_empty(), "two is in the copy, not heard again");

        ends.output.send_blocking(PtyEvent::Output(b"three\r\n".to_vec())).expect("open");
        assert_eq!(wait("three").bytes, b"three\r\n");
        terminal.unfollow();
        ends.output.send_blocking(PtyEvent::Output(b"four".to_vec())).expect("open");
        assert!(wait("four").bytes.is_empty(), "nobody follows any more");

        ends.output.send_blocking(PtyEvent::Exited(Some(0))).expect("open");
        assert_eq!(updates.recv_blocking(), Ok(Update::Exited(Some(0))));
    }

    #[test]
    fn runs_a_shell_and_reads_its_output_and_signals() {
        let size = GridSize { cols: 80, rows: 24 };
        let (mut terminal, output) =
            Terminal::spawn(Path::new("/tmp"), size, &[("TERM", "xterm-256color")]).expect("a shell starts");
        terminal.write(
            // A title, Claude's status, text for the clipboard ("copied", base64) and a pull request
            // link, which isn't typed whole: zsh holds a typed link back, and the output should find it.
            b"printf '\\033]0;ABC-236\\007\\033]7501;state=done:app=claude-code\\007\\033]52;c;Y29waWVk\\007'; echo akyba-$((40+2)); printf 'htt\\160s://github.com/acme/acme-web/pull/42\\n'; exit\r"
                .to_vec(),
        );

        // Parsed on the pty's own thread; the test only takes what it found.
        let mut events = Vec::new();
        while let Ok(update) = output.recv_blocking() {
            events.extend(terminal.take_output().events);
            if update != Update::Output {
                break;
            }
        }
        events.extend(terminal.take_output().events);
        let screen = terminal.screen_text().join("\n");
        assert!(screen.contains("akyba-42"), "screen: {screen}");
        assert!(events.contains(&TerminalEvent::Title(Some("ABC-236".into()))), "events: {events:?}");
        assert!(
            events.iter().any(|e| matches!(e, TerminalEvent::Status(s) if s.state == "done")),
            "events: {events:?}"
        );
        assert!(events.contains(&TerminalEvent::Copy("copied".into())), "events: {events:?}");
        assert!(
            events.contains(&TerminalEvent::PullRequestLink("https://github.com/acme/acme-web/pull/42".into())),
            "events: {events:?}"
        );
    }
}
