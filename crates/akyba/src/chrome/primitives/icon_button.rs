//! Buttons that are an icon or a mark alone, each with a tooltip saying what it does.

use akyba_design::{color, radius};
use gpui_kit::{
    ElementId, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    div, prelude::FluentBuilder as _, px,
};

use crate::chrome::primitives::icon::icon;
use crate::chrome::{CONTROL_HEIGHT, tip};
use crate::theme::{self, len};
use akyba_design::icon;

/// The ✕ a tab closes by, a small filled square.
pub fn close_square(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(akyba_design::size::CONTROL_SMALL))
        .rounded(theme::corner(radius::RADIUS_XS))
        .bg(theme::fill_control())
        .hover(|s| s.bg(theme::fill_pressed()))
        .child(icon("x", icon::XS, theme::color(color::INK_MUTED)))
}

/// A small button that empties `field`: Akyba's own, so it is drawn in the theme's icons.
pub fn clear_button(field: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> impl IntoElement {
    let field = field.clone();
    icon_button("clear-field", "x", true)
        .size(px(akyba_design::size::CONTROL_SMALL))
        .tooltip(tip("Clear"))
        .on_click(move |_, window, cx| field.update(cx, |field, cx| field.set_value("", window, cx)))
}

/// A quiet button holding a mark that isn't one of the icons (an agent's mark, a state square), the
/// size of an icon button and lit the same under the pointer.
pub fn mark_button(id: impl Into<ElementId>, mark: impl IntoElement) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::fill_hover()))
        .child(mark)
}

/// A square icon button, as tall as every control. Quiet ones have no fill until hovered.
pub fn icon_button(id: impl Into<ElementId>, name: &str, quiet: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .map(|button| {
            if quiet {
                button.hover(|s| s.bg(theme::fill_hover()))
            } else {
                button.bg(theme::fill_control()).hover(|s| s.bg(theme::fill_pressed()))
            }
        })
        .child(icon(name, icon::MD, theme::color(if quiet { color::INK_MUTED } else { color::INK })))
}

/// A quiet icon button in a panel's top right corner, the last of its strip: filled under the
/// pointer, or while `pressed` (its menu open).
pub fn corner_button(id: impl Into<ElementId>, name: &str, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .map(
            |button| {
                if pressed { button.bg(theme::fill_pressed()) } else { button.hover(|s| s.bg(theme::fill_hover())) }
            },
        )
        .child(icon(name, icon::MD, theme::color(color::INK_MUTED)))
}
