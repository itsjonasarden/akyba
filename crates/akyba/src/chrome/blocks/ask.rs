//! What an agent asks of you, as a card: the question a bar across it, its answers rows that fill
//! to its edges. The conversation draws one under its turns; Waiting for you under an agent's row.

use akyba_design::{color, shadow, space, text};
use gpui_kit::{ElementId, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::chrome::{glow_color, line, list_item, ringed_panel};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// A card in the orange ring of what needs you: `question` as a bar, then `answers` (`ask_answer`),
/// 4 under the last.
pub fn ask_card(question: impl Into<gpui_kit::SharedString>, answers: Vec<gpui_kit::AnyElement>) -> gpui_kit::Div {
    ringed_panel(glow_color(shadow::GLOW_NEEDS_YOU))
        .h_auto()
        .flex_none()
        .p_0()
        .child(ask_bar(question))
        .child(div().flex().flex_col().pb(len(space::SPACE_1)).children(answers))
}

/// The question: a bar as tall as a table's header with a line under it, its words in ink at the
/// weight of running text, 8 in like the answers'.
pub fn ask_bar(question: impl Into<gpui_kit::SharedString>) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .min_h(px(akyba_design::size::BAR))
        .px(len(space::SPACE_3))
        .py(len(space::SPACE_2))
        .border_b_1()
        .border_color(line::inside())
        .text_scale(text::LABEL)
        .font_weight(theme::text_weight())
        .text_color(theme::color(color::INK))
        .child(question.into())
}

/// One answer: a row across the card, its words 8 in.
pub fn ask_answer(id: impl Into<ElementId>, words: impl IntoElement) -> gpui_kit::Stateful<gpui_kit::Div> {
    list_item(id, false).px(len(space::SPACE_3)).child(words)
}
