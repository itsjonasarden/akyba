//! What shows where there is nothing yet.

use akyba_design::{EmptyAreas, color, space};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::chrome::{button, card, headline, look, mark, tip_for};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// What the grid shows with no terminal open: Akyba's mark, a headline in two weights at the
/// headline size, one sentence and the action.
pub fn empty_grid(new_terminal: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let EmptyAreas::Mark = look().empty_areas;
    card()
        .child(
            div().relative().flex_1().min_h_0().child(
                div().absolute().size_full().flex().items_center().justify_center().child(
                    // One column 16 apart: the mark, as tall as the headline's line, the headline,
                    // one sentence and the action.
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(len(space::SPACE_5))
                        .child(mark(text::HEADLINE.line_height))
                        .child(headline("No terminals", "yet", text::HEADLINE.size))
                        .child(
                            div()
                                .text_scale(text::BODY)
                                .text_color(theme::color(color::INK_MUTED))
                                .child("Open a shell in the project folder, then start your agent in it."),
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
