//! How controls are set side by side: rows of chips and tabs, a group of buttons, and buttons under
//! what they act on.

use akyba_design::{Tabs, space};
use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div, px};

use crate::chrome::look;
use crate::theme::len;

/// Toggle chips side by side, 2 apart, with no padding or ground of their own, so the first starts
/// where the words and fields above and below it do.
pub fn chip_row() -> gpui_kit::Div {
    div().flex().flex_none().items_center().gap(len(space::SPACE_0))
}

/// A row of tabs: bare, as each tab carries its own bar. Side by side with no gap, so the bars are
/// one line and no tab's fill stands apart as a box.
pub fn tab_row() -> gpui_kit::Div {
    let Tabs::Underline = look().tabs;
    div().flex().flex_none().items_center()
}

/// Tabs across a card (the sidebar's Files and Changes, the Review page's Guide, Files and Turns, the
/// right panel's): each an equal share, the row out to the card's inner edges, so the bars run the
/// card's width as its section lines do and the outer tabs' fill reaches its sides. It stands right
/// under the section line over it, the card's gap taken in, so a tab's fill runs from that line to
/// its bar with no strip of card above it.
pub fn tab_strip() -> gpui_kit::Div {
    tab_row().mx(px(0.) - crate::chrome::card_bleed()).mt(px(0.) - len(space::SPACE_1))
}

/// Buttons that belong together (Back and Continue, Cancel and Remove), side by side, each as wide
/// as the widest of them, its words centred: a grid of equal columns sized to the longest words.
pub fn button_group(gap: f32, buttons: impl IntoIterator<Item = gpui_kit::Stateful<gpui_kit::Div>>) -> gpui_kit::Div {
    let buttons: Vec<_> = buttons.into_iter().map(gpui_kit::Styled::justify_center).collect();
    let columns = u16::try_from(buttons.len()).unwrap_or(u16::MAX);
    div().grid().grid_cols_min_content(columns).gap(len(gap)).children(buttons)
}

/// What a card or dialog holds last above its buttons: words, whose line box has room of its own
/// under the letters, or something with an edge (a field, a row).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Above {
    Words,
    Edge,
}

/// `content` with its buttons under it, 24px of clear space between the two, so the buttons read as
/// a group of their own. Every card and dialog with buttons at its foot is laid out by this.
pub fn over_buttons(content: impl IntoElement, above: Above, buttons: impl IntoElement) -> gpui_kit::Div {
    over_buttons_by(space::SPACE_6, content, above, buttons)
}

/// `over_buttons` in a small question (unsaved changes, a new name): its buttons 16 under what's
/// above them, the gap every dialog's buttons keep.
pub fn over_buttons_near(content: impl IntoElement, above: Above, buttons: impl IntoElement) -> gpui_kit::Div {
    over_buttons_by(space::SPACE_5, content, above, buttons)
}

/// `content` over its buttons with `gap` of clear space between them, as you see it.
fn over_buttons_by(gap: f32, content: impl IntoElement, above: Above, buttons: impl IntoElement) -> gpui_kit::Div {
    // off-scale: what a line of BODY holds under its descenders, taken off so 24px is what you see.
    let under_letters = if above == Above::Words { 5. } else { 0. };
    div().flex().flex_col().child(content).child(div().pt(len(gap - under_letters)).child(buttons))
}
