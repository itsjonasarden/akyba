//! An assistant's conversation, in its window: the same look as an agent pane's conversation mode
//! (what you wrote to the right, its answers in Markdown, the message box under them), and its cards
//! in it: the digest, what couldn't wait, a draft or a call waiting for your yes in the question
//! card, a rule it learned with Undo. It's never a terminal: you write, and the assistant answers in
//! its own time, as on the phone.

use akyba_core::agents::state::AgentState;
use akyba_core::assistants::held::{HeldCall, Input, Shown};
use akyba_core::assistants::on_screen::Stack;
use akyba_core::assistants::service::Act;
use akyba_core::assistants::shape::{self, Body, NoticedLine, Shape};
use akyba_core::assistants::telling::Link;
use akyba_core::assistants::thread::Message;
use akyba_design::{color, icon, shadow, space, text, tone};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, FollowMode,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, list, prelude::FluentBuilder as _,
    px,
};

use crate::agents::conversation_view::{answer_row, markdown, message_box, send_button, you_said};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How many of the newest messages are read at first, and how many more each time you ask.
const PAGE: usize = 200;
/// How far past the visible rows the list draws, so a scroll shows them at once.
const OVERDRAW: f32 = 800.; // off-scale: about a screen

/// The column of a call's input names, so their values share an edge; a longer name wraps in it.
const NAMES: f32 = 104.; // off-scale: two short words

/// A row of the list.
#[derive(Clone, PartialEq)]
enum Line {
    /// Older messages are there to read.
    Earlier,
    Message(usize),
    /// It's writing an answer.
    Working,
    /// Nothing said yet.
    Empty,
}

/// You wrote in a reply card, which is now the whole conversation.
pub struct Wrote;

pub struct Conversation {
    assistant: String,
    /// Shown as a reply card: the message it shows, of those it steps through; `None` for the whole
    /// conversation.
    card: Option<Stack>,
    name: String,
    messages: Vec<Message>,
    /// There are older messages than those read.
    earlier: bool,
    most: usize,
    lines: Vec<Line>,
    list: ListState,
    composer: Entity<TextareaState>,
    /// The draft being edited before it's sent, by its message, and the words as edited.
    editing: Option<(u64, Entity<TextareaState>)>,
    /// What went wrong the last time you wrote or pressed a button.
    failed: Option<String>,
    /// The held calls opened to what's exactly sent, by their messages.
    exact: Vec<u64>,
    /// Cards whose button was pressed and haven't answered yet.
    pressed: Vec<u64>,
    read: bool,
    /// What it could be asked, shown while nothing was said; none until they're read.
    examples: Option<Vec<&'static str>>,
    reading: Option<Task<()>>,
    _composer: Subscription,
    _shown: Subscription,
}

impl Conversation {
    pub fn new(assistant: String, name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::shown_as(assistant, name, None, window, cx)
    }

    /// As a reply card, showing a message of `stack` at a time. What it shows counts as read only
    /// once you've looked: it's marked by whoever shows it.
    pub fn card(assistant: String, name: String, stack: Stack, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::shown_as(assistant, name, Some(stack), window, cx)
    }

