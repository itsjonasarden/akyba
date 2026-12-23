//! What an assistant learned, in its window's last tab: the rules it took from your words (each
//! on or off, changed or deleted), what it remembers, the commands it ran on this Mac, and what its runs
//! used this week. Every change is also what the phone shows: it's the same files.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use akyba_core::assistants::commands::Line;
use akyba_core::assistants::engine::Usage;
use akyba_core::assistants::learning::{Change, Fact, Rule};
use akyba_core::assistants::shape;
use akyba_design::{color, space, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};

use super::window::{leak, slab, slab_owned};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How far back the runs' use is added up.
const WEEK: i64 = 7 * 24 * 60 * 60;

pub struct Learned {
    assistant: String,
    rules: Vec<Rule>,
    facts: Vec<Fact>,
    usage: BTreeMap<String, Usage>,
    /// The commands it ran last, the newest first.
    commands: Vec<Line>,
    read: bool,
    /// The rule or fact being reworded, and its words.
    editing: Option<(String, Entity<InputState>)>,
    reading: Option<Task<()>>,
    listening: Option<Subscription>,
    _shown: Subscription,
}

impl Learned {
    pub fn new(assistant: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            assistant,
            rules: Vec::new(),
            facts: Vec::new(),
            usage: BTreeMap::new(),
            commands: Vec::new(),
            read: false,
            editing: None,
            reading: None,
            listening: None,
            // A rule learned in the conversation shows here as the assistants are read again.
            _shown: cx.observe_global::<super::Shown>(|this: &mut Self, cx| this.load(cx)),
        };
        this.load(cx);
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let learned = super::learned(&self.assistant, cx);
        let since = crate::git::worktrees_view::now() - WEEK;
        let usage = super::usage(&self.assistant, since, cx);
        let commands = super::command_history(&self.assistant, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let ((rules, facts), usage, commands) = (learned.await, usage.await, commands.await);
            let _ = this.update(cx, |this, cx| {
                (this.rules, this.facts, this.usage, this.commands, this.read) = (rules, facts, usage, commands, true);
                cx.notify();
            });
        }));
    }

    /// Changes a rule or a fact, then shows what it learned after.
    fn change(&mut self, id: &str, change: Change, cx: &mut Context<Self>) {
        let changing = super::change_learned(&self.assistant, id, change, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (rules, facts) = changing.await;
            let _ = this.update(cx, |this, cx| {
                (this.rules, this.facts) = (rules, facts);
                cx.notify();
            });
        }));
    }

    /// Opens a rule's or a fact's words to change; Return keeps them.
    fn edit(&mut self, id: String, words: String, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| InputState::new(window, cx).default_value(words));
        field.update(cx, |field, cx| field.focus(window, cx));
        let editing = id.clone();
        self.listening = Some(cx.subscribe(&field, move |this, field, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => {
                let text = field.read(cx).value().trim().to_owned();
                this.editing = None;
                if !text.is_empty() {
                    this.change(&editing, Change::Edit { text }, cx);
                }
                cx.notify();
            }
            InputEvent::Blur => {
                this.editing = None;
                cx.notify();
            }
            _ => {}
        }));
        self.editing = Some((id, field));
        cx.notify();
    }

    /// A rule or a fact: its words (a field while they're changed), where it came from, and its
    /// switch, reword and delete.
    fn render_item(&self, id: &str, words: &str, detail: String, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.editing.as_ref().filter(|(editing, _)| editing == id).map(|(_, field)| field.clone());
        let view = cx.weak_entity();
        let switched = id.to_owned();
        let switch = chrome::switch(leak(format!("assistant-learned-{id}")), on, move |on, _, cx| {
            let (change, switched) = (if *on { Change::On } else { Change::Off }, switched.clone());
            let _ = view.update(cx, |this, cx| this.change(&switched, change, cx));
        });
        let (reworded, deleted, words_now) = (id.to_owned(), id.to_owned(), words.to_owned());
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(
                chrome::icon_button(gpui_kit::ElementId::Name(format!("assistant-reword-{id}").into()), "pencil", true)
                    .tooltip(chrome::tip("Change the words"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit(reworded.clone(), words_now.clone(), window, cx);
                    })),
            )
            .child(
                chrome::icon_button(gpui_kit::ElementId::Name(format!("assistant-forget-{id}").into()), "trash", true)
                    .tooltip(chrome::tip("Delete"))
                    .on_click(cx.listener(move |this, _, _, cx| this.change(&deleted, Change::Delete, cx))),
            )
            .child(div().pl(len(space::SPACE_3)).child(switch));
        match editing {
            Some(field) => chrome::slab(false)
                .flex()
                .items_center()
                .gap(len(space::SPACE_6))
                .child(div().flex_1().min_w_0().child(chrome::input(&field)))
                .child(controls)
                .into_any_element(),
            None => slab_owned(words.to_owned(), Some(detail), controls.into_any_element()),
        }
    }
}

