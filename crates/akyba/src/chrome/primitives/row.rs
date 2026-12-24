//! Rows of a list or a menu: a list's item, a group's row, a menu's lines, labels, separators and
//! checks.

use akyba_design::{Menus, color, radius, space};
use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

use crate::chrome::primitives::icon::icon;
use crate::chrome::primitives::tab::over_end;
use crate::chrome::{CONTROL_HEIGHT, card_row_inset, line, look, picked_fill, row_name, row_words};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

/// A row of a list that picks one (Settings' sections, the automations): drawn as the file tree's
/// rows and every menu line are, a fill running the list's width, the stronger one on the row
/// picked and a fainter one under the pointer, never an outline. Its words brighten under the
/// pointer too, since brighter words alone would read as disabled. One hover style: GPUI allows
/// one per element.
pub fn list_item(id: impl Into<ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Menus::Fill = look().menus;
    let item = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        // Icon to words is 8, in every row.
        .gap(len(space::SPACE_3))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .cursor_pointer();
    if selected {
        item.bg(theme::fill_selected()).text_color(theme::color(color::INK))
    } else {
        item.text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
    }
}

/// A box that opens what it names (a box of the Review page's path that names code): lit under the
/// pointer with a list item's fill, its words staying as they are. Only a box that opens something
/// is made one, so a box beside it that doesn't stays still under the pointer.
pub fn opens(card: gpui_kit::Stateful<gpui_kit::Div>) -> gpui_kit::Stateful<gpui_kit::Div> {
    card.cursor_pointer().hover(|style| style.bg(theme::fill_hover()))
}

/// The end of a group's row while the pointer is on it, for its ⋯, over its marks.
pub fn group_row_end(group: SharedString, selected: bool) -> gpui_kit::Div {
    let fill = if selected { theme::fill_selected() } else { theme::fill_hover() };
    let ground = theme::color(color::SURFACE).blend(fill);
    // Padded as its row is (`group_row`), so its buttons sit in the middle of the row's words.
    over_end(group, CONTROL_HEIGHT, ground, 0.).pr(card_row_inset(space::SPACE_1))
}

/// A value in a dropdown's list, the chosen one checked and filled as a picked group is.
pub fn dropdown_row(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    chosen: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    dropdown_row_with(id, None, value, chosen)
}

/// A value in a dropdown's list with a mark before its words (an agent's).
pub fn dropdown_row_with(
    id: impl Into<ElementId>,
    mark: Option<AnyElement>,
    value: impl Into<SharedString>,
    chosen: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    // Its mark and its words a step closer than a menu's icon and words, starting where a menu's
    // words do: no column kept for the check, which stands at the row's right end instead.
    menu_row(id, chosen)
        .relative()
        .gap(len(space::SPACE_2))
        // Room for the check on every row, so a long value is cut at the same place on each.
        .pr(len(MENU_INSET) - px(1.) + px(icon::SM) + len(space::SPACE_2))
        // A row's name, never quieter: that would read as one that can't be picked.
        .text_color(row_name())
        .children(mark)
        .child(row_words(div().min_w_0().truncate()).child(value.into()))
        // Over the row's right padding, so whatever a caller adds after the words stays before it.
        .children(chosen.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(len(MENU_INSET) - px(1.))
                .flex()
                .items_center()
                .child(menu_check())
        }))
}

/// The check on the picked line of a pick-one list or menu, at the line's right end.
pub fn menu_check() -> impl IntoElement {
    icon("check", icon::SM, theme::color(color::INK))
}

/// The chevron of a section that folds.
pub fn fold_chevron(open: bool) -> impl IntoElement {
    icon(if open { "chevron-down" } else { "chevron-right" }, icon::SM, theme::color(color::INK_FAINT))
}

