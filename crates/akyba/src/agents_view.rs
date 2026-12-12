//! The agent card: a raised slab with its top right corner cut. The Claude plan's usage card at the
//! foot of the sidebar stands on it.

use akyba_design::{AgentCards, space};
use gpui_kit::{ElementId, InteractiveElement as _, ParentElement as _, Styled as _, div};

use crate::theme::{self, len};
use akyba_design::tone;

/// The card's surface, as the theme draws agent cards.
pub fn surface(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let AgentCards::Slab = crate::chrome::look().agent_cards;
    let edge = theme::tone(tone::EDGE);
    div().id(id).relative().flex().flex_col().gap(len(space::SPACE_1)).p(len(space::SPACE_3)).child(
        crate::chrome::cut_surface(
            edge,
            theme::color(akyba_design::color::SURFACE_RAISED),
            1.,
            10.,
            crate::chrome::Cut::TopRight,
        ),
    )
}
