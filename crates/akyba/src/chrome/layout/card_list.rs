//! A list inside a card: how far its rows reach past the card's padding, and the gap between panes.

use akyba_design::space;
use gpui_kit::{Pixels, Styled as _, div, px};

use crate::chrome::{line, look};
use crate::theme::len;

/// The gap between cards (panes, the sidebar, the editor, the status bar) and round the window's
/// edge, as the theme sets it.
pub fn pane_gap() -> f32 {
    look().card_gap
}

/// How far a list on a card reaches past the card's padding: the padding less the card's 1px
/// edge, so the fill of a row under the pointer or picked runs to the card's inner edges, as the
/// section lines do, instead of stopping short and leaving a strip on each side. The list is
/// widened by it (`card_list`) and its rows padded by as much more (`card_row_inset`), so what
/// they show stays where it was.
pub fn card_bleed() -> Pixels {
    len(space::SPACE_1) - px(1.)
}

/// A list on a card, widened to the card's inner edges (see `card_bleed`). Everything in it is
/// padded by `card_row_inset` to stay put.
pub fn card_list<E: gpui_kit::Styled>(list: E) -> E {
    list.mx(px(0.) - card_bleed())
}

/// The padding a row of a `card_list` takes on a side for `inset` to show: `inset` and the
/// card's bleed.
pub fn card_row_inset(inset: f32) -> Pixels {
    len(inset) + card_bleed()
}

/// The line between two of the sidebar's sections: from the card's inner edge to its inner edge,
/// past its padding but never over its 1px border.
pub fn section_line() -> gpui_kit::Div {
    div().flex_none().h(px(1.)).mx(len(-space::SPACE_1) + px(1.)).bg(line::inside())
}
