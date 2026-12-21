//! Dialogs: the frame, a question, and the confirmation before something that cannot be undone.

use akyba_design::{color, space};
use gpui_kit::{
    App, IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::chrome::{
    Above, CONTROL_HEIGHT, button, button_group, corner_button, danger_button, dialog_surface, line, over_buttons,
    surface, tip,
};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

/// Asks before something that can't be taken back, saying what it costs, as the iPhone's sheet
/// does: `title` the question ("Close ABC-123?"), `cost` what goes, then Cancel and `action` in
/// red. `confirmed` runs once the action is picked, or Return is pressed: having opened it, the
/// keyboard is already saying yes. Escape cancels.
pub fn confirm(
    title: impl Into<SharedString>,
    cost: impl Into<SharedString>,
    action: &'static str,
    confirmed: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    use gpui_kit::component::WindowExt as _;
    let (title, cost) = (title.into(), cost.into());
    let confirmed = std::rc::Rc::new(confirmed);
    window.open_dialog(cx, move |dialog, _, _| {
        let confirmed = confirmed.clone();
        let on_return = confirmed.clone();
        let content = over_buttons(
            div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(cost.clone()),
            Above::Words,
            div().flex().justify_end().child(button_group(
                space::SPACE_3,
                [
                    button("confirm-cancel", "Cancel", false).on_click(|_, window, cx| window.close_dialog(cx)),
                    danger_button("confirm-action", action).on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        confirmed(window, cx);
                    }),
                ],
            )),
        );
        question(dialog, title.clone(), akyba_design::size::DIALOG_SMALL, content).on_ok(move |_, window, cx| {
            on_return(window, cx);
            true
        })
    });
}

/// Opens a dialog with the keyboard in `field`, so what's typed next lands there. A dialog takes the
/// focus as it opens, after whoever asked for it is done: a field focused before that has lost it
/// by the time the dialog shows. Every dialog that starts with a field opens through this.
pub fn open_dialog_at<T: gpui_kit::Focusable>(
    field: &gpui_kit::Entity<T>,
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(gpui_kit::component::dialog::Dialog, &mut Window, &mut App) -> gpui_kit::component::dialog::Dialog
    + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    window.open_dialog(cx, build);
    let field = field.read(cx).focus_handle(cx);
    window.defer(cx, move |window, cx| window.focus(&field, cx));
}

/// A dialog, `width` wide, titled `title`, holding `content`. Akyba draws the frame itself, since
/// gpui-kit's is its own: a square edge, the title, and a close button in the top right corner.
/// Return is for what has the keyboard in it and never closes it, as gpui-kit's own would; a dialog
/// that Return finishes says what it does with its own `on_ok`.
pub fn dialog(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    use gpui_kit::component::WindowExt as _;
    // Its right edge on the content's: past the button's own room and the icon's. Up a little, since
    // a line of the title holds more room above its capitals than under them.
    let past = (CONTROL_HEIGHT - icon::MD) / 2. + icon::MD * 5. / 24.;
    let close = corner_button("dialog-close", "x", false)
        .relative()
        .top(px(-1.)) // off-scale: onto the middle of the title's capitals
        .mr(px(-past))
        .tooltip(tip("Close"))
        .on_click(|_, window, cx| window.close_dialog(cx));
    dialog_frame(dialog, title, width, Some(close), content).on_ok(|_, _, _| false)
}

/// A dialog that asks something, its answers at its foot: no close button, since one of them (and
/// Escape) already says no.
pub fn question(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    dialog_frame(dialog, title, width, None, content)
}

fn dialog_frame(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    close: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    let dialog = dialog.entrance(gpui_kit::component::dialog::DialogEntrance::None).w(px(width));
    // A dialog stands over the window's view, not in it, so it sets the text weight itself.
    let frame = div()
        .relative()
        .flex()
        .flex_col()
        .font_weight(theme::text_weight())
        .gap(len(space::SPACE_3))
        .p(len(space::SPACE_5))
        // What hangs in it (a dropdown's list) stays inside it: its edges noted before its content.
        .child(crate::shell::menu::frame_start())
        // The card's dimmer edge, not a control's: a dialog is a card that floats, and its own
        // buttons and fields are what should stand out in it.
        .child(surface(line::card(), dialog_surface(), 1.))
        // The title in the title size at its own weight (350), 16 above what the dialog holds: the
        // frame's gap and as much again under the title's row.
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pb(len(space::SPACE_3))
                .child(div().text_scale(text::TITLE).font_weight(theme::weight(text::TITLE)).child(title.into()))
                .children(close),
        )
        .child(content)
        .child(crate::shell::menu::frame_end());
    // gpui-kit's frame stays, bare: its padding, fill and edge give way to Akyba's.
    dialog
        .close_button(false)
        .p_0()
        .bg(gpui_kit::transparent_black())
        .border_color(gpui_kit::transparent_black())
        .child(frame)
}
