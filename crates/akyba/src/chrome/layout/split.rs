//! Where two parts meet and one can be dragged: the resize handle, and how much room a dialog has.

use akyba_design::color;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::theme::{self};

/// How tall a dialog's content is: as `wanted`, or what a small window has room for, so it scrolls
/// inside the dialog and the title and its ✕ stay.
pub fn dialog_room(window: &Window, wanted: Pixels) -> Pixels {
    // The dialog's distance from the window's top and foot, and its title.
    let around = window.viewport_size().height * 0.1 + px(96.);
    wanted.min(window.viewport_size().height - around).max(px(160.))
}

/// A quiet divider (nothing at rest, a blue pill under the pointer), and a double click on it
/// puts it back where it began
/// (`reset`), as dividers do in other Mac apps. The click lands on the whole band the divider can
/// be grabbed by, not only its line.
pub fn resettable_resize_handle(
    id: &'static str,
    reset: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui_kit::base::ResizeHandleRenderer {
    // The band reaches this far past the line on each side (the library's handle padding).
    const BAND: f32 = 4.;
    let reset = std::rc::Rc::new(reset);
    std::rc::Rc::new(move |handle, _, _| {
        let reset = reset.clone();
        let across = |band: gpui_kit::Stateful<gpui_kit::Div>| match handle.axis() {
            gpui_kit::Axis::Horizontal => {
                band.h_full().w(px(1. + 2. * BAND)).ml(px(-BAND)).flex().justify_center() // off-scale: the library's band
            }
            gpui_kit::Axis::Vertical => {
                band.w_full().h(px(1. + 2. * BAND)).mt(px(-BAND)).flex().flex_col().justify_center() // off-scale: the library's band
            }
        };
        Some(
            across(div().id(id).flex_none())
                .child(quiet_handle(handle))
                // On the press, not the click: the library's band starts a drag on the same press,
                // and a click that might have been a drag never arrives.
                .on_mouse_down(gpui_kit::MouseButton::Left, move |event, window, cx| {
                    if event.click_count == 2 {
                        reset(window, cx);
                    }
                })
                .into_any_element(),
        )
    })
}

/// What a quiet divider paints: nothing at rest, a blue pill along its line under the pointer.
fn quiet_handle(handle: &gpui_kit::base::ResizeHandleContext) -> AnyElement {
    use gpui_kit::base::ResizeHandleState;
    // An empty element, not `None`: `None` brings back the library's own hairline.
    if handle.state() == ResizeHandleState::Idle {
        return div().into_any_element();
    }
    let pill = theme::color(color::BLUE).opacity(if handle.state() == ResizeHandleState::Hovered { 0.5 } else { 0.9 });
    // The handle's own area is a one-pixel line; the pill is centred along it and overhangs
    // across it.
    match handle.axis() {
        gpui_kit::Axis::Horizontal => div()
            .flex_none()
            .flex()
            .items_center()
            .w(px(1.))
            .h_full()
            .child(div().flex_none().ml(px(-1.)).w(px(3.)).h(px(36.)).map(crate::chrome::pill).bg(pill))
            .into_any_element(),
        gpui_kit::Axis::Vertical => div()
            .flex_none()
            .flex()
            .justify_center()
            .h(px(1.))
            .w_full()
            .child(div().flex_none().mt(px(-1.)).h(px(3.)).w(px(36.)).map(crate::chrome::pill).bg(pill))
            .into_any_element(),
    }
}
