//! A command that runs for someone without its terminal showing: an agent's install or login in setup,
//! `gh`'s install and sign-in wherever Akyba offers them. Its row is as high as every other: one
//! sentence, and at the end one button, with a quiet one before it (Cancel, Show log). Only three things
//! go under that line: a code to enter, the log someone asked for, and the terminal, while the command
//! waits for something to be typed (`akyba_core::grid::job_screen`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use akyba_core::git::setup_job::{self, Doing};
use akyba_core::grid::job_screen::{self, Reading};
use akyba_design::{color, icon, space, text};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, ElementId, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled as _, Subscription, Window, div, px,
};

use crate::chrome::{self, CONTROL_HEIGHT};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// What it printed, as its row shows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Log {
    Closed,
    Open,
    /// Open, and its text was copied.
    Copied,
}

pub struct QuietJob {
    view: Entity<TerminalView>,
    doing: Doing,
    /// When its command ended, once it has.
    ended: Option<Instant>,
    /// What its screen showed last, and since when.
    screen: Vec<String>,
    since: Instant,
    pub reading: Reading,
    /// What's typed didn't show at the last look either: once can be a program starting.
    hidden: bool,
    started: Instant,
    /// Its browser may not have opened: the page is offered.
    offers_page: bool,
    /// It has said nothing for long.
    slow: bool,
    /// What it printed, read while that can be shown.
    printed: Vec<String>,
    log: Log,
    log_scroll: ScrollHandle,
    /// The question that was given the keyboard last.
    answering: Option<&'static str>,
    asked: Option<&'static str>,
    _end: Subscription,
}

/// How long a login waits before its page is offered to open by hand: by then the browser shows it.
const PAGE_AFTER: Duration = Duration::from_secs(15);

/// How tall the terminal is, while it asks for something.
const TERMINAL_HEIGHT: f32 = 180.; // off-scale: a dozen lines of an installer's output

impl QuietJob {
    /// Starts `command` in the person's home, shown in its terminal as `words`; `ended` is told as it
    /// ends. None without a home or a shell.
    pub fn start<T: 'static>(
        words: &str,
        command: &str,
        doing: Doing,
        ended: impl Fn(&mut T, &mut Context<T>) + 'static,
        cx: &mut Context<T>,
    ) -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let (terminal, output) =
            TerminalView::run(&home, &crate::shell::onboarding::setup_script(words, command)).ok()?;
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        let end = cx.subscribe(&view, move |this, _, event, cx| {
            if *event == TerminalViewEvent::Exited {
                ended(this, cx);
            }
        });
        Some(Self {
            view,
            doing,
            ended: None,
            screen: Vec::new(),
            since: Instant::now(),
            reading: Reading::default(),
            hidden: false,
            started: Instant::now(),
            offers_page: false,
            slow: false,
            printed: Vec::new(),
            // A spike opens the log (`AKYBA_SETUP_LOG=1`).
            log: if std::env::var_os("AKYBA_SETUP_LOG").is_some() { Log::Open } else { Log::Closed },
            log_scroll: ScrollHandle::new(),
            answering: None,
            asked: None,
            _end: end,
        })
    }

    /// Reads its screen; true when that changes what the row says.
    pub fn glance(&mut self, cx: &App) -> bool {
        let (screen, hides) = {
            let terminal = self.view.read(cx).terminal();
            (terminal.whole_lines(), terminal.hides_typing())
        };
        let printed = screen != self.screen;
        if printed {
            self.screen = screen;
            self.since = Instant::now();
            self.printed = job_screen::log(&self.view.read(cx).terminal().printed_lines());
        }
        if self.ended() {
            return false;
        }
        let was_slow = self.slow;
        self.slow = job_screen::slow(self.doing, self.since.elapsed());
        let hidden = hides && self.hidden;
        self.hidden = hides;
        let reading = job_screen::read(&self.screen, hidden, self.since.elapsed());
        let asked = job_screen::opens(self.doing, &reading, self.since.elapsed());
        let offers_page = reading.page.is_some() && self.started.elapsed() >= PAGE_AFTER;
        let changed = reading != self.reading || asked != self.asked || offers_page != self.offers_page;
        let shows = self.slow != was_slow || (printed && self.log != Log::Closed);
        self.offers_page = offers_page;
        (self.reading, self.asked) = (reading, asked);
        changed || shows
    }

    /// Its command ended: what its screen shows now is the last of it.
    pub fn end(&mut self, cx: &App) {
        self.glance(cx);
        self.ended = Some(Instant::now());
        self.log_scroll.scroll_to_bottom();
    }

    pub fn ended(&self) -> bool {
        self.ended.is_some()
    }

    /// Nothing more is to be expected of it (`setup_job::Look::late`).
    pub fn late(&self) -> bool {
        self.ended.is_some_and(|at| at.elapsed() >= setup_job::GRACE || self.why().is_some())
    }

    /// Its whole screen, as last read.
    pub fn screen(&self) -> &[String] {
        &self.screen
    }

    /// Why it didn't work, when that's clear.
    fn why(&self) -> Option<&'static str> {
        job_screen::why(&self.screen)
    }

    /// `result` ("Didn't install.") and why, as far as what it printed says.
    pub fn outcome(&self, result: &str) -> String {
        job_screen::outcome(result, &self.printed)
    }

    /// Whether it has been silent so long that its row says so.
    pub fn slow(&self) -> bool {
        self.slow && !self.ended()
    }

    /// What it asks for, in words, when only typing gives it.
    pub fn asks(&self) -> Option<&'static str> {
        self.asked.filter(|_| !self.ended())
    }

    /// The page to open by hand, for a login that has waited a while.
    pub fn page(&self) -> Option<&str> {
        self.reading.page.as_deref().filter(|_| self.offers_page && !self.ended())
    }

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.asks().is_some() && self.view.focus_handle(cx).is_focused(window)
    }

    /// Gives the terminal the keyboard, once for each question: what's typed then is its answer.
    pub fn answer(&mut self, window: &mut Window, cx: &mut App) {
        let asks = self.asks();
        if asks.is_some() && asks != self.answering {
            let focus = self.view.focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.answering = asks;
    }

    /// Opens or closes what it printed, at its end: that's where it says what went wrong.
    pub fn toggle_log(&mut self) {
        self.log = if self.log == Log::Closed { Log::Open } else { Log::Closed };
        self.log_scroll.scroll_to_bottom();
    }

    fn copy_log(&mut self, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.printed.join("\n")));
        self.log = Log::Copied;
    }
}

