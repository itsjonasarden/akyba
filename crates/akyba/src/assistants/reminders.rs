//! An assistant's reminders in its Settings: what it was asked to say later, each with when it comes
//! and a way to cancel it. They're set by asking it in its conversation.

use std::collections::HashSet;

use akyba_core::assistants::reminders::Reminder;
use akyba_design::{color, icon, space, text};
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};

use super::learned::note;
use super::window::slab_title;
use crate::chrome;
use crate::theme::{self, TypeScale as _, len};

pub struct Reminding {
    assistant: String,
    reminders: Vec<Reminder>,
    /// The ones whose words show.
    unfolded: HashSet<String>,
    read: bool,
    reading: Option<Task<()>>,
    _shown: Subscription,
}

impl Reminding {
    pub fn new(assistant: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            assistant,
            reminders: Vec::new(),
            unfolded: HashSet::new(),
            read: false,
            reading: None,
            // One set in the conversation, or that came, shows as the assistants are read again.
            _shown: cx.observe_global::<super::Shown>(|this: &mut Self, cx| {
                this.show(super::reminders(&this.assistant, cx), cx);
            }),
        };
        this.show(super::reminders(&this.assistant, cx), cx);
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    /// Shows those `reading` comes to.
    fn show(&mut self, reading: Task<Vec<Reminder>>, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            let reminders = reading.await;
            let _ = this.update(cx, |this, cx| {
                (this.reminders, this.read) = (reminders, true);
                cx.notify();
            });
        }));
    }
}

impl Reminding {
    /// A reminder: its name and when it comes, and a way to cancel it. Unfolded, all it will say.
    fn render_reminder(&self, reminder: &Reminder, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let open = self.unfolded.contains(&reminder.id);
        let (unfolds, cancelled) = (reminder.id.clone(), reminder.id.clone());
        let mut when = reminder.when(now);
        if let Some(first) = when.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let words = div()
            .id(ElementId::Name(format!("assistant-reminder-{}", reminder.id).into()))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(open))
            .child(slab_title(reminder.name(), Some(when)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.unfolded.remove(&unfolds) {
                    this.unfolded.insert(unfolds.clone());
                }
                cx.notify();
            }));
        let cancel =
            chrome::icon_button(ElementId::Name(format!("assistant-unremind-{}", reminder.id).into()), "trash", true)
                .tooltip(chrome::tip("Cancel this reminder"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let left = super::cancel_reminder(&this.assistant, &cancelled, cx);
                    this.show(left, cx);
                }));
        // Under the name's words, past the chevron.
        let text = open.then(|| {
            div()
                .pl(len(icon::SM + space::SPACE_3))
                .text_scale(text::LABEL)
                .line_height(px(text::LABEL.line_height))
                .text_color(theme::color(color::INK_BODY))
                .child(reminder.text.clone())
        });
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(div().flex().items_center().gap(len(space::SPACE_6)).child(words).child(cancel))
            .children(text)
            .into_any_element()
    }
}

impl Render for Reminding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = crate::git::worktrees_view::now();
        let rows: Vec<AnyElement> =
            self.reminders.iter().map(|reminder| self.render_reminder(reminder, now, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .child(chrome::heading("Reminders", Some(self.reminders.len())).px_0())
            .children(rows)
            .children(
                (self.read && self.reminders.is_empty())
                    .then(|| note("None waiting. Ask in the conversation: “Remind me at 16:00 to call Sam.”")),
            )
    }
}