    fn shown_as(
        assistant: String,
        name: String,
        card: Option<Stack>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = format!("Write to {name}");
        let composer =
            cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(1, 6).submit_on_enter(true));
        // Return sends; Shift-Return starts a new line, as in an agent's conversation.
        let subscription = cx.subscribe_in(&composer, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.send(window, cx);
            }
        });
        // A spike can fill the message box (`AKYBA_ASSISTANT_TEXT`), for pictures of it.
        if let Ok(typed) = std::env::var("AKYBA_ASSISTANT_TEXT") {
            composer.update(cx, |composer, cx| composer.set_value(typed, window, cx));
        }
        // Bottom up, as a chat is, following its end while it's scrolled there.
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        // Whatever it says, and every card's answer, comes as the assistants are read again.
        let shown = cx.observe_global::<super::Shown>(|this: &mut Self, cx| this.load(cx));
        let mut this = Self {
            assistant,
            card,
            name,
            messages: Vec::new(),
            earlier: false,
            most: PAGE,
            lines: Vec::new(),
            list,
            composer,
            editing: None,
            failed: None,
            // A spike opens the calls (`AKYBA_ASSISTANT_EXACT`), for pictures of them.
            exact: std::env::var("AKYBA_ASSISTANT_EXACT").into_iter().filter_map(|id| id.parse().ok()).collect(),
            pressed: Vec::new(),
            read: false,
            examples: None,
            reading: None,
            _composer: subscription,
            _shown: shown,
        };
        this.load(cx);
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    /// The message a reply card shows; `None` once it's the whole conversation.
    pub fn shown_card(&self) -> Option<u64> {
        self.card.as_ref().and_then(Stack::shown)
    }

    /// What a reply card has to show now, oldest first.
    pub fn update_card(&mut self, messages: &[u64], cx: &mut Context<Self>) {
        if let Some(stack) = &mut self.card {
            let before = stack.clone();
            stack.update(messages);
            if *stack != before {
                cx.notify();
            }
        }
    }

    /// The reply card becomes the whole conversation, which is read.
    pub fn open_up(&mut self, cx: &mut Context<Self>) {
        if self.card.take().is_some() {
            super::read(&self.assistant, cx);
            cx.notify();
        }
    }

    /// Gives the message box the keyboard.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));
    }

    /// Whether the keyboard is in it: the message box, a draft being edited, or its text.
    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        let fields = std::iter::once(&self.composer).chain(self.editing.as_ref().map(|(_, field)| field));
        fields.into_iter().any(|field| field.focus_handle(cx).contains_focused(window, cx))
    }

    /// Whether `focus` is its message box's.
    pub fn is_message_box(&self, focus: &gpui_kit::FocusHandle, cx: &App) -> bool {
        self.composer.focus_handle(cx) == *focus
    }

    /// What's typed and not sent.
    pub fn typed(&self, cx: &App) -> String {
        self.composer.read(cx).value().to_string()
    }

    /// Puts words back in the message box.
    pub fn put_back(&self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.set_value(words, window, cx));
    }

    /// It's writing, as last read.
    fn is_working(&self, cx: &App) -> bool {
        super::shown(cx).0.iter().any(|row| row.id == self.assistant && row.working)
    }

    /// What it does now, in words.
    fn doing(&self, cx: &App) -> Option<String> {
        super::shown(cx).0.iter().find(|row| row.id == self.assistant).and_then(|row| row.doing.clone())
    }

    /// Reads the thread again, off the main thread; it's marked read once it's in front of you.
    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = super::thread(&self.assistant, self.most, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (messages, earlier) = reading.await;
            let _ = this.update(cx, |this, cx| {
                let newest = messages.last().map(|message| message.id);
                // A turn that starts or ends changes its last line, with no new message yet.
                let working = this.lines.contains(&Line::Working) != this.is_working(cx);
                let changed = this.messages != messages || this.earlier != earlier || !this.read || working;
                let before = std::mem::replace(&mut this.messages, messages);
                this.earlier = earlier;
                this.read = true;
                this.read_examples(cx);
                this.pressed
                    .retain(|card| this.messages.iter().any(|message| message.id == *card && message.state.is_none()));
                if changed {
                    this.sync_lines(&before, cx);
                    if newest.is_some() && this.card.is_none() {
                        super::read(&this.assistant, cx);
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Reads what it could be asked, once, when nothing was said yet.
    fn read_examples(&mut self, cx: &mut Context<Self>) {
        if !self.messages.is_empty() || self.examples.is_some() {
            return;
        }
        let known = super::shown(cx).1.iter().find(|assistant| assistant.id == self.assistant).cloned();
        let Some(assistant) = known else { return };
        self.examples = Some(Vec::new());
        let reading = super::examples(assistant, cx);
        cx.spawn(async move |this, cx| {
            let examples = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.examples = Some(examples);
                // The row grew: it's measured again.
                this.list.splice(0..this.lines.len(), this.lines.len());
                cx.notify();
            });
        })
        .detach();
    }

    /// The rows the list shows, from the messages; rows that stay the same keep their place.
    fn sync_lines(&mut self, before: &[Message], cx: &App) {
        let working = self.is_working(cx);
        let mut lines = Vec::new();
        if self.earlier {
            lines.push(Line::Earlier);
        }
        lines.extend((0..self.messages.len()).map(Line::Message));
        if working {
            lines.push(Line::Working);
        }
        if lines.is_empty() {
            lines.push(Line::Empty);
        }
        // What changed is redrawn from the first row that differs: a card's answer, a new message.
        let same = self
            .lines
            .iter()
            .zip(&lines)
            .take_while(|(old, new)| match (old, new) {
                (Line::Message(old), Line::Message(new)) => before.get(*old) == self.messages.get(*new),
                _ => old == new,
            })
            .count();
        let (old, new) = (self.lines.len(), lines.len());
        self.list.splice(same..old, new - same);
        self.lines = lines;
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.composer.read(cx).value().trim().to_owned();
        if words.is_empty() {
            return;
        }
        self.composer.update(cx, |composer, cx| composer.set_value("", window, cx));
        self.failed = None;
        if self.card.is_some() {
            self.open_up(cx);
            cx.emit(Wrote);
        }
        self.list.set_follow_mode(FollowMode::Tail);
        let view = cx.weak_entity();
        super::say(
            &self.assistant,
            &words,
            None,
            move |why, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.failed = Some(why);
                    cx.notify();
                });
            },
            cx,
        );
        cx.notify();
    }

    /// Presses a card's button.
    fn act(&mut self, card: u64, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        if act == Act::Edit && self.editing.as_ref().is_none_or(|(editing, _)| *editing != card) {
            // Edit first opens the draft's words to change; Send then sends them as changed.
            let words =
                self.messages.iter().find(|message| message.id == card).and_then(|message| match &message.card {
                    Some(akyba_core::assistants::thread::Card::Draft { text, .. }) => Some(text.clone()),
                    _ => None,
                });
            let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 12));
            field.update(cx, |field, cx| {
                field.set_value(words.unwrap_or_default(), window, cx);
                field.focus(window, cx);
            });
            self.editing = Some((card, field));
            cx.notify();
            return;
        }
        let editing = if act == Act::Edit { self.editing.take() } else { None };
        let text = editing.as_ref().map(|(_, field)| field.read(cx).value().to_string());
        self.send_act(card, act, text, editing, cx);
    }

    /// Answers a line of a card; none for every line.
    fn act_on(&mut self, card: u64, act: Act, line: Option<String>, _: &mut Window, cx: &mut Context<Self>) {
        self.send_act(card, act, line, None, cx);
    }

    fn send_act(
        &mut self,
        card: u64,
        act: Act,
        text: Option<String>,
        editing: Option<(u64, Entity<TextareaState>)>,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        self.pressed.push(card);
        let view = cx.weak_entity();
        super::act(
            &self.assistant,
            card,
            act,
            text,
            move |outcome, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.pressed.retain(|pressed| *pressed != card);
                    if let Err(why) = outcome {
                        this.failed = Some(why);
                        // Nothing went: the words as you changed them are still there.
                        this.editing = this.editing.take().or(editing);
                    }
                    this.load(cx);
                    cx.notify();
                });
            },
            cx,
        );
        cx.notify();
    }

    fn render_line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let last = at + 1 == self.lines.len();
        let shown = match self.lines.get(at) {
            Some(Line::Earlier) => div()
                .id("assistant-earlier")
                .flex()
                .cursor_pointer()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .hover(|style| style.text_color(theme::color(color::INK_MUTED)))
                .child("Earlier messages")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.most += PAGE;
                    this.load(cx);
                }))
                .into_any_element(),
            Some(Line::Message(index)) => match self.messages.get(*index) {
                Some(message) => self.render_message(message, cx),
                None => div().into_any_element(),
            },
            Some(Line::Working) => div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_2))
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(chrome::state_mark(AgentState::Working))
                .child(self.doing(cx).unwrap_or_else(|| "Writing…".to_owned()))
                .child(chrome::button("assistant-stop", "Stop", false).ml_auto().on_click(cx.listener(
                    |this, _, _, cx| {
                        super::stop(&this.assistant, cx);
                        cx.notify();
                    },
                )))
                .into_any_element(),
            Some(Line::Empty) => {
                let view = cx.weak_entity();
                let pick = move |example: &'static str, window: &mut Window, cx: &mut App| {
                    let _ = view.update(cx, |this, cx| {
                        this.put_back(format!("{example}."), window, cx);
                        this.focus(window, cx);
                    });
                };
                let words = if self.read {
                    format!("What should {} do for you?", self.name)
                } else {
                    "Reading the conversation…".to_owned()
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words))
                    .child(super::window::example_rows(self.examples.as_deref().unwrap_or_default(), pick))
                    .into_any_element()
            }
            None => div().into_any_element(),
        };
        // The last row is as far from the message box as from the row above it: its room under it and
        // the gap over the box make up a row's.
        div()
            .pb(len(if last { space::SPACE_4 - space::SPACE_1 } else { space::SPACE_4 }))
            .child(shown)
            .into_any_element()
    }

    fn render_message(&self, message: &Message, cx: &mut Context<Self>) -> AnyElement {
        let id = message.id;
        match shape::shape(message) {
            Shape::You(words) => you_said(&words, None),
            Shape::Answer(words) => answer(id, &words),
            Shape::Telling { source, place, needs_you, links, text, also } => {
                Self::render_telling(id, (&source, &place, needs_you), &links, &text, &also)
            }
            Shape::Note(words) => quiet(div().child(words)).into_any_element(),
            Shape::Digest { text, muted } => {
                let kept = (muted > 0).then(|| {
                    let words = if muted == 1 {
                        "1 item kept out by your rules".to_owned()
                    } else {
                        format!("{muted} items kept out by your rules")
                    };
                    quiet(div().child(words))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(heading("inbox", "Digest", message.at))
                    .child(answer(id, &text))
                    .children(kept)
                    .into_any_element()
            }
            Shape::Urgent { title, why, source } => chrome::panel()
                .h_auto()
                .flex_none()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .p(len(space::SPACE_3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .child(chrome::state_mark(AgentState::NeedsYou))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(text::LABEL)
                                .font_weight(theme::name_weight())
                                .text_color(theme::color(color::INK))
                                .child(title),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_scale(text::META)
                                .text_color(theme::color(color::INK_MUTED))
                                .child(source),
                        ),
                )
                .when(!why.is_empty(), |card| {
                    card.child(div().text_scale(text::BODY).text_color(theme::color(color::INK_BODY)).child(why))
                })
                .into_any_element(),
            Shape::Ask { question, body, answers } => self.render_ask(id, question, body, answers, cx),
            Shape::Answered { question, body, outcome } => chrome::panel()
                .h_auto()
                .flex_none()
                .p_0()
                .child(chrome::ask_bar(question))
                .child(self.card_body(id, body, cx))
                .child(quiet(div().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(outcome)))
                .into_any_element(),
            Shape::Noticed { title, lines, all } => self.render_noticed(id, title, &lines, all, cx),
            Shape::Learned { text, memory, undone } => {
                let what = if memory { "Remembered" } else { "Learned" };
                Self::undoable(id, "sprout", format!("{what}: {text}"), undone.then_some("Undone"), cx)
            }
            Shape::Reminder { text, outcome } => Self::undoable(id, "calendar-clock", text, outcome, cx),
            Shape::Job { text, outcome } => Self::undoable(id, "list-checks", text, outcome, cx),
        }
    }

    /// A line for something the assistant did for you, with Undo until there's an outcome to say.
    fn undoable(
        id: u64,
        icon_name: &'static str,
        words: String,
        outcome: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let end = match outcome {
            Some(outcome) => quiet(div().child(outcome)).into_any_element(),
            None => chrome::button(("assistant-undo", id), "Undo", false)
                .on_click(cx.listener(move |this, _, window, cx| this.act(id, Act::Undo, window, cx)))
                .into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .child(chrome::icon(icon_name, icon::SM, theme::color(color::INK_FAINT)))
            .child(
                div().flex_1().min_w_0().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(words),
            )
            .child(end)
            .into_any_element()
    }

    /// What it noticed this week: each line with its answers, and one for them all. It waits for nobody, so
    /// it has no ring.
    fn render_noticed(
        &self,
        id: u64,
        title: String,
        lines: &[NoticedLine],
        all: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let waiting = self.pressed.contains(&id);
        let open = lines.iter().filter(|line| line.outcome.is_none()).count();
        let answer = |name: &'static str, index: usize, words: &'static str, act: Act, line: Option<String>| {
            chrome::button((name, id * 8 + index as u64), words, false).on_click(cx.listener(
                move |this, _, window, cx| {
                    if !this.pressed.contains(&id) {
                        this.act_on(id, act, line.clone(), window, cx);
                    }
                },
            ))
        };
        let rows = lines.iter().enumerate().map(|(index, line)| {
            let end = match line.outcome {
                Some(outcome) => quiet(div().child(outcome)).into_any_element(),
                None => div()
                    .flex()
                    .flex_none()
                    .gap(len(space::SPACE_1))
                    .child(answer("assistant-remember", index, line.yes, Act::Remember, Some(line.id.clone())))
                    .child(answer("assistant-refuse", index, "No", Act::Refuse, Some(line.id.clone())))
                    .into_any_element(),
            };
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .min_h(len(akyba_design::size::CONTROL))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(text::BODY)
                        .text_color(theme::color(color::INK_BODY))
                        .child(line.text.clone()),
                )
                .child(end)
        });
        let all = (open > 1 && !waiting)
            .then(|| div().flex().justify_end().child(answer("assistant-remember-all", 7, all, Act::Remember, None)));
        chrome::panel()
            .h_auto()
            .flex_none()
            .p_0()
            .child(chrome::ask_bar(title))
            .child(div().flex().flex_col().gap(len(space::SPACE_2)).p(len(space::SPACE_3)).children(rows).children(all))
            .into_any_element()
    }

    /// What a job's look found, as the assistant told it: a quiet line of where it came from (or that it
    /// needs your answer, in orange words, the one colour it has), a link to each conversation, the
    /// message as any of its answers, and the small things in a quiet line under it.
    fn render_telling(
        id: u64,
        (source, place, needs_you): (&str, &str, bool),
        links: &[Link],
        text: &str,
        also: &str,
    ) -> AnyElement {
        let open = links.iter().enumerate().map(|(index, link)| {
            let words = if links.len() == 1 || link.name.is_empty() {
                format!("Open in {}", if source.is_empty() { "browser" } else { source })
            } else {
                format!("Open {}", link.name)
            };
            let url = link.url.clone();
            chrome::quiet_button(("assistant-told-open", id * 8 + index as u64), words)
                .on_click(move |_, _, cx| cx.open_url(&url))
                .into_any_element()
        });
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(len(space::SPACE_2))
            .min_h(len(chrome::CONTROL_HEIGHT))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .when(needs_you, |head| {
                head.child(div().text_color(theme::color(color::STATUS_NEEDS_YOU)).child("Needs your answer"))
                    .when(!place.is_empty(), |head| head.child("·"))
            })
            .child(place.to_owned())
            .child(div().flex_1());
        // One link sits on that line; several, a row of their own under the message, by name, their
        // words on the message's edge.
        let (one, several) = if links.len() > 1 { (Vec::new(), open.collect()) } else { (open.collect(), Vec::new()) };
        let several = (!several.is_empty())
            .then(|| div().flex().flex_wrap().items_center().ml(px(-space::SPACE_3)).children(several));
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(head.children(one))
            .children((!text.trim().is_empty()).then(|| answer(id, text)))
            .children((!also.is_empty()).then(|| quiet(div().child(format!("Also: {also}")))))
            .children(several)
            .into_any_element()
    }

    /// A draft or a call waiting for your yes, in the question card: the question, what it would
    /// send (a field while you edit a draft's words), and its answers.
    fn render_ask(
        &self,
        id: u64,
        question: String,
        body: Body,
        answers: Vec<(Act, &'static str)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self.editing.as_ref().filter(|(card, _)| *card == id).map(|(_, field)| field.clone());
        let waiting = self.pressed.contains(&id);
        // The answers as an agent's question card draws them: numbered rows to the card's edges, the
        // first on the pressed fill, 4 under the last.
        let mut rows = div().flex().flex_col().pb(len(space::SPACE_1));
        if waiting {
            rows = rows.child(quiet(div().px(len(space::SPACE_3)).py(len(space::SPACE_2)).child("On its way…")));
        } else if editing.is_some() {
            rows = rows
                .child(
                    answer_row(("assistant-send-edited", id), "1. Send as edited", true)
                        .on_click(cx.listener(move |this, _, window, cx| this.act(id, Act::Edit, window, cx))),
                )
                .child(answer_row(("assistant-keep", id), "2. Cancel", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.editing = None;
                        cx.notify();
                    },
                )));
        } else {
            for (index, (act, words)) in answers.into_iter().enumerate() {
                rows = rows.child(
                    answer_row(
                        ("assistant-answer", id * 8 + index as u64),
                        format!("{}. {words}", index + 1),
                        index == 0,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.act(id, act, window, cx))),
                );
            }
        }
        let body = match editing {
            Some(field) => div()
                .px(len(space::SPACE_3))
                .py(len(space::SPACE_2))
                .bg(theme::tone(tone::WASH))
                .child(chrome::text_area(&field, None))
                .into_any_element(),
            None => self.card_body(id, body, cx),
        };
        chrome::ringed_panel(chrome::glow_color(shadow::GLOW_NEEDS_YOU))
            .h_auto()
            .flex_none()
            .p_0()
            .child(chrome::ask_bar(question))
            .child(body)
            .child(rows)
            .into_any_element()
    }

    /// What a draft or a call would send, whole, set apart from the question over it and the answers
    /// under it: on the wash, 8 in, as the answers' words are.
    fn card_body(&self, id: u64, body: Body, cx: &mut Context<Self>) -> AnyElement {
        let wash = div()
            .px(len(space::SPACE_3))
            .py(len(space::SPACE_2))
            .bg(theme::tone(tone::WASH))
            .text_color(theme::color(color::INK_BODY));
        match body {
            Body::Reply(words) if words.is_empty() => div().into_any_element(),
            Body::Reply(words) | Body::Words(words) => wash.text_scale(text::BODY).child(words).into_any_element(),
            Body::Call(call) => {
                let exact = self.exact_call(id, &call, cx);
                wash.flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .children((!call.inputs.is_empty()).then(|| input_rows(call.inputs)))
                    .child(exact)
                    .into_any_element()
            }
        }
    }

    /// A held call's exact tool name, which opens the call as it's sent.
    fn exact_call(&self, id: u64, call: &HeldCall, cx: &mut Context<Self>) -> AnyElement {
        let name = div().flex_1().min_w_0().font_family(akyba_design::font::MONO).child(call.tool.clone());
        let line = quiet(div()).flex().items_center().gap(len(space::SPACE_2)).child(name);
        if call.exact.is_empty() {
            return line.into_any_element();
        }
        let open = self.exact.contains(&id);
        let line = line
            .id(("assistant-as-sent", id))
            .cursor_pointer()
            .hover(|style| style.text_color(theme::color(color::INK)))
            .child("As sent")
            .child(chrome::fold_chevron(open))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.exact.contains(&id) {
                    this.exact.retain(|opened| *opened != id);
                } else {
                    this.exact.push(id);
                }
                // The list keeps a row's height until it's told of a change.
                if let Some(at) = this.lines.iter().position(|line| {
                    matches!(line, Line::Message(index) if this.messages.get(*index).is_some_and(|message| message.id == id))
                }) {
                    this.list.splice(at..at + 1, 1);
                }
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(line)
            .children(open.then(|| code(call.exact.clone())))
            .into_any_element()
    }
}

