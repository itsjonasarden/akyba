//! What an assistant was told it does, as it was each time that changed, in its Settings: when, and what
//! changed, the newest first. One opened shows its words and jobs with what's different from now marked,
//! and brings them back.

use akyba_core::assistants::jobs::Job;
use akyba_core::assistants::length::{self, Length};
use akyba_core::assistants::personality::{Level, Personality};
use akyba_core::assistants::versions::{Side, Version, compared};
use akyba_design::{color, icon, space, text, tone};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, Context, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText, Subscription, Task, Window, div, px,
};

use super::learned::note;
use super::window::slab_title;
use crate::chrome;
use crate::theme::{self, TypeScale as _, len};

/// An assistant's versions, with how it is now.
#[derive(Default)]
pub struct Shown {
    pub versions: Vec<Version>,
    pub text: String,
    pub personality: Personality,
    pub length: Length,
    pub jobs: Vec<Job>,
}

pub struct Versions {
    assistant: String,
    shown: Shown,
    /// The number of the one that's opened.
    opened: Option<u64>,
    problem: Option<String>,
    read: bool,
    reading: Option<Task<()>>,
    _read_again: Subscription,
}

impl Versions {
    pub fn new(assistant: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            assistant,
            shown: Shown::default(),
            opened: None,
            problem: None,
            read: false,
            reading: None,
            _read_again: cx.observe_global::<super::Shown>(Self::load),
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = super::versions(&self.assistant, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let shown = reading.await;
            let _ = this.update(cx, |this, cx| {
                (this.shown, this.read) = (shown, true);
                cx.notify();
            });
        }));
    }

    fn restore(&mut self, number: u64, cx: &mut Context<Self>) {
        let id = self.assistant.clone();
        let view = cx.weak_entity();
        super::changing(
            move |service| service.restore(&id, number, super::now()),
            move |outcome, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.problem = outcome.err();
                    if this.problem.is_none() {
                        // The newest is what it went back to.
                        this.opened = None;
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }

    fn render_version(&self, index: usize, version: &Version, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let (number, open) = (version.number, self.opened == Some(version.number));
        let detail = [version.when(now), version.by_words(now)].join(" · ");
        let row = div()
            .id(("assistant-version", index))
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(open))
            .child(slab_title(version.changed.clone(), Some(detail)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.opened = (this.opened != Some(number)).then_some(number);
                this.problem = None;
                cx.notify();
            }));
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(row)
            .children(open.then(|| self.render_opened(index, version, cx)))
            .into_any_element()
    }

    /// The version's words and jobs beside now's, and the way back to it.
    fn render_opened(&self, index: usize, version: &Version, cx: &mut Context<Self>) -> AnyElement {
        let number = version.number;
        let mut parts = div().flex().flex_col().gap(len(space::SPACE_4)).pl(len(icon::SM + space::SPACE_3));
        // The newest is how it is now, so nothing in it is marked.
        if index > 0 {
            parts = parts.child(quiet("What going back would change"));
        }
        let text = compared(&version.text, &self.shown.text);
        if !text.is_empty() {
            parts = parts.child(part("What it does", marked(&text, cx)));
        }
        let jobs = version.jobs_beside(&self.shown.jobs);
        if !jobs.is_empty() {
            let lines = jobs.into_iter().map(|line| marked(&[line], cx));
            parts = parts.child(part("What it does on its own", div().flex().flex_col().children(lines)));
        }
        let (then, is) = (&version.personality, &self.shown.personality);
        if then.level != is.level {
            let levels = [(Side::Now, format!("{} ", is.level.name())), (Side::Then, then.level.name().to_owned())];
            parts = parts.child(part("Personality", marked(&levels, cx)));
        }
        if then.own != is.own && (then.level == Level::Own || is.level == Level::Own) {
            parts = parts.child(part("How it talks", marked(&compared(&then.own, &is.own), cx)));
        }
        let (then, is) = (&version.length, &self.shown.length);
        if then.level != is.level {
            let levels = [(Side::Now, format!("{} ", is.level.name())), (Side::Then, then.level.name().to_owned())];
            parts = parts.child(part("Length", marked(&levels, cx)));
        }
        if then.own != is.own && (then.level == length::Level::Own || is.level == length::Level::Own) {
            parts = parts.child(part("How long it writes", marked(&compared(&then.own, &is.own), cx)));
        }
        // The newest is how it is now.
        let restore = (index > 0).then(|| {
            div().flex().justify_end().child(
                chrome::button("assistant-version-restore", "Restore", false)
                    .on_click(cx.listener(move |this, _, _, cx| this.restore(number, cx))),
            )
        });
        let problem = self.problem.clone().map(|problem| chrome::problem(problem).text_scale(text::META));
        parts.children(restore).children(problem).into_any_element()
    }
}

impl Render for Versions {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = super::now();
        let rows: Vec<AnyElement> = (self.shown.versions.iter().enumerate())
            .map(|(index, version)| self.render_version(index, version, now, cx))
            .collect();
        let empty = self.read && rows.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .children(rows)
            .children(empty.then(|| note("Nothing changed yet. Each time what it does changes, it's kept here.")))
    }
}

fn part(title: &'static str, words: impl IntoElement) -> gpui_kit::Div {
    div().flex().flex_col().gap(len(space::SPACE_1)).child(quiet(title)).child(words)
}

fn quiet(words: &'static str) -> gpui_kit::Div {
    div()
        .text_scale(text::META)
        .line_height(px(text::META.line_height))
        .text_color(theme::color(color::INK_MUTED))
        .child(words)
}

/// Runs of words, marked as a diff marks them: green for what going back brings, red and struck out for what
/// it takes away.
fn marked(runs: &[(Side, String)], cx: &App) -> gpui_kit::Div {
    let mut words = String::new();
    let mut marks = Vec::new();
    for (side, run) in runs {
        let start = words.len();
        words.push_str(run);
        let hue = match side {
            Side::Both => continue,
            Side::Then => cx.theme().success,
            Side::Now => cx.theme().danger,
        };
        let gone = (*side == Side::Now).then(|| StrikethroughStyle { thickness: px(1.), color: None });
        let style = HighlightStyle {
            background_color: Some(hue.opacity(tone::DIFF_WORD.get())),
            strikethrough: gone,
            ..HighlightStyle::default()
        };
        marks.push((start..start + run.trim_end().len(), style));
    }
    div()
        .text_scale(text::LABEL)
        .line_height(px(text::LABEL.line_height))
        .text_color(theme::color(color::INK_BODY))
        .child(StyledText::new(words).with_highlights(marks))
}
