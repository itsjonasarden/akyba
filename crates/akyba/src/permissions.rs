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
    pub developer_tools: Given,
    /// macOS has answered at least once since Akyba started.
    pub read: bool,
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
        let (full_disk, developer_tools) = cx.background_spawn(async { (full_disk_access(), developer_tools()) }).await;
        let notifications = match heard.recv().await {
            Ok(Some(true)) => Given::Yes,
            Ok(Some(false)) => Given::No,
            Ok(None) => Given::NotAsked,
            Err(_) => Given::Unknown,
        };
        cx.update(|cx| {
            let permissions = cx.global_mut::<Permissions>();
            permissions.full_disk = full_disk;
            permissions.developer_tools = developer_tools;
            permissions.read = true;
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

/// Developer Tools, read from macOS's own record of what's allowed (the system's TCC database),
/// which Akyba can read only once it has Full Disk Access: unknown until then.
fn developer_tools() -> Given {
    let answer = std::process::Command::new("sqlite3")
        .args([
            "-readonly",
            "/Library/Application Support/com.apple.TCC/TCC.db",
            "select auth_value from access where service = 'kTCCServiceDeveloperTool' and client = 'dev.akyba.workbench'",
        ])
        .output();
    match answer {
        Ok(output) if output.status.success() => match String::from_utf8_lossy(&output.stdout).trim() {
            "2" => Given::Yes,
            "" => Given::NotAsked,
            _ => Given::No,
        },
        _ => Given::Unknown,
    }
}

/// System Settings' pages, by the anchors this macOS knows (`com.apple.settings.PrivacySecurity.extension`'s).
const PRIVACY: &str = "com.apple.settings.PrivacySecurity.extension";

/// How wide a status is beside a button ("Not asked yet", the widest), so the rows' words wrap at
/// one place and their buttons line up.
const STATUS_WIDTH: f32 = 96.; // off-scale: the widest status's words
/// How wide a row's button is: "Open System Settings" and its padding.
const ACTION_WIDTH: f32 = 152.; // off-scale: the longest button's words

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
    let notifications_page = "com.apple.Notifications-Settings.extension?id=dev.akyba.workbench";
    vec![
        Line {
            title: "Notifications",
            detail: "So you hear when an agent needs you while Akyba is behind other windows.",
            control: match notifications {
                Given::Yes => allowed(),
                Given::NotAsked => control(
                    status(false, "Not asked yet"),
                    Some(
                        action_button(chrome::button("allow-notifications", "Allow…", None, false))
                            .on_click(|_, _, cx| {
                                crate::notify::request_permission();
                                refresh(cx);
                            })
                            .into_any_element(),
                    ),
                ),
                Given::No => control(status(false, "Off"), Some(open("Notifications", notifications_page))),
                // A build run from source has no notifications, and System Settings can't change that.
                Given::Unknown => control(status(false, "Needs the installed app"), None),
            },
        },
        Line {
            title: "Full Disk Access",
            detail: "Agents read and write files anywhere, without macOS asking for each folder.",
            control: if full_disk == Given::Yes {
                allowed()
            } else {
                control(
                    status(false, "Not yet"),
                    Some(open("Full Disk Access", &format!("{PRIVACY}?Privacy_AllFiles"))),
                )
            },
        },
        Line {
            title: "Local network",
            // macOS 26 has no link to Local Network itself: the row says where it is.
            detail: "Finds your other Macs and lets your phone find this one. In Privacy & Security, scroll to Local Network.",
            control: control(status(false, "Asked when needed"), Some(open("Local network", PRIVACY))),
        },
        Line {
            title: "Developer Tools",
            detail: "Commands agents run start faster, as in Terminal. Add Akyba with +, then turn it on.",
            control: if given.is_some_and(|given| given.developer_tools == Given::Yes) {
                allowed()
            } else {
                control(status(false, "Optional"), Some(open_developer_tools()))
            },
        },
    ]
}

/// A permission that's given: its check and the word, with nothing left to do.
fn allowed() -> AnyElement {
    control(status(true, "Allowed"), None)
}

/// The rows' one right column, the same width in every row so their words wrap at one place: the
/// status, then the way to it when there's something to do, at the column's right edge.
fn control(status: AnyElement, action: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .gap(len(space::SPACE_4))
        .w(px(STATUS_WIDTH + space::SPACE_4 + ACTION_WIDTH))
        .child(status)
        .children(action)
        .into_any_element()
}

/// A row's button, as wide as every other row's, so they line up.
fn action_button(button: gpui_kit::Stateful<gpui_kit::Div>) -> gpui_kit::Stateful<gpui_kit::Div> {
    button.w(px(ACTION_WIDTH)).justify_center()
}

/// A status in words: green and checked when given, muted when not yet.
pub fn status(done: bool, words: &'static str) -> AnyElement {
    let ink = crate::theme::color(if done { color::STATUS_YOUR_TURN } else { color::INK_MUTED });
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        // The check is green; the words are ink.
        .text_color(if done {
            crate::theme::word(color::STATUS_YOUR_TURN)
        } else {
            crate::theme::color(color::INK_MUTED)
        })
        .when(done, |status| status.child(chrome::icon("check", akyba_design::icon::SM, ink)))
        .child(words)
        .into_any_element()
}

/// Developer Tools lists only the apps added to it with +: its page opens, and Akyba.app shows in
/// Finder beside it, to drag into the list.
fn open_developer_tools() -> AnyElement {
    action_button(chrome::button("open-system-settings-developer-tools", "Open System Settings", None, false))
        .on_click(|_, _, _| {
            let page = format!("x-apple.systempreferences:{PRIVACY}?Privacy_DevTools");
            let _ = std::process::Command::new("open").arg(page).spawn();
            let app = std::env::current_exe().ok().and_then(|exe| {
                exe.ancestors()
                    .find(|dir| dir.extension().is_some_and(|extension| extension == "app"))
                    .map(std::path::Path::to_path_buf)
            });
            if let Some(app) = app {
                let _ = std::process::Command::new("open").arg("-R").arg(app).spawn();
            }
        })
        .into_any_element()
}

/// System Settings, on the page for one permission.
fn open(id: &'static str, pane: &str) -> AnyElement {
    let pane = pane.to_owned();
    action_button(chrome::button(
        gpui_kit::SharedString::from(format!("open-system-settings-{id}")),
        "Open System Settings",
        None,
        false,
    ))
    .on_click(move |_, _, _| {
        let _ = std::process::Command::new("open").arg(format!("x-apple.systempreferences:{pane}")).spawn();
    })
    .into_any_element()
}
