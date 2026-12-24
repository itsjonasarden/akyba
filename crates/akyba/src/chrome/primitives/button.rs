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
    quiet(id).hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK))).child(label.into())
}

/// What every quiet button is drawn on: a control's height, its words muted and `SPACE_3` in, no
/// edge or fill. Each adds what lights it.
fn quiet(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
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
}

/// A `quiet_button` that's on or off (Mark reviewed, then Reviewed): its words muted while off, in
/// ink with a check before them while on, so a click reads as done without a box round it.
pub fn quiet_toggle(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    quiet(id)
        .when(on, |button| button.text_color(theme::color(color::INK)))
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .when(on, |button| button.child(crate::chrome::icon("check", akyba_design::icon::SM, theme::color(color::INK))))
        .child(label.into())
}

/// A quiet button with an icon before its words (Add a note), drawn as `quiet_button` is.
pub fn quiet_icon_button(
    id: impl Into<ElementId>,
    name: &str,
    label: impl Into<gpui_kit::SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ink = theme::color(color::INK_MUTED);
    quiet(id)
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(crate::chrome::icon(name, akyba_design::icon::SM, ink))
        .child(label.into())
}

/// A quiet button that opens a menu (a second agent's review, what it found): a mark before its
/// words when it has one, a chevron after them, pressed while its menu is open (`open`).
pub fn quiet_menu_button(
    id: impl Into<ElementId>,
    mark: Option<gpui_kit::AnyElement>,
    label: impl Into<gpui_kit::SharedString>,
    open: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ink = theme::color(color::INK_MUTED);
    quiet(id)
        .map(|button| {
            if open {
                button.bg(theme::fill_pressed()).text_color(theme::color(color::INK))
            } else {
                button.hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
            }
        })
        .children(mark)
        .child(label.into())
        .child(crate::chrome::icon("chevron-down", akyba_design::icon::SM, ink))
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

/// A button with other ways of doing the same at its end (Merge, then squash, merge commit or
/// rebase): its words, a short rule, and a chevron that opens the menu, on one surface, so the
/// outline runs round both. Each part lights under the pointer on its own; the chevron stays pressed
/// while its menu is open (`open`). `primary` draws it blue, as the one action a view is for.
pub fn split_button(
    id: &'static str,
    label: impl Into<gpui_kit::SharedString>,
    primary: bool,
    open: bool,
    main: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    more: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> gpui_kit::Div {
    use gpui_kit::StatefulInteractiveElement as _;
    let ink = if primary { crate::chrome::primary_ink() } else { theme::color(color::INK) };
    let part = |part: &'static str| {
        div()
            .id((id, usize::from(part != "main")))
            .flex()
            .items_center()
            .h_full()
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
    };
    let button = div()
        .flex()
        .flex_none()
        .items_center()
        .h(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL));
    let button = if primary {
        primary_surface(button)
    } else {
        let Buttons::Outline = look().buttons;
        button.relative().text_color(ink).child(surface(line::control(), theme::tone(tone::WASH), 1.))
    };
    button
        .child(part("main").px(len(space::SPACE_4)).child(label.into()).on_click(main))
        .child(div().flex_none().w(px(1.)).h(len(space::SPACE_4)).bg(ink.opacity(0.3)))
        .child(
            part("more")
                .px(len(space::SPACE_2))
                .when(open, |part| part.bg(theme::fill_pressed()))
                .child(crate::chrome::icon("chevron-down", akyba_design::icon::SM, ink))
                .on_click(more),
        )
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
