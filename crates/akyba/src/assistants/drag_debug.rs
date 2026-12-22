//! What an assistant on the Mac does with the mouse, written down for the person to send when dragging
//! it goes wrong: on with `AKYBA_DEBUG=1` (`open --env AKYBA_DEBUG=1 -a Akyba`) or a file named `debug` in
//! Akyba's folder, into `assistants-debug.log` there. Every mouse press and release AppKit hands Akyba
//! is noted with the window and view it went to, and the panel's own state at each step of a press.

use std::io::Write as _;
use std::sync::OnceLock;

use gpui_kit::Window;
use objc2::runtime::{AnyObject, Bool};
use objc2_foundation::NSRect;

/// Whether it's on, asked once.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("AKYBA_DEBUG").is_some()
            || crate::settings::data_dir().is_some_and(|dir| dir.join("debug").exists())
    })
}

/// Writes a line, with the time, to stderr and the log.
pub fn note(what: impl std::fmt::Display) {
    if !on() {
        return;
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let line = format!("{}.{:03} Assistants on the Mac: {what}", at.as_secs(), at.subsec_millis());
    eprintln!("{line}");
    let path = crate::settings::data_dir().map(|dir| dir.join("assistants-debug.log"));
    if let Some(mut file) = path.and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok())
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Which mouse buttons are down now, as AppKit says.
#[expect(unsafe_code, reason = "a class method of NSEvent's that only reads")]
fn buttons() -> usize {
    unsafe { objc2::msg_send![objc2::class!(NSEvent), pressedMouseButtons] }
}

/// The panel's state, for a line: its frame, level, whether it takes the mouse and moves by its
/// background, whether it's key or main, and the buttons down.
/// Nothing while debugging is off.
#[expect(unsafe_code, reason = "reading an NSWindow's properties on the main thread, while GPUI keeps it open")]
pub fn panel(window: &Window) -> String {
    if !on() {
        return String::new();
    }
    let Some(panel) = ns_window(window) else { return "no panel".to_owned() };
    // SAFETY: the window GPUI draws in, open while it is; each call only reads.
    unsafe {
        let frame: NSRect = objc2::msg_send![panel, frame];
        let level: isize = objc2::msg_send![panel, level];
        let ignores: Bool = objc2::msg_send![panel, ignoresMouseEvents];
        let by_background: Bool = objc2::msg_send![panel, isMovableByWindowBackground];
        let movable: Bool = objc2::msg_send![panel, isMovable];
        let key: Bool = objc2::msg_send![panel, isKeyWindow];
        let main: Bool = objc2::msg_send![panel, isMainWindow];
        let children: *mut AnyObject = objc2::msg_send![panel, childWindows];
        let children: usize = if children.is_null() { 0 } else { objc2::msg_send![children, count] };
        format!(
            "frame {:.0},{:.0} {:.0}x{:.0}, level {level}, ignores mouse {}, movable {} (by background {}), key {}, main {}, {children} child windows, buttons {}",
            frame.origin.x,
            frame.origin.y,
            frame.size.width,
            frame.size.height,
            ignores.as_bool(),
            movable.as_bool(),
            by_background.as_bool(),
            key.as_bool(),
            main.as_bool(),
            buttons(),
        )
    }
}

/// The `NSWindow` a GPUI window draws in.
#[expect(unsafe_code, reason = "a view's `window`, on the main thread, of a view GPUI keeps open")]
pub fn ns_window(window: &Window) -> Option<*mut AnyObject> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let view = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::AppKit(appkit)) => appkit.ns_view.as_ptr().cast::<AnyObject>(),
        _ => return None,
    };
    // SAFETY: the view GPUI draws in, alive while its window is.
    let panel: *mut AnyObject = unsafe { objc2::msg_send![view, window] };
    (!panel.is_null()).then_some(panel)
}

/// Notes every left press, drag start and release AppKit hands Akyba, before anything handles it: the
/// window it's for and the view under it. Once, for as long as Akyba runs.
#[expect(
    unsafe_code,
    reason = "an AppKit event monitor on the main thread, kept for the app's life; events pass unchanged"
)]
pub fn watch_mouse() {
    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask};
    if !on() {
        return;
    }
    let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp | NSEventMask::LeftMouseDragged;
    let dragged = std::cell::Cell::new(false);
    let local = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands over a live event for the length of this call; each call only reads.
        unsafe {
            let event_ptr = event.as_ptr();
            let kind: usize = objc2::msg_send![event_ptr, type];
            // 1 down, 2 up, 6 dragged: the first dragged after a press is enough.
            if kind == 6 && dragged.replace(true) {
                return event_ptr;
            }
            if kind != 6 {
                dragged.set(false);
            }
            let number: isize = objc2::msg_send![event_ptr, windowNumber];
            let window: *mut AnyObject = objc2::msg_send![event_ptr, window];
            let (window_class, view_class) = if window.is_null() {
                ("none".to_owned(), "none".to_owned())
            } else {
                let at: objc2_foundation::NSPoint = objc2::msg_send![event_ptr, locationInWindow];
                let content: *mut AnyObject = objc2::msg_send![window, contentView];
                let frame_view: *mut AnyObject =
                    if content.is_null() { content } else { objc2::msg_send![content, superview] };
                let root = if frame_view.is_null() { content } else { frame_view };
                let hit: *mut AnyObject = if root.is_null() { root } else { objc2::msg_send![root, hitTest: at] };
                (class_name(window), if hit.is_null() { "none".to_owned() } else { class_name(hit) })
            };
            let what = match kind {
                1 => "a left press",
                2 => "a left release",
                _ => "a drag's first move",
            };
            note(format_args!(
                "AppKit has {what} for window {number} ({window_class}), over {view_class}, buttons {}",
                buttons()
            ));
            event_ptr
        }
    });
    // SAFETY: as above; kept for as long as Akyba runs.
    if let Some(monitor) = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) } {
        std::mem::forget(monitor);
        std::mem::forget(local);
    }
}

/// An object's class's name.
#[expect(unsafe_code, reason = "reading a live object's class")]
fn class_name(object: *mut AnyObject) -> String {
    // SAFETY: `object` is live for the caller's call.
    unsafe { (*object).class().name().to_string_lossy().into_owned() }
}
