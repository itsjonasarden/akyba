//! The sidebar: its card, its headers, its sections and the list of groups.

use akyba_design::{color, radius, space};
use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};

use crate::chrome::primitives::icon::icon;
use crate::chrome::{CONTROL_HEIGHT, card_bleed, card_list, fold_chevron, panel, section_line, tag, tip_saying};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

/// The sidebar: the folder's header, the repo's groups, then the Files / Changes tabs and what the
/// one picked shows, and a section under them (the pull requests), each set off by a line, on a
/// card like the panes'.
pub fn sidebar(
    header: impl IntoElement,
    groups: impl IntoElement,
    switch: impl IntoElement,
    content: Option<AnyElement>,
    below: Option<AnyElement>,
    probe: impl IntoElement,
) -> AnyElement {
    // How far under the content its box reaches: to the line over the section under it, or to the
    // card's inner edge (its padding less its 1px edge).
    let foot = if below.is_some() { len(space::SPACE_1) } else { card_bleed() };
    // A card like the panes, so the file names sit on a solid surface whatever the desktop is.
    panel()
        .gap(len(space::SPACE_1))
        .pb(len(space::SPACE_1))
        .child(header)
        .child(section_line())
        .child(groups)
        .child(section_line())
        .child(switch)
        .map(|card| match content {
            // Its box reaches the card's inner edges, and up to the tabs' line and down to what's
            // under it, so a list in it can too; padded back by as much, what it shows stays where it
            // was.
            Some(content) => card.child(
                card_list(div().relative().flex_1().min_h_0().overflow_hidden())
                    .px(card_bleed())
                    .mt(px(0.) - len(space::SPACE_1))
                    .pt(len(space::SPACE_1))
                    .mb(px(0.) - foot)
                    .pb(foot)
                    .child(content)
                    // Measures what the files are given, for the sidebar's share of its room.
                    .child(probe),
            ),
            // Folded, the files leave their room to what's under them.
            None => card.child(div().flex_1()),
        })
        // A section under the content (the pull requests), set off by the same line.
        .children(below.map(|below| {
            div().flex().flex_none().flex_col().gap(len(space::SPACE_1)).child(section_line()).child(below)
        }))
        .into_any_element()
}

/// The sidebar's header: the folder it shows, its branch below, and an action; `tip` (where it is
/// on disk, its ports) shows over the name. Its two lines are as tall as a control together, so the
/// folder's mark and the buttons sit as far from the card's top as from its sides.
pub fn sidebar_header(name: &str, detail: &str, tip: Option<String>, action: impl IntoElement) -> impl IntoElement {
    sidebar_header_tagged(name, None, detail, tip, action)
}

/// The sidebar's header with a faint tag after the name: where the repo lives, when it's another
/// Mac's (Machines).
pub fn sidebar_header_tagged(
    name: &str,
    tag_words: Option<&str>,
    detail: &str,
    tip: Option<String>,
    action: impl IntoElement,
) -> impl IntoElement {
    let name = match tag_words {
        // The repo's name stays whole while it can; the Mac's gives way.
        Some(words) => div()
            .flex()
            .items_baseline()
            .gap(len(space::SPACE_2))
            .child(div().flex_none().max_w_full().truncate().child(name.to_owned()))
            .child(tag(words.to_owned()).flex_shrink(1.).min_w_0().truncate())
            .into_any_element(),
        None => div().truncate().child(name.to_owned()).into_any_element(),
    };
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        // The folder's mark, not a button: nothing happens on a click, so nothing on hover either.
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(len(CONTROL_HEIGHT))
                .rounded(theme::corner(radius::RADIUS_SM))
                .bg(theme::fill_control())
                .child(icon("folder", icon::MD, theme::color(color::INK))),
        )
        .child(
            div()
                .id("sidebar-header-name")
                .flex_1()
                .min_w_0()
                .when_some(tip, |names, tip| names.tooltip(tip_saying(tip)))
                .child(
                    div()
                        .text_scale(text::SUBTITLE)
                        .line_height(px(16.))
                        .font_weight(theme::name_weight())
                        .text_color(theme::color(color::INK))
                        .child(name),
                )
                .child(
                    div()
                        .text_scale(text::MICRO)
                        .line_height(px(12.))
                        .text_color(theme::color(color::INK_FAINT))
                        .truncate()
                        .child(detail.to_owned()),
                ),
        )
        .child(action)
}

