//! Open at login: Akyba as one of the person's login items, through macOS's own `SMAppService`
//! (System Settings → General → Login Items lists it). Only Akyba.app can be one; a build run from
//! source does nothing.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};

thread_local! {
    /// What was last asked of macOS, so a setting saved again doesn't ask again.
    static ASKED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Makes Akyba open at login, or not, when that changed.
pub fn apply(open: bool) {
    if ASKED.get() == Some(open) || NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    ASKED.set(Some(open));
    if let Err(why) = set(open) {
        eprintln!("akyba: open at login: {why}");
    }
}

#[expect(unsafe_code, reason = "ServiceManagement is an Objective-C framework, loaded and called at run time")]
fn set(open: bool) -> Result<(), String> {
    // SAFETY: NSBundle and SMAppService are called as documented; every pointer is checked.
    unsafe {
        let path = NSString::from_str("/System/Library/Frameworks/ServiceManagement.framework");
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), bundleWithPath: &*path];
        let Some(bundle) = bundle.as_ref() else { return Err("no ServiceManagement".to_owned()) };
        let _: Bool = msg_send![bundle, load];
        let Some(service_class) = AnyClass::get(c"SMAppService") else { return Err("no SMAppService".to_owned()) };
        let service: *mut AnyObject = msg_send![service_class, mainAppService];
        let Some(service) = service.as_ref() else { return Err("no main app service".to_owned()) };
        let mut error: *mut NSError = std::ptr::null_mut();
        let done: Bool = if open {
            msg_send![service, registerAndReturnError: &mut error]
        } else {
            msg_send![service, unregisterAndReturnError: &mut error]
        };
        if done.as_bool() {
            return Ok(());
        }
        let error = Retained::retain(error);
        Err(error.map_or_else(|| "refused".to_owned(), |error| error.localizedDescription().to_string()))
    }
}
