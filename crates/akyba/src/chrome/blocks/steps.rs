//! A setup's steps: the footer with Back and Continue, and where you are.

use akyba_design::{color, space};
use gpui_kit::{ParentElement as _, Styled as _, div, px};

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

/// How tall a setup row is at least: room for a name, a line under it and a button beside them.
const STEP_ROW: f32 = 52.; // off-scale: the playground's setup row

/// The rows of a setup step, ruled as a list on paper: a line over the first and under each, no
/// fill, so the step reads as one list rather than a stack of cards.
pub fn step_rows() -> gpui_kit::Div {
    div().flex().flex_col().border_t_1().border_color(crate::chrome::line::inside())
}

/// One row of `step_rows`: the column's full width, at least `STEP_ROW` high, 8 over and under its
/// words.
pub fn step_row() -> gpui_kit::Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .justify_center()
        .min_h(px(STEP_ROW))
        .py(len(space::SPACE_2))
        .border_b_1()
        .border_color(crate::chrome::line::inside())
}