impl Render for Learned {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        // The first heading takes no room over it: the tabs' 16 is the room.
        rows = rows.child(chrome::heading("Rules", Some(self.rules.len())).px_0().pt_0());
        if self.read && self.rules.is_empty() {
            rows = rows.child(note(
                "None yet. Tell it in the conversation, as you'd tell a person: “Mail from acme-web is never urgent.”",
            ));
        }
        for rule in self.rules.clone() {
            let mut detail = rule.scope.clone().unwrap_or_else(|| "Every source".to_owned());
            if !rule.why.is_empty() {
                let _ = write!(detail, " · From “{}”", rule.why);
            }
            rows = rows.child(self.render_item(&rule.id, &rule.text, detail, rule.on, cx));
        }
        rows = rows.child(chrome::heading("What it remembers", Some(self.facts.len())).px_0());
        if self.read && self.facts.is_empty() {
            rows = rows.child(note("Nothing yet. What you tell it about people and work stays here."));
        }
        for fact in self.facts.clone() {
            rows = rows.child(self.render_item(&fact.id, &fact.text, fact.date.clone(), fact.on, cx));
        }
        rows = rows.child(chrome::heading("Commands it ran", Some(self.commands.len())).px_0());
        if self.read && self.commands.is_empty() {
            rows = rows.child(note("None yet. Settings has what it may run without asking, and what never."));
        }
        let now = crate::git::worktrees_view::now();
        for line in &self.commands {
            rows = rows.child(command_line(line, now));
        }
        rows = rows.child(chrome::heading("Runs this week", None).px_0());
        if self.read && self.usage.is_empty() {
            rows = rows.child(note("It hasn't run this week."));
        }
        for (kind, usage) in &self.usage {
            rows = rows.child(slab(
                shape::run_kind(kind),
                None,
                quiet(shape::usage_words(usage)).into_any_element(),
                false,
            ));
        }
        rows
    }
}

/// A command it ran: the command, when, what came of it and whether you said yes first, and the end of
/// what it said.
pub fn command_line(line: &Line, now: i64) -> AnyElement {
    let mut detail = format!("{} · {}", shape::when_here(line.at, now), line.outcome());
    if line.asked {
        detail.push_str(" · after your yes");
    }
    chrome::slab(false)
        .flex()
        .flex_col()
        .gap(len(space::SPACE_2))
        .child(super::window::slab_title(line.command.clone(), Some(detail)))
        .children((!line.output.is_empty()).then(|| {
            div()
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .text_color(theme::color(color::INK_FAINT))
                .child(line.output.clone())
        }))
        .into_any_element()
}

/// Words in a slab of their own, where a list is empty.
pub fn note(words: &'static str) -> AnyElement {
    chrome::slab(false)
        .flex()
        .items_center()
        .child(chrome::slab_words().child(quiet(words.to_owned())))
        .into_any_element()
}

fn quiet(words: String) -> gpui_kit::Div {
    div()
        .text_scale(text::LABEL)
        .line_height(px(text::LABEL.line_height))
        .text_color(theme::color(color::INK_MUTED))
        .child(words)
}
