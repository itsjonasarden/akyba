//! Tooltips: what a control does, and the shortcut that does the same.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{Action, AnyView, App, AppContext as _, SharedString, Window};

/// A tooltip saying what a control does.
pub fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    tip_saying(text)
}

/// A tooltip in words made at run time.
pub fn tip_saying(words: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = words.into();
    move |window, cx| {
        if crate::shell::menu::is_open(window) {
            return no_tip(cx);
        }
        Tooltip::new(words.clone()).build(window, cx)
    }
}

/// Nothing to see: while a menu is open the button it's from says nothing over it.
fn no_tip(cx: &mut App) -> AnyView {
    cx.new(|_| gpui_kit::Empty).into()
}

/// A tooltip saying what a control does, with the shortcut that does the same (as the keymap
/// binds it, so it's never out of date).
pub fn tip_for<A: Action + Clone>(
    text: &'static str,
    action: A,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    tip_saying_for(text, action)
}

/// `tip_for` in words made at run time (what the automations did, on their button).
pub fn tip_saying_for<A: Action + Clone>(
    words: impl Into<SharedString>,
    action: A,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = words.into();
    move |window, cx| {
        if crate::shell::menu::is_open(window) {
            return no_tip(cx);
        }
        Tooltip::new(words.clone()).action(&action, None).build(window, cx)
    }
}
