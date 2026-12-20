//! The outlines and fills the components draw a control's state with: hovered, picked, pressed,
//! primary.

use akyba_design::{Buttons, Selection, color};
use gpui_kit::{InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div};

use crate::chrome::{line, look, primary_ink, surface};
use crate::theme::{self};
use akyba_design::tone;

/// The selected look of every tab and track item. Every item keeps its 1px edge, clear, so
/// selecting one never changes its size and nothing beside it moves; the selection itself is an
/// outline drawn by `selection`, under the item's children.
pub fn raised<E: gpui_kit::Styled>(item: E, pressed: bool) -> E {
    let Selection::Outline = look().selection;
    let _ = pressed;
    item.border_1().border_color(gpui_kit::transparent_black())
}

/// The selection, under a selected item's children: an outline in ink round a faint fill, as a
/// list marks the line you're on.
pub fn selection() -> impl IntoElement {
    surface(theme::color(color::INK), theme::tone(tone::CONTROL), 1.)
}

/// A notice's outline, under its children: a 1px edge in `edge` round no fill, as a button's is.
pub fn notice_outline(edge: gpui_kit::Hsla) -> impl IntoElement {
    surface(edge, gpui_kit::transparent_black(), 1.)
}

/// The hover, under a clickable line's children: a quieter `selection`, shown only while
/// the pointer is over the hover group `group`.
pub fn hover_outline(group: &'static str) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .invisible()
        .group_hover(group, gpui_kit::Styled::visible)
        .child(surface(line::control(), theme::tone(tone::FAINT), 1.))
}

/// The surface of the one primary action: a blue outline round a faint blue fill. A split
/// button lays its parts on one surface, so the outline runs round both.
pub fn primary_surface<E: gpui_kit::Styled + gpui_kit::ParentElement>(element: E) -> E {
    let Buttons::Outline = look().buttons;
    element.relative().text_color(primary_ink()).child(surface(
        theme::color(color::BLUE),
        theme::color(color::BLUE_VIVID).opacity(0.16),
        1.,
    ))
}

/// A line you pick from a list (a group, a dropdown's value, a day): no stroke, a fill under the
/// pointer and a stronger one while it's picked, as the sidebar's groups are.
pub fn picked_fill(item: gpui_kit::Stateful<gpui_kit::Div>, picked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    if picked { item.bg(theme::fill_selected()) } else { item.hover(|s| s.bg(theme::fill_hover())) }
}