impl EventEmitter<Wrote> for Conversation {}

impl Conversation {
    /// A reply card: "2 more" over the message it shows, whole, scrolling inside when it's long, and
    /// the message box under it.
    fn render_card(
        &self,
        stack: &Stack,
        send: gpui_kit::Stateful<gpui_kit::Div>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = stack.shown().and_then(|id| self.messages.iter().find(|message| message.id == id)).cloned();
        let more = stack.more();
        let step = (more > 0).then(|| {
            div()
                .id("assistant-card-more")
                .flex()
                .flex_none()
                .cursor_pointer()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .hover(|style| style.text_color(theme::color(color::INK_MUTED)))
                .child(format!("{more} more"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(stack) = &mut this.card {
                        stack.step();
                    }
                    super::read(&this.assistant, cx);
                    cx.notify();
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .children(step)
            .child(
                div().id("assistant-card-words").flex_1().min_h_0().overflow_y_scroll().child(
                    div().pb(len(space::SPACE_3)).children(shown.map(|message| self.render_message(&message, cx))),
                ),
            )
            .children(self.failed.clone().map(|why| chrome::problem(why).py(len(space::SPACE_2))))
            // A click into it gives it the keyboard; the card round it keeps it where it was otherwise.
            .child(
                div()
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.focus(window, cx)),
                    )
                    .child(message_box(None, None, &self.composer, send)),
            )
            .into_any_element()
    }
}

impl Render for Conversation {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let written = !self.composer.read(cx).value().trim().is_empty();
        let send = send_button(written).on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
        if let Some(stack) = self.card.clone() {
            return self.render_card(&stack, send, cx);
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            // What went wrong, and the message box: the gap between cards.
            .gap(len(space::SPACE_1))
            .child(
                list(self.list.clone(), cx.processor(|this, at: usize, _, cx| this.render_line(at, cx)))
                    .flex_1()
                    .min_h_0()
                    .w_full(),
            )
            .children(self.failed.clone().map(|why| chrome::problem(why).py(len(space::SPACE_2))))
            .child(message_box(None, None, &self.composer, send))
            .into_any_element()
    }
}

/// A card's heading: its icon, what it is, and when it came.
fn heading(icon_name: &'static str, words: &'static str, at: i64) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_MUTED))
        .child(chrome::icon(icon_name, icon::SM, theme::color(color::INK_FAINT)))
        .child(words)
        .child(div().text_color(theme::color(color::INK_FAINT)).child(when(at)))
}

