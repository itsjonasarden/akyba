//! Fields: text inputs, search fields, a switch, and a dropdown closed.

use akyba_design::{Switch, color, radius, space};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use crate::chrome::primitives::icon::icon;
use crate::chrome::{CONTROL_HEIGHT, hover_outline, line, look, surface};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

/// A dropdown: a field showing the chosen value and a chevron; a click opens its list
/// (`dropdown_list`) of the values to pick from.
pub fn dropdown(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    open: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    dropdown_with(id, None, value, open)
}

/// A dropdown whose value has a mark before it (an agent's).
pub fn dropdown_with(
    id: impl Into<ElementId>,
    mark: Option<AnyElement>,
    value: impl Into<SharedString>,
    open: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let value = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .min_w_0()
        .children(mark)
        .child(div().min_w_0().truncate().child(value.into()));
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .w(px(look().control_column))
        .px(len(space::SPACE_3))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK))
        // Its edge in ink while its list is open; lit under the pointer.
        .group("dropdown-field")
        .child(surface(if open { theme::color(color::INK) } else { line::control() }, theme::fill_control(), 1.))
        .child(hover_outline("dropdown-field"))
        .child(value)
        .child(icon("chevron-down", icon::SM, theme::color(color::INK_MUTED)))
}

/// A search field: grey, as tall as every control, its words `SPACE_2` in from its edge and no
/// magnifier before them, so they line up with a panel's title above (the title sits `SPACE_2` in
/// from where the field starts).
pub fn search_field(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::Div {
    let field = search_input(state);
    div()
        .flex()
        .items_center()
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .bg(theme::fill_control())
        .child(div().flex_1().min_w_0().child(field))
}

/// A list's search field in a panel or a sidebar section (Your issues, Pull requests): the search
/// field set in by the content's own inset, so its edges line up with the title, the headings and
/// the rows' words on the left and leave the same room on the right.
pub fn panel_search_field(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::Div {
    search_field(state).mx(len(space::SPACE_2))
}

/// A search field's words, bare: no magnifier, no fill and no padding of their own, so they start
/// at the padding of whatever holds them, as every search field's do.
pub fn search_input(
    state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
) -> gpui_kit::component::input::Input {
    gpui_kit::Styled::px(gpui_kit::component::input::Input::new(state).appearance(false), px(0.))
}

/// A text field as tall as every control, so it lines up with the button beside it.
pub fn input(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::component::input::Input {
    // The style's height: `Input::h` sets only a multi-line field's.
    gpui_kit::Styled::h(gpui_kit::component::input::Input::new(state), len(CONTROL_HEIGHT))
}

/// An on/off switch: the word, then a box two knobs wide whose square knob sits right and lit
/// when on, left and dim when off. Compact: the box is a knob and its inset tall, well inside a
/// control's height.
pub fn switch(id: &'static str, on: bool, toggle: impl Fn(&bool, &mut Window, &mut App) + 'static) -> AnyElement {
    let Switch::Box = look().switch;
    // The knob, and how far it sits in from the box's edge all round.
    let (knob, inset) = (space::SPACE_4, space::SPACE_0);
    let block = div()
        .absolute()
        .top(len(inset))
        .size(len(knob))
        .map(|block| if on { block.right(len(inset)) } else { block.left(len(inset)) })
        .child(surface(
            gpui_kit::transparent_black(),
            if on { theme::color(color::INK) } else { theme::tone(tone::STRONG) },
            0.,
        ));
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_end()
        .gap(len(space::SPACE_3))
        // As wide as a dropdown, the switch at its right end, so every setting's words wrap at the
        // same place.
        .w(px(look().control_column))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(if on { color::INK } else { color::INK_MUTED }))
        .child(if on { "On" } else { "Off" })
        .child(
            div()
                .relative()
                .flex_none()
                .w(len(2. * (knob + 2. * inset)))
                .h(len(knob + 2. * inset))
                .child(surface(line::control(), theme::color(color::SURFACE), 1.))
                .child(block),
        )
        .on_click(move |_, window, cx| toggle(&!on, window, cx))
        .into_any_element()
}
