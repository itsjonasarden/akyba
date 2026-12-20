//! What shows where there is nothing yet.

use akyba_design::{EmptyAreas, color, space};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::chrome::{button, card, headline, look, mark, tip_for};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// What the grid shows with no terminal open: a headline in two weights, one sentence and the
/// action, with Akyba's mark above them.
pub fn empty_grid(new_terminal: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let EmptyAreas::Mark = look().empty_areas;
    card()
        .child(
            div().relative().flex_1().min_h_0().child(
                div().absolute().size_full().flex().items_center().justify_center().child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(len(space::SPACE_6))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(len(space::SPACE_3))
                                .child(div().pb(len(space::SPACE_4)).child(mark(text::DISPLAY.size)))
                                .child(headline("No terminals", "yet", text::DISPLAY.size))
                                .child(
                                    div()
                                        .text_scale(text::BODY)
                                        .text_color(theme::color(color::INK_MUTED))
                                        .child("Open a shell in the project folder, then start your agent in it."),
                                ),
                        )
                        .child(
                            button("empty-new", "New terminal", true)
                                .tooltip(tip_for("New terminal", crate::workspace::NewTab))
                                .on_click(new_terminal),
                        ),
                ),
            ),
        )
        .into_any_element()
}
