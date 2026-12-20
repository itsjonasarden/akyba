//! The surfaces everything sits on: the window's panels and cards, wells, slabs, what floats, and
//! the three greys a line is drawn in.

use akyba_design::{Corners, color, size, space};
use gpui_kit::{ParentElement as _, Styled as _, div, px};

use crate::chrome::look;
use crate::theme::{self, len};

/// The greys a line may be, and why: lighter the further it sits from the ground. A line is one
/// of these, or a state's colour (blue, orange, green) where it replaces a card's edge; nothing
/// picks a grey of its own.
pub mod line {
    use akyba_design::tone;
    use gpui_kit::Hsla;

    use crate::theme;

    /// The hairline between rows or parts within a card.
    pub fn inside() -> Hsla {
        theme::tone(tone::SEPARATOR)
    }

    /// A card's own edge, where it meets the ground: panes, panels, the sidebar, settings groups,
    /// a diagram's tables.
    pub fn card() -> Hsla {
        theme::tone(tone::EDGE)
    }

    /// The edge of what you press or what floats above the rest: buttons, fields, switches,
    /// dropdowns, checkboxes, menus, dialogs.
    pub fn control() -> Hsla {
        theme::tone(tone::OUTLINE)
    }
}

/// A surface, laid under an element's children: `fill` inside a `width` edge of `edge` (no edge
/// at 0), square as the theme draws every corner. A layer of its own rather than the element's
/// border, so the edge sits inside the element's padding and takes no room from what it holds.
pub fn surface(edge: gpui_kit::Hsla, fill: gpui_kit::Hsla, width: f32) -> gpui_kit::Div {
    let Corners::Square = look().corners;
    let layer = div().absolute().top_0().left_0().size_full().bg(fill);
    if width >= 2. {
        layer.border_2().border_color(edge)
    } else if width > 0. {
        layer.border_1().border_color(edge)
    } else {
        layer
    }
}

/// A card: an opaque content surface (a terminal pane, the editor, the status bar) on the ground,
/// square, with a relative edge.
pub fn panel() -> gpui_kit::Div {
    lit_panel(None)
}

/// A panel with a status ring (`glow`): working, your turn, or needs you. The panel's own edge
/// takes the ring's colour.
pub fn lit_panel(glow: Option<akyba_design::Shadows>) -> gpui_kit::Div {
    ringed_panel(glow.and_then(glow_color))
}

/// The colour of a status ring: its first layer's.
pub fn glow_color(glow: akyba_design::Shadows) -> Option<gpui_kit::Hsla> {
    glow.get().first().map(|layer| theme::layers(&[*layer])[0].color)
}

/// The ring of the pane with the keyboard: ink at the focus tone, white in dark and black in light,
/// softer than full ink. Blue means an agent works and nothing else, so where you type is neutral.
/// This is the one place that decides it; text fields keep their own focus look.
pub fn keyboard_ring() -> gpui_kit::Hsla {
    theme::tone(akyba_design::tone::FOCUS)
}

/// A panel whose edge is `ring`, or a card's own edge without one.
pub fn ringed_panel(ring: Option<gpui_kit::Hsla>) -> gpui_kit::Div {
    let edge = ring.unwrap_or_else(line::card);
    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_w_0()
        .min_h_0()
        .px(len(space::SPACE_1))
        .pt(len(space::SPACE_1))
        .child(surface(edge, theme::color(color::SURFACE), 1.))
        .overflow_hidden()
}

/// A setting's slab, in Settings and in an automation's detail: a faint square, what it holds
/// `SPACE_4` from all four edges, as you see it (compact ones `SPACE_2` above and below). Its words
/// go in `slab_words`, so the distance is to their letters rather than their line boxes.
pub fn slab(compact: bool) -> gpui_kit::Div {
    let akyba_design::SettingRows::Slabs = look().setting_rows;
    let padding = len(if compact { space::SPACE_2 } else { space::SPACE_3 });
    // White on the panel in light mode, lighter as things rise; a faint wash in dark. At least
    // a setting's height, so a row with a switch and one with two lines of words stand alike.
    div().relative().min_h(px(size::SETTING_ROW)).py(padding).px(len(space::SPACE_4)).child(surface(
        gpui_kit::transparent_black(),
        theme::lifted(),
        0.,
    ))
}

/// A slab's words (its title, and the line under it), trimmed to their letters: the title's
/// capitals sit 2px into its line, and the last line's baseline 4px above its box (descenders
/// hang into the padding, as they do on paper).
pub fn slab_words() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .mt(px(-2.)) // off-scale: the capitals' 2px inside their line
        .mb(px(-4.)) // off-scale: the 4px under the last line's baseline
}

/// A card with no strip: just content, edge to edge (a list, an empty state).
pub fn card() -> gpui_kit::Div {
    panel().p_0()
}

/// A card's content, under its strip: edge to edge, below one hairline.
pub fn well() -> gpui_kit::Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .mt(len(space::SPACE_1))
        .mx(len(-space::SPACE_1))
        .border_t_1()
        .border_color(line::inside())
        .overflow_hidden()
}

/// What floats over content (menus, popovers, a diagram's search and zoom): the raised surface the
/// usage card and dialogs stand on, a step up from the cards under it in both appearances, with a
/// control's edge, so it reads over whatever is beneath.
pub fn floating(element: gpui_kit::Div) -> gpui_kit::Div {
    // A stronger edge than a panel's, since it floats. It's drawn out of its view's tree (over
    // everything), so it sets the text weight its view would have given it.
    element.relative().font_weight(theme::text_weight()).child(surface(line::control(), floating_surface(), 1.))
}

/// The one surface everything that floats is drawn on.
pub fn floating_surface() -> gpui_kit::Hsla {
    theme::color(color::SURFACE_RAISED)
}

/// A dialog's own surface: solid, a step up from the cards.
pub fn dialog_surface() -> gpui_kit::Hsla {
    theme::color(color::SURFACE_RAISED)
}