/// What it printed, to read, select and copy: as high as its lines, up to `LOG_LINES`, then it scrolls.
pub fn log_box(
    id: u64,
    printed: &[String],
    copied: bool,
    scroll: &ScrollHandle,
    copy: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let line = text::META.line_height;
    // A fence longer than any in the text, so the text stays as it was printed.
    let fence = "`".repeat(printed.iter().map(|line| line.matches('`').count()).max().unwrap_or(0) + 3);
    let plain = StyleRefinement::default()
        .p_0()
        .m_0()
        .bg(gpui_kit::transparent_black())
        .border_0()
        .text_size(px(text::META.size))
        .line_height(px(line));
    let words = gpui_kit::component::text::TextView::markdown(
        ("job-log", id),
        format!("{fence}\n{}\n{fence}", printed.join("\n")),
    )
    .style(gpui_kit::component::text::TextViewStyle::default().code_block(plain))
    .selectable(true)
    .font_family(akyba_design::font::MONO)
    .text_scale(text::META)
    .line_height(px(line))
    .text_color(theme::color(color::INK_BODY));
    // As wide as "Copied", so it stays where it is.
    let width = chrome::text_width("Copied", text::LABEL, theme::weight(text::LABEL), cx) + px(2. * space::SPACE_3);
    let lines = div()
        .id(("job-log-lines", id))
        .flex_1()
        .min_w_0()
        .max_h(px(line * LOG_LINES))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .child(words);
    // On the first line, which a button is higher than; its words end where the lines' room does.
    let copy = div().flex_none().flex().items_center().h(px(line)).mr(px(-space::SPACE_3)).child(
        chrome::quiet_button(("copy-log", id), if copied { "Copied" } else { "Copy" })
            .min_w(width)
            .justify_end()
            .on_click(move |_, window, cx| copy(window, cx)),
    );
    chrome::card()
        .p(len(space::SPACE_4))
        .child(div().flex().items_start().gap(len(space::SPACE_4)).child(lines).child(copy))
        .into_any_element()
}

/// The most lines of a log that show at once.
const LOG_LINES: f32 = 8.;

/// A row: on its line the name with one sentence under it, and at the end its button, with a quiet one
/// before it. Nothing wraps: words that don't fit end in ….
pub struct Line {
    title: SharedString,
    lead: Option<AnyElement>,
    sentence: SharedString,
    /// The sentence says what went wrong.
    problem: bool,
    quiet: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    control: Option<AnyElement>,
    /// A code to enter, and the button that copies it.
    code: Option<(SharedString, AnyElement)>,
    under: Option<AnyElement>,
}

