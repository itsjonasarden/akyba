//! macOS notifications for agents that need you while Akyba is in the background. macOS only
//! delivers them to a signed app bundle, so a build run from source posts nothing.
//!
//! A notification can carry what it's about (`akyba_core::notification::Opens`); clicking it
//! opens that, as the item for it in the window would.

use std::cell::RefCell;
use std::sync::OnceLock;

use akyba_core::notification::{OPENS_KEY, Opens};
use block2::{DynBlock, RcBlock};
use gpui_kit::App;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AllocAnyThread as _, define_class, msg_send};
use objc2_foundation::{NSBundle, NSDictionary, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

/// Where a clicked notification's `Opens` goes: the app, on the main thread.
static CLICKED: OnceLock<async_channel::Sender<String>> = OnceLock::new();

thread_local! {
    /// The notification center holds its delegate weakly: kept here for as long as Akyba runs.
    static DELEGATE: RefCell<Option<Retained<ClickDelegate>>> = const { RefCell::new(None) };
}

define_class!(
    // Hears which notification was clicked. macOS doesn't promise the main thread for it, so it
    // only passes the notification's string on, and the app opens it where views live.
    #[unsafe(super(NSObject))]
    #[name = "AkybaNotificationDelegate"]
    struct ClickDelegate;

    unsafe impl NSObjectProtocol for ClickDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for ClickDelegate {
        /// A click on a notification (Akyba posts no buttons and no dismiss action, so every
        /// answer is one). macOS brings Akyba forward by itself.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let info = response.notification().request().content().userInfo();
            let opens =
                info.objectForKey(&NSString::from_str(OPENS_KEY)).and_then(|value| value.downcast::<NSString>().ok());
            if let (Some(opens), Some(clicked)) = (opens, CLICKED.get()) {
                let _ = clicked.try_send(opens.to_string());
            }
            done.call(());
        }
    }
);

impl ClickDelegate {
    #[expect(unsafe_code, reason = "calling NSObject's init on a freshly allocated object is what objc2 asks for")]
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Hears clicks on Akyba's notifications from now on and opens what each is about. Called at
/// launch, before it ends: a click that started Akyba is told only to a delegate set by then.
pub fn listen(cx: &mut App) {
    if !available() {
        return;
    }
    let (clicks, clicked) = async_channel::unbounded();
    if CLICKED.set(clicks).is_err() {
        return;
    }
    let delegate = ClickDelegate::new();
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with_borrow_mut(|kept| *kept = Some(delegate));
    cx.spawn(async move |cx| {
        while let Ok(info) = clicked.recv().await {
            cx.update(|cx| open(&info, cx));
        }
    })
    .detach();
}

/// Opens what a clicked notification is about; one without anything Akyba knows only brought it
/// forward.
fn open(info: &str, cx: &mut App) {
    match Opens::parse(info) {
        Some(Opens::Assistant(id)) => crate::assistants::open_clicked(&id, cx),
        None => note(&format!("a clicked notification opens nothing Akyba knows: {info}")),
    }
}

/// Whether Akyba runs as Akyba.app; outside a bundle the notification center refuses to start.
fn available() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Notes what macOS answered in `notifications.log` in Akyba's data folder: a refusal comes back
/// only here, never on screen.
fn note(line: &str) {
    use std::io::Write as _;
    let Some(dir) = crate::settings::data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("notifications.log")) {
        let _ = writeln!(file, "{stamp} {line}");
    }
}

/// macOS's error, in its words.
#[expect(unsafe_code, reason = "the completion handler hands the error over as a raw pointer")]
fn describe(error: *mut NSError) -> String {
    // SAFETY: AppKit passes a valid NSError or null, alive for the handler's call.
    unsafe { error.as_ref() }.map_or_else(|| "no error".to_owned(), |error| error.localizedDescription().to_string())
}

/// Whether macOS lets Akyba notify: `Some(true)` allowed, `Some(false)` turned off, `None` not asked
/// yet, sent once macOS answers. Outside Akyba.app nothing is sent.
#[expect(unsafe_code, reason = "the completion handler hands the settings over as a pointer")]
pub fn allowed(answer: async_channel::Sender<Option<bool>>) {
    if !available() {
        return;
    }
    let done = RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
        // SAFETY: the notification center passes settings that live for the handler's call.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        let given = if status == UNAuthorizationStatus::NotDetermined {
            None
        } else {
            Some(status != UNAuthorizationStatus::Denied)
        };
        let _ = answer.try_send(given);
    });
    UNUserNotificationCenter::currentNotificationCenter().getNotificationSettingsWithCompletionHandler(&done);
}

/// Asks once for permission; macOS remembers the answer.
pub fn request_permission() {
    if !available() {
        note("not in Akyba.app: notifications are off");
        return;
    }
    let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
        note(&format!("permission granted: {}, {}", granted.as_bool(), describe(error)));
    });
    UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

/// What a notification sounds like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chime<'a> {
    Silent,
    /// The Mac's own notification sound.
    Default,
    /// A sound of the app bundle's `Contents/Library/Sounds`, by its file's name: an assistant's own.
    Named(&'a str),
}

impl<'a> From<Option<&'a str>> for Chime<'a> {
    /// A named sound, or the Mac's own without one.
    fn from(named: Option<&'a str>) -> Self {
        named.map_or(Self::Default, Self::Named)
    }
}

/// Shows a notification. One `id` (one tab) keeps one notification: a newer one replaces it.
pub fn post(id: &str, title: &str, body: &str, sound: bool) {
    post_opening(id, title, body, if sound { Chime::Default } else { Chime::Silent }, None);
}

/// Shows a notification that, clicked, opens `opens`.
#[expect(unsafe_code, reason = "a notification's userInfo is typed loosely, so it's handed over cast")]
pub fn post_opening(id: &str, title: &str, body: &str, chime: Chime, opens: Option<&Opens>) {
    if crate::spike::is_hidden() {
        eprintln!("notification: {title}: {body}");
        return;
    }
    if !available() {
        return;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setThreadIdentifier(&NSString::from_str("akyba-agents"));
    match chime {
        Chime::Silent => {}
        Chime::Default => content.setSound(Some(&UNNotificationSound::defaultSound())),
        // Found in the bundle's Library/Sounds; a name it doesn't have plays the Mac's own.
        Chime::Named(file) => content.setSound(Some(&UNNotificationSound::soundNamed(&NSString::from_str(file)))),
    }
    if let Some(opens) = opens {
        let info = NSDictionary::<NSString, NSString>::from_slices(
            &[&*NSString::from_str(OPENS_KEY)],
            &[&*NSString::from_str(&opens.to_info())],
        );
        // SAFETY: a dictionary of strings is a dictionary of objects, and strings are among the
        // property-list types userInfo may hold.
        unsafe { content.setUserInfo(&Retained::cast_unchecked::<NSDictionary>(info)) };
    }
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
    let done = RcBlock::new(|error: *mut NSError| {
        if !error.is_null() {
            note(&format!("a notification was refused: {}", describe(error)));
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&done));
}
