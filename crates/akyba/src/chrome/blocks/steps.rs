//! A setup's steps: the footer with Back and Continue, and where you are.

use akyba_design::{color, space};
use gpui_kit::{ParentElement as _, Styled as _, div};

use crate::chrome::row_action;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// The foot of a step in a run of them (setup, the tour): `back` at the left edge, the way past it
/// all (`skip`, quiet words) and then the way on at the right, back and on one width. The first step
/// has no back, the last no skip.
pub fn step_footer(
    back: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    skip: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    forward: gpui_kit::Stateful<gpui_kit::Div>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .children(back.map(row_action))
        .child(div().flex_1())
        .children(skip)
        .child(row_action(forward))
}

/// Where a run of steps is, for the end of its title's line: "2 of 4", small and faint.
pub fn step_count(number: usize, of: usize) -> gpui_kit::Div {
    div()
        .flex_none()
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(format!("{number} of {of}"))
}
