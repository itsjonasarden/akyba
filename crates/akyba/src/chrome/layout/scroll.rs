//! What a scrolling list shows at its foot while there is more below.

use akyba_design::space;
use gpui_kit::{Styled as _, div, px};

use crate::chrome::floating_surface;
use crate::theme::len;

/// Over the bottom of a list that scrolls on (`scroll` tracks it): its last lines fade into the
/// dialog's surface while there's more under them, so a line cut at the edge reads as more to come.
/// The list's parent has to be `relative`.
pub fn more_below(scroll: &gpui_kit::ScrollHandle) -> Option<gpui_kit::Div> {
    let (offset, most) = (scroll.offset().y, scroll.max_offset().y);
    if most <= px(1.) || -offset >= most - px(1.) {
        return None;
    }
    let ground = floating_surface();
    Some(div().absolute().left_0().right_0().bottom_0().h(len(space::SPACE_6)).bg(gpui_kit::linear_gradient(
        180.,
        gpui_kit::linear_color_stop(ground.opacity(0.), 0.),
        gpui_kit::linear_color_stop(ground, 1.),
    )))
}
