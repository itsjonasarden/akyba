//! Akyba's Dock icon: the number on it, agents waiting for you that you haven't looked at yet, and
//! whether it's there at all. It is while one of Akyba's windows is open; with none, Akyba stays in
//! the menu bar alone, where an assistant you put on your Mac keeps working and standing over every
//! app, until you open a window again or quit.

use gpui_kit::App;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::NSString;

pub fn set_badge(count: usize) {
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
    NSApplication::sharedApplication(main_thread).dockTile().setBadgeLabel(label.as_deref());
}

/// Follows Akyba's windows as they close: with the last one, the Dock icon goes.
pub fn follow_windows(cx: &mut App) {
    cx.on_window_closed(|cx, _| {
        // What the window saved as it closed is on the disk before anything else can go wrong.
        crate::settings::flush();
        // Once the closing is over, so the window is no longer among the open ones.
        cx.defer(|cx| set_in_dock(any_window(cx)));
    })
    .detach();
}

/// Whether a window of Akyba's own is open: an assistant's on the Mac isn't one.
fn any_window(cx: &App) -> bool {
    cx.windows().iter().any(|window| !crate::assistants::floating::is_floating(window.window_id(), cx))
}

/// Puts Akyba in the Dock, for a window that's opening, or takes it out, keeping its menu bar item
/// while it's out whatever the setting says, since that's the way back in.
pub fn set_in_dock(shown: bool) {
    if crate::spike::is_hidden() {
        return;
    }
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let policy = if shown { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory };
    let app = NSApplication::sharedApplication(main_thread);
    if app.activationPolicy() != policy {
        app.setActivationPolicy(policy);
    }
    crate::shell::menu_bar::set_shown(crate::settings::load().menu_bar || !shown);
}