/// A section's header in the sidebar, the same for each: a chevron that says whether it's open,
/// its name (in `ink`) and its count, a control high. A click on it folds or opens the section.
pub fn section_header(
    id: impl Into<ElementId>,
    open: bool,
    title: &str,
    ink: gpui_kit::Hsla,
    count: Option<usize>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .pl(len(space::SPACE_2))
        .cursor_pointer()
        .child(fold_chevron(open))
        // The title as the Files and Changes tabs write theirs; the count quieter.
        .child(
            div()
                .text_scale(text::LABEL)
                .font_weight(theme::weight(text::LABEL))
                .text_color(ink)
                .child(title.to_owned()),
        )
        .children(count.map(|count| {
            div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(count.to_string())
        }))
}

/// How tall the list of `count` groups is whole: a row each, as tall as the file tree's.
pub fn group_list_height(count: usize) -> f32 {
    let count = f32::from(u16::try_from(count).unwrap_or(u16::MAX));
    akyba_design::size::ROW * count
}

/// The repo's groups under their header: a row each when open, as tall as it's given (`most`, the
/// sidebar's share for it) and scrolling past that; eight rows before the sidebar has measured its
/// room. `probe` measures the list for that share.
pub fn group_list(
    header: impl IntoElement,
    rows: Option<Vec<gpui_kit::Stateful<gpui_kit::Div>>>,
    most: Option<Pixels>,
    probe: impl IntoElement,
) -> impl IntoElement {
    div().flex().flex_col().gap(len(space::SPACE_0)).child(header).children(rows.map(|rows| {
        div()
            .id("groups")
            .relative()
            .flex()
            .flex_col()
            // Rows touch, as the file tree's do, so a group's row is as tall as a file's.
            .max_h(most.unwrap_or_else(|| px(group_list_height(8))))
            .overflow_y_scroll()
            .child(probe)
            .map(card_list)
            // Every row is a row high with its words in its middle, the first and last too, so no
            // row's fill is taller on one side of its words. The last ends at the section line
            // under the list, as the rows of every other list do: the sidebar's gap under it is
            // taken in.
            .mb(px(0.) - len(space::SPACE_1))
            .children(rows)
    }))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Empty, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
        VisualTestContext, div, px, size,
    };

    /// The sidebar with `groups` rows and the Files / Changes tabs, as the workspace lays it out.
    struct Sidebar {
        groups: usize,
    }

    impl Render for Sidebar {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            let rows = (0..self.groups)
                .map(|index| {
                    let row = div().id(("group", index)).flex_none().h(px(akyba_design::size::ROW));
                    if index + 1 == self.groups { row.debug_selector(|| "last group".to_owned()) } else { row }
                })
                .collect();
            let groups = super::group_list(div().h(px(crate::chrome::CONTROL_HEIGHT)), Some(rows), None, Empty);
            let switch = crate::chrome::tab_strip()
                .child(crate::chrome::tab("files", true).flex_1().debug_selector(|| "files tab".to_owned()));
            div().size_full().child(super::sidebar(div(), groups, switch, Some(div().into_any_element()), None, Empty))
        }
    }

    /// The last group's row meets the section line under the groups, and the tabs stand right under
    /// that line: no strip of card under the row or over the tabs, whatever the number of groups
    /// (within the list's eight rows, so none scrolls).
    #[test]
    fn the_last_group_and_the_tabs_meet_the_line_between_them() {
        for groups in [1, 3, 8] {
            let mut app = TestAppContext::single();
            app.update(gpui_kit::init);
            let window = app.open_window(size(px(300.), px(800.)), move |_, _| Sidebar { groups });
            let cx = &mut VisualTestContext::from_window(window.into(), &app);
            cx.run_until_parked();
            let row = cx.debug_bounds("last group").expect("the last group's row is drawn");
            let tab = cx.debug_bounds("files tab").expect("the tab is drawn");
            assert_eq!(tab.top() - row.bottom(), px(1.), "{groups} groups: only the 1pt line between them");
        }
    }
}
