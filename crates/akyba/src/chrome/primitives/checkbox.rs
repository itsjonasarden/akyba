//! A checkbox: one thing of several picked or not, the box at the end of its row (a change to stage,
//! a pane to send to, a worktree to remove).

use akyba_core::git::Staged;
use akyba_design::{color, icon};
use gpui_kit::{
    ElementId, InteractiveElement as _, ParentElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};

use crate::chrome::primitives::icon::icon;
use crate::theme::{self, len};

/// How big a checkbox is: a little smaller than an icon button, so it sits inside a row's 28 with
/// room round it, and big enough to hit.
const SIZE: f32 = 16.; // off-scale: the playground's box

/// A checkbox: a plain outlined box when off; when on, its edge in ink and a tick, or a dash when
/// only part of what it stands for is picked (a folder some of whose changes are staged). Ink, not
/// blue: blue means an agent works, and a picked box isn't news.
pub fn checkbox(id: impl Into<ElementId>, picked: Staged) -> gpui_kit::Stateful<gpui_kit::Div> {
    let on = picked != Staged::No;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(SIZE))
        .cursor_pointer()
        .border_1()
        .border_color(theme::color(if on { color::INK } else { color::INK_MUTED }))
        .bg(theme::color(color::SURFACE))
        .when(!on, |box_| box_.hover(|s| s.bg(theme::fill_hover())))
        .map(|box_| match picked {
            Staged::Yes => box_.child(icon("check", icon::XS, theme::color(color::INK))),
            // The dash: half the box wide, two points thick, as the playground draws it.
            Staged::Partly => box_.child(div().w(len(SIZE / 2.)).h(px(2.)).bg(theme::color(color::INK))),
            Staged::No => box_,
        })
}