impl Line {
    pub fn new(title: impl Into<SharedString>, sentence: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            lead: None,
            sentence: sentence.into(),
            problem: false,
            quiet: None,
            control: None,
            code: None,
            under: None,
        }
    }

    /// A row whose sentence says what went wrong.
    pub fn failed(title: impl Into<SharedString>, why: impl Into<SharedString>) -> Self {
        Self { problem: true, ..Self::new(title, why) }
    }

    /// The mark before its words, `icon::MD` wide.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// Its button, or what stands in its place.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// What can be pressed besides, in quiet words before the button: Cancel, Show log.
    pub fn quiet(
        mut self,
        id: impl Into<ElementId>,
        words: &'static str,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.quiet = Some(chrome::quiet_button(id, words).on_click(move |_, window, cx| press(window, cx)));
        self
    }

    /// The code to enter, under the line, with the button that copies it right beside it.
    pub fn code(mut self, code: impl Into<SharedString>, copy: impl IntoElement) -> Self {
        self.code = Some((code.into(), copy.into_any_element()));
        self
    }

    /// What stands under the line, as wide as the row: a log, a terminal.
    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.under = Some(under.into_any_element());
        self
    }

    /// `job`'s own part: its terminal while it asks for something, and its log, offered once it failed
    /// or is slow. `change` changes the job where it's kept.
    pub fn job(
        mut self,
        job: &QuietJob,
        change: impl Fn(&mut App, &mut dyn FnMut(&mut QuietJob, &mut App)) + Clone + 'static,
        cx: &App,
    ) -> Self {
        if job.asks().is_some() {
            return self.under(chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(job.view.clone()));
        }
        if job.printed.is_empty() || !(self.problem || job.slow()) {
            return self;
        }
        let id = job.view.entity_id().as_u64();
        if self.problem {
            let toggle = change.clone();
            let words = if job.log == Log::Closed { "Show log" } else { "Hide log" };
            self = self.quiet(("job-log-toggle", id), words, move |_, cx| toggle(cx, &mut |job, _| job.toggle_log()));
        }
        if self.problem && job.log == Log::Closed {
            return self;
        }
        let copy = move |_: &mut Window, cx: &mut App| change(cx, &mut |job, cx| job.copy_log(cx));
        self.under(log_box(id, &job.printed, job.log == Log::Copied, &job.log_scroll, copy, cx))
    }

    /// What goes in the row's slab.
    pub fn render(self, cx: &App) -> AnyElement {
        // How far the name's first letter stands in from its box, for the code to start where it does.
        let medium = gpui_kit::Font { weight: theme::name_weight(), ..gpui_kit::font(chrome::look().sans) };
        let title_start = chrome::letter_start(&self.title, text::LABEL.size, &medium, cx);
        let inset = if self.lead.is_some() { icon::MD + space::SPACE_4 } else { 0. };
        let title = div()
            .truncate()
            .text_scale(text::LABEL)
            .line_height(px(text::LABEL.line_height))
            .font_weight(theme::name_weight())
            .text_color(theme::color(color::INK))
            .child(self.title);
        // A row whose name says it all has no sentence, and its name centres on the line.
        let has_sentence = !self.sentence.is_empty();
        let sentence = if self.problem {
            chrome::problem(self.sentence).min_w_0()
        } else {
            div().text_color(theme::color(color::INK_MUTED)).child(self.sentence)
        };
        let sentence = sentence.truncate().text_scale(text::META).line_height(px(text::META.line_height));
        let line = || div().flex().items_center().h(len(CONTROL_HEIGHT));
        // On its own, a quiet button's words end where a button's edge would, not its room around them.
        let alone = self.quiet.is_some() && self.control.is_none();
        let first = line()
            .gap(len(space::SPACE_4))
            .children(self.lead.map(|lead| div().flex_none().w(px(icon::MD)).child(lead)))
            .child(
                chrome::slab_words()
                    .gap(len(space::SPACE_0))
                    .child(title)
                    .when(has_sentence, |words| words.child(sentence)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .when(alone, |end| end.mr(px(-space::SPACE_3)))
                    .children(self.quiet)
                    .children(self.control),
            );
        let code = self.code.map(|(code, copy)| {
            let bold = gpui_kit::Font { weight: FontWeight::BOLD, ..gpui_kit::font(akyba_design::font::MONO) };
            let start = chrome::letter_start(&code, text::TITLE.size, &bold, cx);
            let code = div()
                .flex_none()
                .ml(title_start - start)
                .font(bold)
                .text_scale(text::TITLE)
                .line_height(px(text::TITLE.line_height))
                .text_color(theme::color(color::INK))
                .child(code);
            line().pl(px(inset)).gap(len(space::SPACE_5)).child(code).child(copy)
        });
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(first)
            .children(code)
            .children(self.under)
            .into_any_element()
    }
}
