//! Which assistants stand on screen, as you chose: kept beside the settings, in a file of its own
//! (`assistants-on-screen.json`), and shared by every window. What each choice means is
//! `akyba_core::assistants::on_screen`; the window's corner draws them ([`super::corner`]).

use akyba_core::assistants::on_screen::{Kept, OnScreen, Stage, When};
use akyba_design::{icon, space, text};
use gpui_kit::{
    AnyElement, App, Global, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// Every assistant's choice, as last read or changed.
#[derive(Default)]
pub struct Choices(OnScreen);

impl Global for Choices {}

fn file() -> Option<std::path::PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("assistants-on-screen.json"))
}

/// Reads the choices, once: a small file, like the settings.
pub fn load(cx: &mut App) {
    if cx.try_global::<Choices>().is_none() {
        let read = file().and_then(|path| std::fs::read_to_string(path).ok());
        cx.set_global(Choices(read.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()));
    }
}

/// An assistant's choice, where it was put down, and what was put away of what it said.
pub fn of(id: &str, cx: &App) -> Kept {
    cx.try_global::<Choices>().map(|choices| choices.0.of(id)).unwrap_or_default()
}

/// Changes an assistant's, and keeps it.
pub fn change(id: &str, change: impl FnOnce(&mut Kept), cx: &mut App) {
    load(cx);
    let choices = cx.global_mut::<Choices>();
    let before = choices.0.clone();
    choices.0.change(id, change);
    if choices.0 != before {
        save(cx);
    }
}

/// How wide the chats and reply cards are, as last dragged.
pub fn chat_width(cx: &App) -> Option<f32> {
    cx.try_global::<Choices>().and_then(|choices| choices.0.chat_width)
}

/// Keeps how wide they were dragged.
pub fn set_chat_width(width: f32, cx: &mut App) {
    load(cx);
    let choices = cx.global_mut::<Choices>();
    if choices.0.chat_width != Some(width) {
        choices.0.chat_width = Some(width);
        save(cx);
    }
}

fn save(cx: &App) {
    let Some(path) = file() else { return };
    if let Ok(text) = serde_json::to_string_pretty(&cx.global::<Choices>().0) {
        crate::settings::save_private(path, text, cx);
    }
}

/// Once the assistants are read: the one that stood in the corner before each had a choice stays.
pub fn settle(ids: &[String], cx: &mut App) {
    load(cx);
    if cx.global::<Choices>().0.settled || ids.is_empty() {
        return;
    }
    let settings = crate::settings::load();
    if cx.global_mut::<Choices>().0.settle(settings.assistant_shown.as_deref(), settings.assistant_spot, ids) {
        save(cx);
    }
}

/// When an assistant stands on screen, as a dropdown.
pub fn choice(id: &str, cx: &App) -> AnyElement {
    let values = When::ALL.map(|when| chrome::Choice::new(when.words()));
    let current = When::ALL.iter().position(|when| *when == of(id, cx).when).unwrap_or(0);
    let picked = id.to_owned();
    // As wide as its longest words, past the settings' usual width.
    let weight = theme::weight(text::LABEL);
    let longest = values.iter().map(|value| chrome::text_width(&value.label, text::LABEL, weight, cx));
    let width = longest.fold(px(0.), gpui_kit::Pixels::max)
        + len(space::SPACE_3 * 2. + space::SPACE_2 + icon::SM + space::SPACE_1);
    chrome::choice(format!("assistant-on-screen-{id}"), &values, current, Some(width), move |index, _, cx| {
        change(&picked, |kept| kept.when = When::ALL[index], cx);
    })
}

/// Where an assistant stands, in Akyba's windows or on the Mac over every app, as a dropdown.
pub fn stage_choice(id: &str, cx: &App) -> AnyElement {
    let values = Stage::ALL.map(|stage| chrome::Choice::new(stage.words()));
    let current = Stage::ALL.iter().position(|stage| *stage == of(id, cx).stage).unwrap_or(0);
    let picked = id.to_owned();
    chrome::choice(format!("assistant-stage-{id}"), &values, current, None, move |index, _, cx| {
        change(&picked, |kept| kept.stage = Stage::ALL[index], cx);
    })
}

/// Every assistant with its choice, a page of the Assistants window.
pub fn page(window: &Window, cx: &mut App) -> AnyElement {
    let rows = super::shown(cx).0.to_vec();
    let mut page = div().id("assistants-on-screen").flex().flex_col().gap(len(space::SPACE_1));
    for row in rows {
        page = page.child(
            chrome::slab(false)
                .flex()
                .items_center()
                .gap(len(space::SPACE_3))
                .child(super::window::portrait(&row.persona, super::window::LINE_PORTRAIT, window, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_scale(text::LABEL)
                        .font_weight(theme::name_weight())
                        .child(row.name.clone()),
                )
                .child(stage_choice(&row.id, cx))
                .child(choice(&row.id, cx)),
        );
    }
    page.into_any_element()
}
