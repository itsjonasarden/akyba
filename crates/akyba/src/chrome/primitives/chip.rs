//! Chips: a value shown small, that a click changes or turns on and off.

use akyba_design::{color, radius, space};
use gpui_kit::{
    ElementId, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

use crate::chrome::{CONTROL_HEIGHT, picked_fill, row_name};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// A value that's chosen or not, among others like it: a filter's status, a scope's project.
/// Chosen is blue, as a choice made; the rest are quiet until the pointer is on them.
pub fn chip(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(akyba_design::size::CHIP))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::META)
        .map(|chip| {
            if on {
                chip.bg(theme::color(color::BLUE).opacity(0.16)).text_color(theme::word(color::BLUE))
            } else {
                chip.bg(theme::fill_control())
                    .hover(|s| s.bg(theme::fill_pressed()))
                    .text_color(theme::color(color::INK_MUTED))
            }
        })
        .child(label.into())
}

/// One of several things that are each on or off, side by side in a `chip_row` (a schedule's
/// days): a square as tall as a control, its words centred, so every one is as wide as the next.
/// Drawn as a group row is: no stroke, a fill under the pointer, the stronger picked fill while on;
/// off is plain words in the row's colour, not dimmed, as it can be picked. A choice of one value is
/// a dropdown instead (`choice`), and a single on or off a `switch`.
pub fn toggle_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let chip = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(row_name(on));
    picked_fill(chip, on).child(label.into())
}
