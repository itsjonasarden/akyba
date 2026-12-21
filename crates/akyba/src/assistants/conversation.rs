//! An assistant's conversation, in its window: the same look as an agent pane's conversation mode
//! (what you wrote to the right, its answers in Markdown, the message box under them), and its cards
//! in it: the digest, what couldn't wait, a draft or a call waiting for your yes in the question
//! card, a rule it learned with Undo. It's never a terminal: you write, and the assistant answers in
//! its own time, as on the phone.

use akyba_core::agents::state::AgentState;
use akyba_core::assistants::service::Act;
use akyba_core::assistants::shape::{self, Shape};
use akyba_core::assistants::thread::Message;
use akyba_design::{color, icon, shadow, space, text, tone};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FollowMode, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, list, prelude::FluentBuilder as _, px,
};

use crate::agents::conversation_view::{answer_row, markdown, message_box, send_button, you_said};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How many of the newest messages are read at first, and how many more each time you ask.
const PAGE: usize = 200;
/// How far past the visible rows the list draws, so a scroll shows them at once.
const OVERDRAW: f32 = 800.; // off-scale: about a screen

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

pub struct Conversation {
    assistant: String,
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
    /// Cards whose button was pressed and haven't answered yet.
    pressed: Vec<u64>,
    read: bool,
    reading: Option<Task<()>>,
    _composer: Subscription,
    _shown: Subscription,
}

impl Conversation {
    pub fn new(assistant: String, name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            name,
            messages: Vec::new(),
            earlier: false,
            most: PAGE,
            lines: Vec::new(),
            list,
            composer,
            editing: None,
            failed: None,
            pressed: Vec::new(),
            read: false,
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

    /// Reads the thread again, off the main thread; it's marked read once it's in front of you.
    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = super::thread(&self.assistant, self.most, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (messages, earlier) = reading.await;
            let _ = this.update(cx, |this, cx| {
                let newest = messages.last().map(|message| message.id);
                let changed = this.messages != messages || this.earlier != earlier || !this.read;
                let before = std::mem::replace(&mut this.messages, messages);
                this.earlier = earlier;
                this.read = true;
                this.pressed
                    .retain(|card| this.messages.iter().any(|message| message.id == *card && message.state.is_none()));
                if changed {
                    this.sync_lines(&before, cx);
                    if newest.is_some() {
                        super::read(&this.assistant, cx);
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// The rows the list shows, from the messages; rows that stay the same keep their place.
    fn sync_lines(&mut self, before: &[Message], cx: &App) {
        let working = super::shown(cx).0.iter().any(|row| row.id == self.assistant && row.working);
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
        let text = (act == Act::Edit)
            .then(|| self.editing.as_ref().map(|(_, field)| field.read(cx).value().to_string()))
            .flatten();
        if act == Act::Edit {
            self.editing = None;
        }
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
                .child(format!("{} is writing…", self.name))
                .into_any_element(),
            Some(Line::Empty) => div()
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_FAINT))
                .child(if self.read {
                    format!("Nothing said yet. Write to {} below, or wait for its first digest.", self.name)
                } else {
                    "Reading the conversation…".to_owned()
                })
                .into_any_element(),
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
            Shape::Ask { question, body, code, answers } => self.render_ask(id, question, body, code, answers, cx),
            Shape::Answered { question, body, code, outcome } => chrome::panel()
                .h_auto()
                .flex_none()
                .p_0()
                .child(chrome::ask_bar(question))
                .child(card_body(body, code))
                .child(quiet(div().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(outcome)))
                .into_any_element(),
            Shape::Learned { text, memory, undone } => {
                let what = if memory { "Remembered" } else { "Learned" };
                let line = div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(chrome::icon("sprout", icon::SM, theme::color(color::INK_FAINT)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(format!("{what}: {text}")),
                    );
                if undone {
                    line.child(quiet(div().child("Undone"))).into_any_element()
                } else {
                    line.child(
                        chrome::button(("assistant-undo", id), "Undo", false)
                            .on_click(cx.listener(move |this, _, window, cx| this.act(id, Act::Undo, window, cx))),
                    )
                    .into_any_element()
                }
            }
        }
    }

    /// A draft or a call waiting for your yes, in the question card: the question, what it would
    /// send (a field while you edit a draft's words), and its answers.
    fn render_ask(
        &self,
        id: u64,
        question: String,
        body: String,
        code: bool,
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
            None => card_body(body, code),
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
}

impl Render for Conversation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let written = !self.composer.read(cx).value().trim().is_empty();
        let send = send_button(written).on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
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

/// What a draft would send or a call would be made with, 8 in, as the answers' words are.
fn card_body(body: String, code: bool) -> AnyElement {
    if body.is_empty() {
        return div().into_any_element();
    }
    // Set apart from the question over it and the answers under it: on the wash, padded as the rows.
    div()
        .px(len(space::SPACE_3))
        .py(len(space::SPACE_2))
        .bg(theme::tone(tone::WASH))
        .text_scale(if code { text::META } else { text::BODY })
        .when(code, |body| body.font_family(akyba_design::font::MONO))
        .text_color(theme::color(color::INK_BODY))
        .child(body)
        .into_any_element()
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
