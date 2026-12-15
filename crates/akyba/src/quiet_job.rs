//! A command that runs for someone without its terminal showing: an agent's install or login in setup,
//! `gh`'s install and sign-in wherever Akyba offers them. Its row says what it's at in one sentence,
//! with one button; a second line is there only for a code to enter, a page to open, or "Show
//! details", which opens the terminal. The terminal opens by itself only when the command waits for
//! something to be typed (`akyba_core::job_screen`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use akyba_core::job_screen::{self, Reading};
use akyba_core::setup_job::{self, Doing};
use akyba_design::{color, icon, space, text};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, px,
};

use crate::chrome::{self, CONTROL_HEIGHT};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// Its terminal, wherever the row offers it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Details {
    Closed,
    Open,
    /// Opened by itself for a question, and not given the keyboard yet.
    Asking,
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
    details: Details,
    asked: Option<&'static str>,
    _end: Subscription,
}

/// How long a login waits before its page is offered to open by hand: by then the browser shows it.
const PAGE_AFTER: Duration = Duration::from_secs(15);

/// How tall the terminal is, when it's open.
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
        let (terminal, output) = TerminalView::run(&home, &crate::onboarding::setup_script(words, command)).ok()?;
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
            // A spike opens the details (`AKYBA_SETUP_DETAILS=1`).
            details: if std::env::var_os("AKYBA_SETUP_DETAILS").is_some() { Details::Open } else { Details::Closed },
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
        if screen != self.screen {
            self.screen = screen;
            self.since = Instant::now();
        }
        if self.ended() {
            return false;
        }
        let hidden = hides && self.hidden;
        self.hidden = hides;
        let reading = job_screen::read(&self.screen, hidden, self.since.elapsed());
        let asked = job_screen::opens(self.doing, &reading, self.since.elapsed());
        let offers_page = reading.page.is_some() && self.started.elapsed() >= PAGE_AFTER;
        let changed = reading != self.reading || asked != self.asked || offers_page != self.offers_page;
        self.offers_page = offers_page;
        // Once for each thing it asks: closed by hand, it stays closed.
        if asked.is_some() && asked != self.asked {
            self.details = Details::Asking;
        } else if asked.is_none() && self.asked.is_some() {
            // It has its answer and goes on by itself.
            self.details = Details::Closed;
        }
        (self.reading, self.asked) = (reading, asked);
        changed
    }

    /// Its command ended: what its screen shows now is the last of it.
    pub fn end(&mut self, cx: &App) {
        self.glance(cx);
        self.ended = Some(Instant::now());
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
    pub fn why(&self) -> Option<&'static str> {
        job_screen::why(&self.screen)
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
        self.is_open() && self.view.focus_handle(cx).is_focused(window)
    }

    /// Gives the terminal the keyboard, once, when it opened by itself for a question: what's typed
    /// then is its answer.
    pub fn answer(&mut self, window: &mut Window, cx: &mut App) {
        if self.details == Details::Asking {
            self.details = Details::Open;
            let focus = self.view.focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    fn is_open(&self) -> bool {
        self.details != Details::Closed
    }

    /// Opens or closes its terminal, which has the keyboard while it's open.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut App) {
        self.details = if self.is_open() { Details::Closed } else { Details::Open };
        if self.is_open() {
            window.focus(&self.view.focus_handle(cx), cx);
        }
    }
}

/// What a press does.
type Press = Box<dyn Fn(&mut Window, &mut App)>;

/// A row: on its line the name with one sentence under it, and one button. Nothing wraps: words that
/// don't fit end in …. What a job needs besides has a line of its own.
pub struct Line {
    title: SharedString,
    lead: Option<AnyElement>,
    sentence: SharedString,
    /// The sentence says what went wrong.
    problem: bool,
    control: Option<AnyElement>,
    code: Option<SharedString>,
    action: Option<AnyElement>,
    /// Whether the details are open, and what opens and closes them.
    details: Option<(bool, Press)>,
    terminal: Option<AnyElement>,
}

