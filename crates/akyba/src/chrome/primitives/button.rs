//! Buttons with words: the plain one, the primary, the dangerous one, the quiet one, and a row's
//! action.

use akyba_design::{Buttons, color, radius, space};
use gpui_kit::{
    ElementId, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

use crate::chrome::{CONTROL_HEIGHT, hover_outline, line, look, primary_surface, surface};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;
use akyba_design::tone;

/// A quiet button, its words alone, no edge or fill until hovered: an action that sits under a list
/// (Add account) without competing with it.
pub fn quiet_button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_3))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(color::INK_MUTED))
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(label.into())
}

/// A text button, its words alone: an outline, lit under the pointer. `primary` is the one action
/// a view is for, in blue. A shortcut that does the same goes in its tooltip (`tip_for`).
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    primary: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_3))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_4))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .map(|button| {
            if primary {
                primary_surface(button)
            } else {
                let Buttons::Outline = look().buttons;
                button
                    .relative()
                    .group("outline-button")
                    .text_color(theme::color(color::INK))
                    .child(surface(line::control(), theme::tone(tone::WASH), 1.))
                    .child(hover_outline("outline-button"))
            }
        })
        // Its words cut short with … where a narrow place gives the button less room than they need.
        .child(div().min_w_0().truncate().child(label))
}

/// The one large button of setup's first screen: the primary action, 44px tall, beside a headline.
pub fn large_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    primary_surface(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(akyba_design::size::CONTROL_LARGE))
            .min_w(px(akyba_design::size::CONTROL_LARGE_WIDTH))
            .px(len(space::SPACE_6))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::ACTION)
            .font_weight(theme::weight(text::ACTION)),
    )
    .child(label.into())
}

/// The ink on the primary action: the blue of its outline.
pub fn primary_ink() -> gpui_kit::Hsla {
    theme::color(color::BLUE)
}

/// How wide the action at the end of a list's row is (Connect, Use, Check again, Remove), so the
/// actions down one list line up whatever their words: room for the longest of them.
pub const ROW_ACTION_WIDTH: f32 = 96.; // off-scale: "Check again" and its padding

/// A button as the action at the end of a list's row: `ROW_ACTION_WIDTH` wide at least, its words
/// centred, so it lines up with the others down the list.
pub fn row_action(button: gpui_kit::Stateful<gpui_kit::Div>) -> gpui_kit::Stateful<gpui_kit::Div> {
    button.min_w(px(ROW_ACTION_WIDTH)).justify_center()
}

/// A row's closing action: a `button` with no shortcut, as wide as `row_action` makes it.
pub fn row_button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    primary: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    row_action(button(id, label, primary))
}

/// A button for an action that costs something (closing a pane, removing a phone): the same outline,
/// in red, its words red too, so it reads as the one to think twice about. Words alone, as every
/// button's are.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Buttons::Outline = look().buttons;
    div()
        .id(id)
        .relative()
        .group("danger-button")
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_4))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(color::RED))
        .child(surface(theme::color(color::RED), theme::color(color::RED).opacity(0.08), 1.))
        .child(hover_outline("danger-button"))
        .child(label.into())
}