/// When something came, on this Mac's clock.
fn when(at: i64) -> String {
    shape::when_here(at, crate::git::worktrees_view::now())
}

/// What a call would send, one input under the other; a group's stand in under its name.
fn input_rows(inputs: Vec<Input>) -> gpui_kit::Div {
    let row = |input: Input| {
        let Some(name) = input.name else { return shown_value(input.value) };
        let name = quiet(div()).line_height(px(text::BODY.line_height)).child(name);
        if matches!(input.value, Shown::Group(_) | Shown::Code(_)) {
            let within = div().pl(len(space::SPACE_3)).child(shown_value(input.value));
            div().flex().flex_col().gap(len(space::SPACE_1)).child(name).child(within).into_any_element()
        } else {
            div()
                .flex()
                .items_start()
                .gap(len(space::SPACE_3))
                .child(name.w(px(NAMES)).flex_none())
                .child(div().flex_1().min_w_0().child(shown_value(input.value)))
                .into_any_element()
        }
    };
    div().flex().flex_col().gap(len(space::SPACE_2)).children(inputs.into_iter().map(row))
}

fn shown_value(value: Shown) -> AnyElement {
    let words = |words: String| div().text_scale(text::BODY).line_height(px(text::BODY.line_height)).child(words);
    match value {
        Shown::Text(text) => words(text).into_any_element(),
        Shown::Nothing(word) => words(word.to_owned()).text_color(theme::color(color::INK_FAINT)).into_any_element(),
        Shown::List(values) => div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .children(values.into_iter().map(shown_value))
            .into_any_element(),
        Shown::Group(inputs) => input_rows(inputs).into_any_element(),
        Shown::Code(json) => code(json).into_any_element(),
    }
}

/// JSON as it's sent, a line each, so its indents stay.
fn code(json: String) -> gpui_kit::Div {
    div().text_scale(text::META).font_family(akyba_design::font::MONO).child(json)
}

/// Its answer: heading lines drawn as names are, at most 450, and the Markdown between them with
/// its bold taken out (`shape::blocks`), so nothing in it is heavier than a name.
fn answer(id: u64, words: &str) -> AnyElement {
    let mut column = div().flex().flex_col().gap(len(space::SPACE_3));
    for (index, block) in shape::blocks(words).into_iter().enumerate() {
        column = column.child(match block {
            shape::Block::Heading(words) => div()
                .text_scale(text::BODY)
                .font_weight(theme::name_weight())
                .text_color(theme::color(color::INK))
                .child(words)
                .into_any_element(),
            shape::Block::Text(words) => markdown(format!("assistant-{id}-{index}"), words),
        });
    }
    column.into_any_element()
}

fn quiet(element: gpui_kit::Div) -> gpui_kit::Div {
    element.text_scale(text::META).text_color(theme::color(color::INK_MUTED))
}
