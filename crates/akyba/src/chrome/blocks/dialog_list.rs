//! A dialog's list: rows that run to the dialog's edges, their words 16 in, where the dialog's own
//! words start.

use akyba_design::{color, space, text};
use gpui_kit::{AnyElement, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// Widens `list` past the dialog's padding to its edges, so a row's fill under the pointer reaches
/// them; its rows pad themselves back by as much (`dialog_row`, `two_line_row`).
pub fn dialog_list<E: gpui_kit::Styled>(list: E) -> E {
    list.mx(px(0.) - len(space::SPACE_5))
}

/// A one-line row of a `dialog_list`: as tall as a control, its words 16 in and 8 from what's beside
/// them.
pub fn dialog_row(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .h(px(akyba_design::size::CONTROL))
        .px(len(space::SPACE_5))
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK))
}

/// A two-line row of a `dialog_list`: an optional mark, then its name over a grey line of detail,
/// 2 apart, padded 6 above and below and 16 at the sides. What sits at its end the caller adds.
pub fn two_line_row(
    id: impl Into<ElementId>,
    mark: Option<AnyElement>,
    name: impl IntoElement,
    detail: impl IntoElement,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .px(len(space::SPACE_5))
        .py(len(space::SPACE_2))
        .children(mark)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_0))
                .child(div().line_clamp(2).text_scale(text::LABEL).text_color(crate::chrome::row_name()).child(name))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_scale(text::META)
                        .text_color(theme::color(color::INK_MUTED))
                        .child(detail),
                ),
        )
}
