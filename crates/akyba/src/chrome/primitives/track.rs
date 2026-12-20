//! A track: controls that belong together, in one strip.

use akyba_design::{Icons, color, radius, space};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px, svg,
};

use crate::chrome::{CONTROL_HEIGHT, look, raised, selection, text_width};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

/// A track: controls that belong together, on a faint relative fill, no border.
pub fn track() -> gpui_kit::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_0))
        .p(len(space::SPACE_1))
        .rounded(theme::corner(radius::RADIUS_MD))
        .bg(theme::tone(tone::TRACK))
}

/// An item in a track: raised when pressed (see `raised`), else quiet until hovered.
pub fn track_item(id: impl Into<ElementId>, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .cursor_pointer()
        .map(|item| raised(item, pressed))
        .when(pressed, |item| item.relative().child(selection()))
        .map(|item| {
            if pressed {
                item.text_color(theme::color(color::INK))
            } else {
                item.text_color(theme::color(color::INK_MUTED)).hover(|s| s.text_color(theme::color(color::INK)))
            }
        })
}

/// A track item that does something: its icon and, when `words`, its name, side by side. Muted
/// until hovered, ink while `pressed` (on, outlined as every selection is), dimmed and still while
/// it can't be used (`enabled` false): no hover, no pointer. The phone's `TrackItemStyle` draws the same.
pub fn track_button(
    id: &'static str,
    name: &'static str,
    words: Option<&'static str>,
    pressed: bool,
    enabled: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Icons::Sharp = look().icons;
    let ink = theme::color(color::INK);
    let rest = theme::color(if pressed { color::INK } else { color::INK_MUTED });
    let swapped = look().icon_swaps.iter().find(|(from, _)| *from == name).map_or(name, |(_, to)| *to);
    // The icon follows the words' colour under the pointer: both are the button's.
    let glyph = svg()
        .path(SharedString::from(format!("icons-sharp/{swapped}.svg")))
        .size(px(icon::SM))
        .flex_none()
        .text_color(rest)
        .when(enabled && !pressed, |glyph| glyph.group_hover(id, |s| s.text_color(ink)));
    let item = div()
        .id(id)
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(rest)
        .map(|item| raised(item, pressed))
        .when(pressed, |item| item.relative().child(selection()))
        .when(enabled, gpui_kit::Styled::cursor_pointer)
        // Dimmed as the phone's buttons are while they can't be used. off-scale: no tone for it
        .when(!enabled, |item| item.opacity(0.4))
        .when(enabled && !pressed, |item| item.hover(|s| s.text_color(ink)))
        .child(glyph);
    match words {
        Some(words) => item.child(words),
        None => item,
    }
}

/// How wide a `track_button` with `words` is drawn.
pub fn track_button_width(words: &'static str, cx: &App) -> Pixels {
    px(icon::SM + space::SPACE_2 * 3.) + text_width(words, text::LABEL, theme::weight(text::LABEL), cx)
}

/// A thin divider between groups in a track.
pub fn track_separator() -> impl IntoElement {
    div().flex_none().w(px(1.)).h(px(16.)).mx(len(space::SPACE_1)).bg(theme::tone(tone::RULE))
}
