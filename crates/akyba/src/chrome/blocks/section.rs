//! A section's heading: the one small grey heading over a group of rows, wherever a list is split
//! into parts (Settings' search, What the agent is told, Your issues, a filter's values).

use akyba_design::{color, space, text};
use gpui_kit::{ParentElement as _, SharedString, Styled as _, div};

use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// The small heading over a part of a list: its words in capitals, 10 at a name's weight, grey,
/// with how many rows it heads after them, fainter. 12 above it, 4 under it, and 8 in from the
/// sides like the rows' words; a heading right under a divider takes `heading_under_line`.
pub fn heading(words: impl Into<SharedString>, count: Option<usize>) -> gpui_kit::Div {
    let words: SharedString = words.into();
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .pt(len(space::SPACE_4))
        .pb(len(space::SPACE_1))
        .px(len(space::SPACE_3))
        .text_scale(text::MICRO)
        .font_weight(theme::name_weight())
        .text_color(theme::color(color::INK_MUTED))
        .child(words.to_uppercase())
        .children(count.map(|count| div().text_color(theme::color(color::INK_FAINT)).child(count.to_string())))
}

/// A heading right under a divider (the first of a list's filters, the first status under a
/// search): 4 above it, so its capitals sit 8 from the line, as the chips sit 8 above the next one.
pub fn heading_under_line(words: impl Into<SharedString>, count: Option<usize>) -> gpui_kit::Div {
    heading(words, count).pt(len(space::SPACE_1))
}
