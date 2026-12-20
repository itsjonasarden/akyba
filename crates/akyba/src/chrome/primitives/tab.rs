//! Tabs, and the close button that shows over a tab or a row while the pointer is on it.

use akyba_design::{Tabs, color, space};
use gpui_kit::{
    ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};

use crate::chrome::{CONTROL_HEIGHT, line, look};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// A tab: one of a few views of the same place (Files and Changes, open files, repos): words over
/// a bar, the bar lit under the tab you're on.
pub fn tab(id: impl Into<ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Tabs::Underline = look().tabs;
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .cursor_pointer()
        .text_color(theme::color(if selected { color::INK } else { color::INK_MUTED }))
        // Under the pointer a fill as well as its words lit, as every other thing you can click.
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(div().absolute().bottom_0().left_0().right_0().h(px(2.)).bg(if selected {
            theme::color(color::INK)
        } else {
            line::inside()
        }))
}

/// `close` over the end of a title-bar tab while the pointer is on the hover group `group`: on the
/// line of the tab's name, its right edge where the tab's bar ends, the bar under it whole.
pub fn tab_close(group: SharedString, close: impl IntoElement) -> gpui_kit::Div {
    // The tab's bar is 2px. It shows only under the pointer, so it covers the tab's hover fill.
    over_end(group, akyba_design::size::CONTROL_SMALL, theme::color(color::GROUND).blend(theme::fill_hover()), 2.)
        .child(close)
}

/// A place for buttons over the end of a tab or row, `width` wide, there only while the pointer is
/// on the hover group `group`, so they take no room otherwise. The name under them fades into
/// `ground` before they start, rather than being cut mid-letter. `foot` pixels at the bottom stay
/// uncovered.
pub(in crate::chrome) fn over_end(group: SharedString, width: f32, ground: gpui_kit::Hsla, foot: f32) -> gpui_kit::Div {
    let covers = || div().absolute().top_0().bottom(px(foot));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(len(width + space::SPACE_5))
        .flex()
        .items_center()
        .justify_end()
        .invisible()
        .group_hover(group, gpui_kit::Styled::visible)
        .child(covers().left_0().w(len(space::SPACE_5)).bg(gpui_kit::linear_gradient(
            90.,
            gpui_kit::linear_color_stop(ground.opacity(0.), 0.),
            gpui_kit::linear_color_stop(ground, 1.),
        )))
        .child(covers().right_0().w(len(width)).bg(ground))
}