/// A fold of unchanged lines in a diff ("12 unchanged lines"): a row a control tall on the wash, a
/// chevron and its words set `indent` in (under the code, past the line numbers), the words in ink
/// and the row lit under the pointer, as a click shows the lines. Every fold in a diff is this one,
/// the one over a change and the ones between its lines alike.
pub fn fold_line(
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    indent: gpui_kit::Pixels,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .pl(indent)
        .cursor_pointer()
        .text_scale(text::META)
        .text_color(theme::color(color::INK_MUTED))
        .bg(theme::tone(akyba_design::tone::WASH))
        .hover(|style| style.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(icon("chevron-down", icon::SM, theme::color(color::INK_MUTED)))
        .child(words.into())
}

/// The lines of anything that floats with lines to pick from: a menu, a right click's menu, a
/// dropdown's values, what a search field finds. One pixel in from the floating card's edge, so a
/// line's fill runs to the edge's inner side and the edge stays one stroke.
pub fn menu_list() -> gpui_kit::Div {
    let Menus::Fill = look().menus;
    div().flex().flex_col().flex_none().p(px(1.))
}

/// How far a menu line's icon and words sit from the floating card's outer edge.
pub const MENU_INSET: f32 = space::SPACE_1 + space::SPACE_2;

/// A line of a `menu_list`, the one look every menu, dropdown and search list shares, as the file
/// tree's rows: no stroke, no inset, no corner, a fill running the list's full width, fainter
/// under the pointer and stronger on the line that's picked or the keyboard is on (`picked`). At
/// least a control high, for a two-line entry taller; its icon and words `MENU_INSET` in.
pub fn menu_row(id: impl Into<ElementId>, picked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Menus::Fill = look().menus;
    picked_fill(menu_line(id).cursor_pointer(), picked)
}

/// A `menu_row` that is only read (a fact about the work with nothing to open): laid out the
/// same, but nothing lights under the pointer, as nothing happens on a click.
pub fn menu_line(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_3))
        .min_h(len(CONTROL_HEIGHT))
        // The list's 1px is part of the inset.
        .px(len(MENU_INSET) - px(1.))
        .text_scale(text::LABEL)
        .font_weight(theme::text_weight())
}

/// A section's title in a menu ("This work", "Checks"): the small heading lists have, a line's
/// height, in line with the lines' words.
pub fn menu_label(words: impl Into<SharedString>) -> gpui_kit::Div {
    let words: SharedString = words.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(len(CONTROL_HEIGHT))
        .px(len(MENU_INSET) - px(1.))
        .text_scale(text::MICRO)
        .font_weight(theme::name_weight())
        .text_color(theme::color(color::INK_MUTED))
        .child(words.to_uppercase())
}

/// The line between a menu's groups of lines, from its words' left edge to as far in on the right.
pub fn menu_separator() -> gpui_kit::Div {
    // No room above or below it: the rows on either side meet it, so their fills run up to the line.
    div().flex_none().h(px(1.)).mx(len(MENU_INSET) - px(1.)).bg(line::inside())
}

/// A menu line's shortcut at its right end, as macOS menus show it (⇧⌘N).
pub fn menu_shortcut(keys: impl Into<SharedString>) -> gpui_kit::Div {
    row_words(div())
        .flex_none()
        .pl(len(space::SPACE_4))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(keys.into())
}

/// A group in the sidebar's list: its mark, its name, and on its right its agents' states and pane
/// count. Picked, it's pressed, as a tab is; the rest show the pointer. A row high, as a file's
/// row is, its words in the middle of its fill whether it's first, last or between.
pub fn group_row(id: impl Into<gpui_kit::ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        // A row keeps its height in a list that scrolls, as a file's does, rather than squeezing
        // to fit.
        .flex_none()
        .items_center()
        // Icon to words is 8, in every row.
        .gap(len(space::SPACE_3))
        .h(px(akyba_design::size::ROW))
        .px(card_row_inset(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .map(|row| picked_fill(row, selected))
        .text_color(row_name())
}
