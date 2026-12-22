//! The app around the workspace: the window's root, menus, the menu bar and Dock, the status bar, notifications, updates, first run, the tour and help.

pub mod app_view;
pub mod dock;
pub mod guide;
pub mod help;
pub mod login;
pub mod menu;
pub mod menu_bar;
pub mod notify;
pub mod onboarding;
pub mod palette;
pub mod permissions;
pub mod quiet_job;
pub mod session;
pub mod status_bar;
pub mod tour;
pub mod updates;

/// Whether macOS asks for less motion (Accessibility), or a spike does (`AKYBA_REDUCE_MOTION=1`).
pub fn less_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
        || crate::spike::less_motion()
}