impl Line {
    pub fn new(title: impl Into<SharedString>, sentence: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            lead: None,
            sentence: sentence.into(),
            problem: false,
            control: None,
            code: None,
            action: None,
            details: None,
            terminal: None,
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

    /// Its one button, or what stands in its place.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// The code to enter, at the start of the second line.
    pub fn code(mut self, code: impl Into<SharedString>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// What's to press besides, at the end of the second line.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// "Show details" on the second line, and `terminal` under it while `open`.
    pub fn details(
        mut self,
        open: bool,
        terminal: impl IntoElement,
        toggle: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.details = Some((open, Box::new(toggle)));
        self.terminal = open.then(|| terminal.into_any_element());
        self
    }

    /// `job`'s details, when there's something to see there: it waits for typing, or it failed.
    pub fn job(self, job: &QuietJob, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        if self.problem || job.asks().is_some() { self.details(job.is_open(), job.view.clone(), toggle) } else { self }
    }

    /// What goes in the row's slab.
    pub fn render(self, cx: &App) -> AnyElement {
        let id = SharedString::from(format!("details-{}", self.title));
        // How far the name's first letter stands in from its box, for the code to start where it does.
        let medium = gpui_kit::Font { weight: FontWeight::MEDIUM, ..gpui_kit::font(chrome::look().sans) };
        let title_start = chrome::letter_start(&self.title, text::LABEL.size, &medium, cx);
        let inset = if self.lead.is_some() { icon::MD + space::SPACE_4 } else { 0. };
        let title = div()
            .truncate()
            .text_scale(text::LABEL)
            .line_height(px(text::LABEL.line_height))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::color(color::INK))
            .child(self.title);
        let sentence = if self.problem {
            chrome::problem(self.sentence).min_w_0()
        } else {
            div().text_color(theme::color(color::INK_MUTED)).child(self.sentence)
        };
        let sentence = sentence.truncate().text_scale(text::META).line_height(px(text::META.line_height));
        let line = || div().flex().items_center().justify_between().gap(len(space::SPACE_4)).h(len(CONTROL_HEIGHT));
        let first = line()
            .children(self.lead.map(|lead| div().flex_none().w(px(icon::MD)).child(lead)))
            .child(chrome::slab_words().gap(len(space::SPACE_0)).child(title).child(sentence))
            .children(self.control.map(|control| div().flex_none().child(control)));
        let code = self.code.map(|code| {
            let bold = gpui_kit::Font { weight: FontWeight::BOLD, ..gpui_kit::font(akyba_design::font::MONO) };
            let start = chrome::letter_start(&code, text::TITLE.size, &bold, cx);
            div()
                .flex_none()
                .ml(title_start - start)
                .font(bold)
                .text_scale(text::TITLE)
                .line_height(px(text::TITLE.line_height))
                .text_color(theme::color(color::INK))
                .child(code)
        });
        let details = self.details.map(|(open, toggle)| {
            div()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .text_color(theme::color(color::INK_MUTED))
                .hover(|words| words.text_color(theme::color(color::INK)))
                .child(if open { "Hide details" } else { "Show details" })
                .on_click(move |_, window, cx| toggle(window, cx))
        });
        let has_second = code.is_some() || details.is_some() || self.action.is_some();
        // Words alone need no button's height.
        let words_only = code.is_none() && self.action.is_none();
        let second = has_second.then(|| {
            line()
                .pl(px(inset))
                // Trimmed to their letters, as `slab_words` are.
                .when(words_only, |line| {
                    line.h(px(text::META.line_height)).mb(px(-4.)) // off-scale: the 4px under its baseline
                })
                .child(div().flex().items_center().min_w_0().children(code).children(details))
                .children(self.action.map(|action| div().flex_none().child(action)))
        });
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(first)
            .children(second)
            .children(
                self.terminal
                    .map(|terminal| chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(terminal)),
            )
            .into_any_element()
    }
}
