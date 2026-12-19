//! Whether the person is at this Mac, for the quiet rule of phone notifications
//! (`akyba_core::phone::quiet`): how long since the last key, click or pointer move anywhere on
//! the Mac, whether the screen is locked, and whether the display sleeps.
//!
//! None of it asks macOS for a permission: the idle time is the input system's own clock (as the
//! screen saver reads it), not the input itself, which only Input Monitoring would show; the lock
//! is the login session's description, and the display's sleep is told to any app.

use std::ffi::{CStr, c_char, c_void};
use std::time::Duration;

use akyba_core::phone::quiet::Presence;

/// `kCGEventSourceStateHIDSystemState`: the input of every app and device, not only Akyba's.
const HID_SYSTEM_STATE: i32 = 1;
/// `kCGAnyInputEventType`: keys, clicks, scrolls and pointer moves alike.
const ANY_INPUT: u32 = u32::MAX;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

// One block per framework: a second `#[link]` on the same block is a duplicated attribute.
#[expect(unsafe_code, reason = "CoreGraphics' C functions, which no dependency of Akyba binds")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGSessionCopyCurrentDictionary() -> *const c_void;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
}

#[expect(unsafe_code, reason = "CoreFoundation's C functions, which no dependency of Akyba binds")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithCString(allocator: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
    fn CFGetTypeID(object: *const c_void) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: *const c_void) -> u8;
    fn CFRelease(object: *const c_void);
}

/// How things stand at the Mac now; none when the idle time can't be read.
pub fn now() -> Option<Presence> {
    Some(Presence { idle: idle()?, locked: locked(), asleep: asleep() })
}

#[expect(unsafe_code, reason = "a CoreGraphics call that takes and returns plain numbers")]
fn idle() -> Option<Duration> {
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, ANY_INPUT) };
    Duration::try_from_secs_f64(seconds).ok()
}

#[expect(unsafe_code, reason = "CoreGraphics calls that take and return plain numbers")]
fn asleep() -> bool {
    unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
}

/// Whether the screen is locked, or this login isn't the one on the screen (another person
/// switched in). A session that can't be read counts as locked: nobody is known to be here.
#[expect(
    unsafe_code,
    reason = "CoreFoundation's dictionary of the login session: Akyba owns the copy and the key it makes, and releases both"
)]
fn locked() -> bool {
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return true;
    }
    // A key's value when it's a boolean; none when it's missing, as the lock's is while unlocked.
    let flag = |key: &CStr| -> Option<bool> {
        unsafe {
            let key = CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), UTF8);
            if key.is_null() {
                return None;
            }
            let value = CFDictionaryGetValue(session, key);
            CFRelease(key);
            (!value.is_null() && CFGetTypeID(value) == CFBooleanGetTypeID()).then(|| CFBooleanGetValue(value) != 0)
        }
    };
    let locked = flag(c"CGSSessionScreenIsLocked") == Some(true);
    let on_screen = flag(c"kCGSSessionOnConsoleKey") != Some(false);
    unsafe { CFRelease(session) };
    locked || !on_screen
}
