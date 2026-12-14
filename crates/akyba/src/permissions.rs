//! The macOS permissions Akyba uses or works better with, and whether each is given: for
//! Settings → Permissions and setup's last step. Read again whenever Akyba comes to the front,
//! since they're changed in System Settings.

use akyba_design::{color, space};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Global, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px,
};

use crate::chrome;
use crate::theme::len;

/// What macOS says of one permission.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Given {
    /// Not read yet, or can't be (a build run from source has no notifications).
    #[default]
    Unknown,
    Yes,
    /// Never asked; macOS asks the first time it's needed.
    NotAsked,
    No,
}

#[derive(Default)]
pub struct Permissions {
    pub notifications: Given,
    pub full_disk: Given,
}

impl Global for Permissions {}

/// Reads them again, off the main thread; the windows redraw when macOS has answered.
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<Permissions>() {
        cx.set_global(Permissions::default());
    }
    let (answer, heard) = async_channel::bounded(1);
    crate::notify::allowed(answer);
    cx.spawn(async move |cx| {
        let full_disk = cx.background_spawn(async { full_disk_access() }).await;
        let notifications = match heard.recv().await {
            Ok(Some(true)) => Given::Yes,
            Ok(Some(false)) => Given::No,
            Ok(None) => Given::NotAsked,
            Err(_) => Given::Unknown,
        };
        cx.update(|cx| {
            let permissions = cx.global_mut::<Permissions>();
            permissions.full_disk = full_disk;
            permissions.notifications = notifications;
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Full Disk Access, read the one way macOS allows: by opening a file only it lets through.
fn full_disk_access() -> Given {
    let Some(home) = std::env::var_os("HOME") else { return Given::Unknown };
    let guarded = std::path::Path::new(&home).join("Library/Application Support/com.apple.TCC/TCC.db");
    match std::fs::File::open(guarded) {
        Ok(_) => Given::Yes,
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Given::NotAsked,
        Err(_) => Given::Unknown,
    }
}

/// How wide a status is ("Not asked yet", the widest), so the rows' words wrap at one place and
/// their buttons line up.
const STATUS_WIDTH: f32 = 96.; // off-scale: the widest status's words

/// One permission as a row shows it: its name, why it helps, and its status with the way to it.
pub struct Line {
    pub title: &'static str,
    pub detail: &'static str,
    pub control: AnyElement,
}

/// The four, as they stand now.
pub fn lines(cx: &App) -> Vec<Line> {
    let given = cx.try_global::<Permissions>();
    let notifications = given.map_or(Given::Unknown, |given| given.notifications);
    let full_disk = given.map_or(Given::Unknown, |given| given.full_disk);
    vec![
        Line {
            title: "Notifications",
            detail: "So you hear when an agent needs you while Akyba is behind other windows.",
            control: match notifications {
                Given::Yes => control(
                    status(true, "Allowed"),
                    open("Notifications", "com.apple.Notifications-Settings.extension"),
                ),
                Given::NotAsked => control(
                    status(false, "Not asked yet"),
                    chrome::button("allow-notifications", "Allow…", None, false)
                        .on_click(|_, _, cx| {
                            crate::notify::request_permission();
                            refresh(cx);
                        })
                        .into_any_element(),
                ),
                Given::No => {
                    control(status(false, "Off"), open("Notifications", "com.apple.Notifications-Settings.extension"))
                }
                Given::Unknown => control(
                    status(false, "Only in Akyba.app"),
                    open("Notifications", "com.apple.Notifications-Settings.extension"),
                ),
            },
        },
        Line {
            title: "Full Disk Access",
            detail: "Agents read and write files anywhere, without macOS asking for each folder.",
            control: control(
                status(full_disk == Given::Yes, if full_disk == Given::Yes { "Allowed" } else { "Not yet" }),
                open("Full Disk Access", "com.apple.preference.security?Privacy_AllFiles"),
            ),
        },
        Line {
            title: "Local network",
            detail: "Finds your other Macs, and lets your phone find this one. macOS asks the first time.",
            control: control(
                status(false, "Asked when needed"),
                open("Local network", "com.apple.preference.security?Privacy_LocalNetwork"),
            ),
        },
        Line {
            title: "Developer Tools",
            detail: "Commands agents run start faster, as they do in Terminal.",
            control: control(
                status(false, "Optional"),
                open("Developer Tools", "com.apple.preference.security?Privacy_DevTools"),
            ),
        },
    ]
}

/// The status in its column, then the button.
fn control(status: AnyElement, action: AnyElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_4))
        .child(div().w(px(STATUS_WIDTH)).flex().justify_end().child(status))
        .child(action)
        .into_any_element()
}

/// A status in words: green and checked when given, muted when not yet.
pub fn status(done: bool, words: &'static str) -> AnyElement {
    let ink = crate::theme::color(if done { color::STATUS_YOUR_TURN } else { color::INK_MUTED });
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_color(ink)
        .when(done, |status| status.child(chrome::icon("check", akyba_design::icon::SM, ink)))
        .child(words)
        .into_any_element()
}

/// System Settings, on the page for one permission.
fn open(id: &'static str, pane: &'static str) -> AnyElement {
    chrome::button(
        gpui_kit::SharedString::from(format!("open-system-settings-{id}")),
        "Open System Settings",
        None,
        false,
    )
    .on_click(move |_, _, _| {
        let _ = std::process::Command::new("open").arg(format!("x-apple.systempreferences:{pane}")).spawn();
    })
    .into_any_element()
}
